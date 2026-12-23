use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

use icu_normalizer::DecomposingNormalizerBorrowed;
use percent_encoding::percent_decode_str;
use url::Url;

use crate::{OrganizationId, ServerUrl, Settings, links::is_uploaded_file};

const FALLBACK_NAME: &str = "download";
/// Most systems allow 255. This leaves room for a number.
const LONGEST_NAME: usize = 200;
/// In bytes, with the dot. What follows the dot in "1. A long title" is no
/// extension.
const LONGEST_EXTENSION: usize = 20;
/// Windows opens a device instead of a file with these names, whatever the
/// extension is.
const DEVICES: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];

/// The downloads that are not in their place yet.
///
/// A web view writes each file to a folder of the app. Only a complete file
/// goes to where the user looks for it.
#[derive(Debug, Default)]
pub struct Downloads {
    unfinished: Vec<Download>,
    /// The ends of downloads that a web view didn't tell apart, and whether
    /// each was a success.
    unclear_ends: Vec<(DownloadSource, bool)>,
    /// The downloads that the app refused, until the web view reports their
    /// end.
    refused: Vec<DownloadSource>,
}

/// What a web view says about a download. It can be the same for two of them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DownloadSource {
    pub organization_id: OrganizationId,
    pub url: Url,
}

#[derive(Debug)]
struct Download {
    source: DownloadSource,
    /// Where the web view writes. No other download uses this path.
    file: PathBuf,
    destination: Destination,
    /// How long the complete file is, if the web view doesn't check that.
    size: Option<u64>,
    /// `None` while the web view still writes to the file.
    is_success: Option<bool>,
}

impl Download {
    const fn is_running(&self) -> bool {
        self.is_success.is_none()
    }

    fn end(&mut self, is_success: bool) {
        self.is_success = Some(is_success && !self.is_cut_off());
    }

    fn is_cut_off(&self) -> bool {
        self.size
            .is_some_and(|size| fs::metadata(&self.file).is_ok_and(|file| file.len() < size))
    }
}

/// Where the user wants a file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Destination {
    /// The user hasn't answered yet.
    Unknown,
    /// The user chose this, also if it replaces another file.
    Path(PathBuf),
    /// The user wasn't asked, so this must not replace a file.
    Folder { folder: PathBuf, name: String },
    /// The user doesn't want the file after all.
    Nowhere,
}

/// What to do with a file that the web view doesn't write to any more.
#[derive(Debug, Eq, PartialEq)]
pub enum EndedDownload {
    /// The file is complete, and belongs at `destination`.
    Save { file: PathBuf, destination: PathBuf },
    /// The file is complete, and belongs in `folder`. `reserve_path` finds the
    /// place.
    SaveIn {
        file: PathBuf,
        folder: PathBuf,
        name: String,
    },
    /// The user doesn't want the file, so it has to be deleted.
    Unwanted { file: PathBuf },
    /// A part of the file can be there, and has to be deleted. The user knows it
    /// by the name in `destination`, because `file` can have another one.
    Failed { file: PathBuf, destination: PathBuf },
}

impl Downloads {
    /// Returns a path in `folder` that isn't used yet, for a file whose name
    /// comes from a server.
    #[must_use]
    pub fn unused_path(&self, folder: &Path, suggested_name: &str) -> PathBuf {
        unused_path(folder, suggested_name, |path| {
            path.exists()
                || self
                    .unfinished
                    .iter()
                    .any(|download| is_same_file(&download.file, path))
        })
    }

    /// Records that the web view writes to `file`.
    pub fn start(&mut self, source: DownloadSource, file: PathBuf, destination: Destination) {
        self.unfinished.push(Download {
            source,
            file,
            destination,
            size: None,
            is_success: None,
        });
    }

    /// Records how long `file` has to be. A shorter one counts as failed, even if
    /// the web view reports a success.
    pub fn expect_size(&mut self, file: &Path, size: u64) {
        for download in &mut self.unfinished {
            if download.file == file {
                download.size = Some(size);
            }
        }
    }

    /// Records that the app didn't let the web view start a download.
    ///
    /// Web views report the end of these too, as a failure. After a double click
    /// on a file, that must not end the first download, which has the same
    /// address.
    pub fn refuse(&mut self, source: DownloadSource) {
        self.refused.push(source);
    }

    /// Whether a file from the same address is on its way, or waits for the
    /// user's answer. That is so after a double click.
    #[must_use]
    pub fn has(&self, source: &DownloadSource) -> bool {
        self.unfinished
            .iter()
            .any(|download| download.source == *source)
    }

    /// Whether the user can still get `file`. That is no longer so after they
    /// refused it, or disconnected its organization.
    #[must_use]
    pub fn is_wanted(&self, file: &Path) -> bool {
        self.unfinished
            .iter()
            .any(|download| download.file == file && download.destination != Destination::Nowhere)
    }

    /// Records the user's answer. Returns the download if it was waiting for
    /// that.
    pub fn choose(&mut self, file: &Path, destination: Destination) -> Option<EndedDownload> {
        let index = self
            .unfinished
            .iter()
            .position(|download| download.file == file)?;
        self.unfinished[index].destination = destination;
        self.take_if_ready(index)
    }

    /// Records that a download ended. Returns the downloads that the app can
    /// go on with. One that is complete still waits for the user's answer.
    ///
    /// Not every web view says which `file` it is. If that isn't clear, this
    /// waits until all downloads with this source have ended. If one of them
    /// failed, all of them count as failed, because the user must not get a
    /// file that is only there in part.
    pub fn end(
        &mut self,
        source: &DownloadSource,
        file: Option<&Path>,
        is_success: bool,
    ) -> Vec<EndedDownload> {
        let known = self
            .unfinished
            .iter_mut()
            .find(|download| download.is_running() && Some(download.file.as_path()) == file);
        if let Some(download) = known {
            download.end(is_success);
        } else if let Some(index) = self.refused.iter().position(|refused| refused == source)
            && !is_success
        {
            self.refused.swap_remove(index);
            return Vec::new();
        } else {
            self.unclear_ends.push((source.clone(), is_success));
        }

        let is_from_source = |(end, _): &(DownloadSource, bool)| end == source;
        let running: Vec<&mut Download> = self
            .unfinished
            .iter_mut()
            .filter(|download| download.is_running() && download.source == *source)
            .collect();
        let end_count = self
            .unclear_ends
            .iter()
            .filter(|end| is_from_source(end))
            .count();
        if end_count >= running.len() {
            let are_successes = self
                .unclear_ends
                .extract_if(.., |end| is_from_source(end))
                .all(|(_, is_success)| is_success);
            for download in running {
                download.end(are_successes);
            }
        }
        self.take_ready()
    }

    /// Forgets the downloads of an organization, because its page closes. This
    /// includes those that wait for the user's answer. Returns the files, which
    /// can be there in part.
    pub fn cancel(&mut self, organization_id: OrganizationId) -> Vec<PathBuf> {
        self.unclear_ends
            .retain(|(source, _)| source.organization_id != organization_id);
        self.refused
            .retain(|source| source.organization_id != organization_id);
        self.unfinished
            .extract_if(.., |download| {
                download.source.organization_id == organization_id
            })
            .map(|download| download.file)
            .collect()
    }

    fn take_ready(&mut self) -> Vec<EndedDownload> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.unfinished.len() {
            match self.take_if_ready(index) {
                Some(download) => ready.push(download),
                None => index += 1,
            }
        }
        ready
    }

    fn take_if_ready(&mut self, index: usize) -> Option<EndedDownload> {
        let download = &self.unfinished[index];
        let is_success = download.is_success?;
        if is_success && download.destination == Destination::Unknown {
            return None;
        }
        let Download {
            file, destination, ..
        } = self.unfinished.remove(index);
        Some(match destination {
            Destination::Nowhere => EndedDownload::Unwanted { file },
            Destination::Path(destination) if is_success => {
                EndedDownload::Save { file, destination }
            }
            Destination::Folder { folder, name } if is_success => {
                EndedDownload::SaveIn { file, folder, name }
            }
            Destination::Path(destination) => EndedDownload::Failed { file, destination },
            Destination::Folder { folder, name } => EndedDownload::Failed {
                file,
                destination: folder.join(name),
            },
            Destination::Unknown => EndedDownload::Failed {
                destination: file.clone(),
                file,
            },
        })
    }
}

/// Creates an empty file for a download that is complete, under a name that
/// isn't used yet in `folder`. No other download or program can take the name
/// after this.
///
/// # Errors
///
/// Returns an error if the app can't create a file there.
pub fn reserve_path(folder: &Path, suggested_name: &str) -> io::Result<PathBuf> {
    loop {
        let path = unused_path(folder, suggested_name, Path::exists);
        match File::create_new(&path) {
            Ok(_) => return Ok(path),
            // Another program was faster.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && path.exists() => {}
            Err(error) => return Err(error),
        }
    }
}

/// Whether the user has to say where to save a file.
///
/// A page can start a download without a click, and so can any site that it
/// shows in a frame. So this always asks, unless the file is an upload in the
/// organization itself.
#[must_use]
pub fn asks_where_to_save(settings: &Settings, organization_url: &ServerUrl, url: &Url) -> bool {
    settings.ask_where_to_save || !is_uploaded_file(organization_url, url)
}

/// Returns the name of the upload that the user wants, if the server sent a page
/// to log in instead. It does that when the user is no longer logged in.
///
/// That page can be on another site, where the organization logs people in. Not
/// every web view says where a redirect led. But each names a page without a
/// name after its address, or "download".
#[must_use]
pub fn upload_behind_login(
    organization_url: &ServerUrl,
    url: &Url,
    suggested_name: &str,
) -> Option<String> {
    if !is_uploaded_file(organization_url, url) {
        return None;
    }
    let is_page =
        |extension: &str| matches!(extension, ".html" | ".htm" | ".aspx" | ".jsp" | ".php");
    let name = percent_decode_str(url.path_segments()?.next_back()?).decode_utf8_lossy();
    let (stem, extension) = split_name(suggested_name);
    // wry adds a number if there is such a file already.
    let stem = stem.split(" (").next()?;
    // Zulip changes some characters of a name in its address, but keeps the
    // extension. A file with the name "login (1).html" is at "login-1.html".
    let is_login_page = if is_page(split_name(&name).1) {
        matches!(stem, "login" | "download") && !name.starts_with(stem)
    } else {
        // WebKitGTK gives the first page of a site no name.
        is_page(extension) || (stem.is_empty() && extension.is_empty())
    };
    is_login_page.then(|| name.into_owned())
}

/// Whether a system could take two paths for the same file. Most ignore the
/// case, and macOS also ignores how an accent is written.
fn is_same_file(first: &Path, second: &Path) -> bool {
    let [first, second] = [first, second].map(|path| {
        DecomposingNormalizerBorrowed::new_nfd()
            .normalize(&path.to_string_lossy())
            .to_lowercase()
    });
    first == second
}

fn unused_path(folder: &Path, suggested_name: &str, is_used: impl Fn(&Path) -> bool) -> PathBuf {
    let name = safe_file_name(suggested_name);
    let path = folder.join(&name);
    if !is_used(&path) {
        return path;
    }

    let (stem, extension) = split_name(&name);
    let mut number = 1;
    loop {
        let path = folder.join(format!("{stem} ({number}){extension}"));
        if !is_used(&path) {
            return path;
        }
        number += 1;
    }
}

/// Splits a name before its extension. Programs know a compressed archive only
/// by both ends of its name, such as `.tar.gz`.
fn split_name(name: &str) -> (&str, &str) {
    let Some(dot) = name
        .rfind('.')
        .filter(|dot| name.len() - dot <= LONGEST_EXTENSION)
    else {
        return (name, "");
    };
    let inner_dot = name[..dot]
        .rfind('.')
        .filter(|inner_dot| *inner_dot > 0 && name[*inner_dot..dot].eq_ignore_ascii_case(".tar"));
    name.split_at(inner_dot.unwrap_or(dot))
}

/// Removes what would put a file in another folder, or hide it. The name also
/// can't look like another one.
#[must_use]
pub fn safe_file_name(suggested_name: &str) -> String {
    let name: String = suggested_name
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            character if character.is_control() || changes_direction(character) => '_',
            character => character,
        })
        .collect();
    // Windows ignores dots and spaces at the end of a name.
    let name = name
        .trim()
        .trim_start_matches('.')
        .trim_end_matches(['.', ' ']);
    if name.is_empty() {
        return FALLBACK_NAME.to_owned();
    }
    let name = shorten(name);
    if is_device(&name) {
        format!("_{name}")
    } else {
        name
    }
}

/// These can show a name in another order, so that `exe` looks like `pdf`.
pub(crate) const fn changes_direction(character: char) -> bool {
    matches!(
        character,
        '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let numbered = |device: &str| {
        stem.len() == 4
            && stem.is_char_boundary(3)
            && stem[..3].eq_ignore_ascii_case(device)
            && stem.ends_with(|character: char| character.is_ascii_digit())
    };
    DEVICES
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device))
        || numbered("COM")
        || numbered("LPT")
}

/// Keeps the beginning of a name, and its extension.
fn shorten(name: &str) -> String {
    if length(name) <= LONGEST_NAME {
        return name.to_owned();
    }
    let (stem, extension) = split_name(name);
    let mut total = length(extension);
    let stem: String = stem
        .chars()
        .take_while(|character| {
            total += character_length(*character);
            total <= LONGEST_NAME
        })
        .collect();
    format!("{}{extension}", stem.trim_end_matches(['.', ' ']))
}

fn length(name: &str) -> usize {
    name.chars().map(character_length).sum()
}

/// Only Linux counts bytes.
const fn character_length(character: char) -> usize {
    if cfg!(target_os = "linux") {
        character.len_utf8()
    } else {
        character.len_utf16()
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use tempfile::TempDir;

    use super::*;

    const FILE: &str = "/cache/1";
    const OTHER_FILE: &str = "/cache/2";

    fn source() -> DownloadSource {
        DownloadSource {
            organization_id: OrganizationId::generate(),
            url: "https://zulip.test/user_uploads/a.pdf".parse().unwrap(),
        }
    }

    fn start(destination: Destination) -> (Downloads, DownloadSource) {
        let source = source();
        let mut downloads = Downloads::default();
        downloads.start(source.clone(), FILE.into(), destination);
        (downloads, source)
    }

    /// Starts two downloads that a web view doesn't tell apart.
    fn start_two() -> (Downloads, DownloadSource) {
        let (mut downloads, source) = start(Destination::Path(FILE.into()));
        downloads.start(
            source.clone(),
            OTHER_FILE.into(),
            Destination::Path(OTHER_FILE.into()),
        );
        (downloads, source)
    }

    fn save(file: &str, destination: &str) -> EndedDownload {
        EndedDownload::Save {
            file: file.into(),
            destination: destination.into(),
        }
    }

    fn unwanted(file: &str) -> EndedDownload {
        EndedDownload::Unwanted { file: file.into() }
    }

    fn failed(file: &str, destination: &str) -> EndedDownload {
        EndedDownload::Failed {
            file: file.into(),
            destination: destination.into(),
        }
    }

    #[test]
    fn a_file_stays_in_a_known_place() {
        let (mut downloads, source) = start(Destination::Path(FILE.into()));

        assert_eq!(downloads.end(&source, None, true), [save(FILE, FILE)]);
        assert_eq!(downloads.end(&source, None, true), []);
    }

    #[test]
    fn a_file_without_a_question_only_appears_once_it_is_complete() {
        let in_folder = || Destination::Folder {
            folder: "/home".into(),
            name: "a.pdf".to_owned(),
        };
        let (mut downloads, source) = start(in_folder());
        assert_eq!(
            downloads.end(&source, None, false),
            [failed(FILE, "/home/a.pdf")]
        );

        let (mut downloads, source) = start(in_folder());
        let expected = EndedDownload::SaveIn {
            file: FILE.into(),
            folder: "/home".into(),
            name: "a.pdf".to_owned(),
        };
        assert_eq!(downloads.end(&source, None, true), [expected]);
    }

    #[test]
    fn a_file_moves_once_it_is_complete_and_the_user_has_answered() {
        let file = Path::new(FILE);
        let answers = || {
            [
                (
                    Destination::Path("/home/a.pdf".into()),
                    save(FILE, "/home/a.pdf"),
                ),
                (Destination::Nowhere, unwanted(FILE)),
            ]
        };
        for (answer, expected) in answers() {
            let (mut downloads, source) = start(Destination::Unknown);
            assert_eq!(downloads.choose(file, answer), None);
            assert_eq!(downloads.end(&source, None, true), [expected]);
        }
        for (answer, expected) in answers() {
            let (mut downloads, source) = start(Destination::Unknown);
            assert_eq!(downloads.end(&source, None, true), []);
            assert_eq!(downloads.choose(file, answer), Some(expected));
        }
    }

    #[test]
    fn an_answer_after_a_failure_does_nothing() {
        let (mut downloads, source) = start(Destination::Unknown);
        assert_eq!(downloads.end(&source, None, false), [failed(FILE, FILE)]);
        assert_eq!(
            downloads.choose(Path::new(FILE), Destination::Nowhere),
            None
        );
    }

    #[test]
    fn a_failure_of_an_unwanted_download_is_no_news() {
        let (mut downloads, source) = start(Destination::Nowhere);

        assert_eq!(downloads.end(&source, None, false), [unwanted(FILE)]);
    }

    #[test]
    fn the_same_address_can_be_downloaded_twice_at_once() {
        let (mut downloads, source) = start_two();
        assert_eq!(
            downloads.end(&source, Some(Path::new(OTHER_FILE)), true),
            [save(OTHER_FILE, OTHER_FILE)]
        );
        assert_eq!(downloads.end(&source, None, true), [save(FILE, FILE)]);
    }

    #[test]
    fn a_file_that_can_be_incomplete_does_not_move() {
        let (mut downloads, source) = start(Destination::Unknown);
        downloads.start(source.clone(), OTHER_FILE.into(), Destination::Unknown);
        let answer = Destination::Path("/home/a.pdf".into());
        assert_eq!(downloads.choose(Path::new(FILE), answer), None);

        assert_eq!(downloads.end(&source, None, true), []);
        assert_eq!(
            downloads.end(&source, None, true),
            [save(FILE, "/home/a.pdf")]
        );
    }

    #[test]
    fn a_file_that_can_be_incomplete_counts_as_failed() {
        let (mut downloads, source) = start_two();

        assert_eq!(downloads.end(&source, None, false), []);
        assert_eq!(
            downloads.end(&source, None, true),
            [failed(FILE, FILE), failed(OTHER_FILE, OTHER_FILE)]
        );
    }

    #[test]
    fn a_file_that_is_too_short_counts_as_failed() {
        let folder = TempDir::new().unwrap();
        let file = folder.path().join("1");
        fs::write(&file, "half").unwrap();
        let end = |size: Option<u64>| {
            let source = source();
            let mut downloads = Downloads::default();
            let destination = Destination::Path(FILE.into());
            downloads.start(source.clone(), file.clone(), destination);
            if let Some(size) = size {
                downloads.expect_size(&file, size);
            }
            downloads.end(&source, Some(&file), true)
        };
        let saved = || EndedDownload::Save {
            file: file.clone(),
            destination: FILE.into(),
        };

        assert_eq!(
            end(Some(8)),
            [EndedDownload::Failed {
                file: file.clone(),
                destination: FILE.into(),
            }]
        );
        assert_eq!(end(Some(4)), [saved()]);
        assert_eq!(end(None), [saved()]);
    }

    #[test]
    fn a_size_counts_only_for_its_own_file() {
        let folder = TempDir::new().unwrap();
        let [file, longer_file] = ["1", "2"].map(|name| folder.path().join(name));
        fs::write(&file, "half").unwrap();
        fs::write(&longer_file, "complete").unwrap();
        let source = source();
        let mut downloads = Downloads::default();
        for (file, size) in [(&file, 4), (&longer_file, 8)] {
            let destination = Destination::Path(FILE.into());
            downloads.start(source.clone(), file.clone(), destination);
            downloads.expect_size(file, size);
        }

        for file in [file, longer_file] {
            assert_eq!(
                downloads.end(&source, Some(&file), true),
                [EndedDownload::Save {
                    file: file.clone(),
                    destination: FILE.into(),
                }]
            );
        }
    }

    #[test]
    fn an_unclear_end_becomes_clear_with_the_other_one() {
        let (mut downloads, source) = start_two();

        assert_eq!(downloads.end(&source, None, true), []);
        assert_eq!(
            downloads.end(&source, Some(Path::new(FILE)), false),
            [failed(FILE, FILE), save(OTHER_FILE, OTHER_FILE)]
        );
    }

    #[test]
    fn the_end_of_an_unknown_download_does_nothing() {
        let (mut downloads, source) = start(Destination::Path(FILE.into()));

        assert_eq!(downloads.end(&self::source(), None, false), []);
        assert_eq!(downloads.end(&source, None, true), [save(FILE, FILE)]);
        assert_eq!(downloads.end(&source, None, false), []);
        downloads.start(source.clone(), FILE.into(), Destination::Unknown);
        assert_eq!(downloads.end(&source, None, false), [failed(FILE, FILE)]);
    }

    #[test]
    fn the_end_of_a_refused_download_does_not_end_the_first_one() {
        let (mut downloads, source) = start(Destination::Path(FILE.into()));
        downloads.refuse(source.clone());

        assert_eq!(downloads.end(&source, None, false), []);
        assert!(downloads.has(&source));
        assert_eq!(downloads.end(&source, None, false), [failed(FILE, FILE)]);
        assert!(!downloads.has(&source));

        downloads.start(source.clone(), FILE.into(), Destination::Path(FILE.into()));
        downloads.refuse(source.clone());
        assert_eq!(downloads.end(&source, None, true), [save(FILE, FILE)]);
    }

    #[test]
    fn a_page_that_closes_takes_its_downloads_along() {
        let (mut downloads, source) = start(Destination::Unknown);
        downloads.end(&source, None, true);
        downloads.start(source.clone(), OTHER_FILE.into(), Destination::Unknown);

        assert_eq!(
            downloads.cancel(OrganizationId::generate()),
            Vec::<PathBuf>::new()
        );
        assert_eq!(
            downloads.cancel(source.organization_id),
            [Path::new(FILE), Path::new(OTHER_FILE)]
        );
        // The user can still answer, but that does nothing.
        let answer = Destination::Path("/home/a.pdf".into());
        assert_eq!(downloads.choose(Path::new(FILE), answer), None);
    }

    #[test]
    fn a_file_is_wanted_until_the_user_refuses_it_or_its_page_closes() {
        let file = Path::new(FILE);
        let (mut downloads, _) = start(Destination::Unknown);
        assert!(downloads.is_wanted(file));
        assert!(!downloads.is_wanted(Path::new(OTHER_FILE)));
        downloads.choose(file, Destination::Nowhere);
        assert!(!downloads.is_wanted(file));

        let (mut downloads, source) = start(Destination::Path(FILE.into()));
        assert!(downloads.is_wanted(file));
        downloads.cancel(source.organization_id);
        assert!(!downloads.is_wanted(file));
    }

    #[test]
    fn a_page_that_closes_leaves_the_downloads_of_others() {
        let (mut downloads, source) = start_two();
        downloads.refuse(source.clone());
        assert_eq!(downloads.end(&source, None, true), []);

        assert_eq!(
            downloads.cancel(OrganizationId::generate()),
            Vec::<PathBuf>::new()
        );

        // The first end is of the refused download.
        assert_eq!(downloads.end(&source, None, false), []);
        assert_eq!(
            downloads.end(&source, None, true),
            [save(FILE, FILE), save(OTHER_FILE, OTHER_FILE)]
        );
    }

    #[test]
    fn a_new_page_has_nothing_to_do_with_the_downloads_of_the_old_one() {
        let source = source();
        let mut downloads = Downloads::default();
        downloads.refuse(source.clone());
        downloads.cancel(source.organization_id);

        downloads.start(source.clone(), FILE.into(), Destination::Path(FILE.into()));
        assert_eq!(downloads.end(&source, None, true), [save(FILE, FILE)]);
    }

    #[test]
    fn only_uploads_in_the_organization_are_saved_without_a_question() {
        let organization_url = "https://zulip.test".parse().unwrap();
        let mut settings = Settings::default();
        let asks = |settings: &Settings, url: &str| {
            asks_where_to_save(settings, &organization_url, &url.parse().unwrap())
        };

        let upload = "https://zulip.test/user_uploads/2/ab/report.pdf";
        assert!(!asks(&settings, upload));
        for url in [
            "https://zulip.test/report.pdf",
            "https://zulip.test/user_uploads/../report.pdf",
            "https://zulip.test:444/user_uploads/report.pdf",
            "http://zulip.test/user_uploads/report.pdf",
            "https://other.test/user_uploads/report.pdf",
            "blob:https://zulip.test/user_uploads/report.pdf",
            "data:text/plain,/user_uploads/",
        ] {
            assert!(asks(&settings, url), "{url}");
        }

        settings.ask_where_to_save = true;
        assert!(asks(&settings, upload));
    }

    #[test]
    fn a_path_is_used_before_the_web_view_creates_the_file() {
        let folder = TempDir::new().unwrap();
        let mut downloads = Downloads::default();
        for (name, expected) in [
            ("é.pdf", "é.pdf"),
            ("é.pdf", "é (1).pdf"),
            ("É.pdf", "É (2).pdf"),
            ("e\u{301}.pdf", "e\u{301} (3).pdf"),
        ] {
            let path = downloads.unused_path(folder.path(), name);
            assert_eq!(path, folder.path().join(expected));
            downloads.start(source(), path, Destination::Unknown);
        }
    }

    #[test]
    fn a_new_file_keeps_its_name() {
        let folder = TempDir::new().unwrap();

        let path = Downloads::default().unused_path(folder.path(), "Quarterly report.pdf");

        assert_eq!(path, folder.path().join("Quarterly report.pdf"));
    }

    #[test]
    fn an_existing_file_is_never_replaced() {
        let folder = TempDir::new().unwrap();
        for names in [
            ["report.v2.pdf", "report.v2 (1).pdf", "report.v2 (2).pdf"],
            ["report.tar.gz", "report (1).tar.gz", "report (2).tar.gz"],
            ["README", "README (1)", "README (2)"],
        ] {
            for expected in names {
                let path = Downloads::default().unused_path(folder.path(), names[0]);
                assert_eq!(path, folder.path().join(expected));
                fs::write(path, "").unwrap();
            }
        }
    }

    #[test]
    fn two_downloads_that_end_together_get_different_places() {
        let folder = TempDir::new().unwrap();
        for expected in ["a.pdf", "a (1).pdf"] {
            let path = reserve_path(folder.path(), "a.pdf").unwrap();
            assert_eq!(path, folder.path().join(expected));
        }

        assert!(reserve_path(&folder.path().join("missing"), "a.pdf").is_err());
    }

    #[test]
    fn a_name_can_be_taken_at_the_last_moment() {
        let folder = TempDir::new().unwrap();
        thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..10 {
                        reserve_path(folder.path(), "a.pdf").unwrap();
                    }
                });
            }
        });

        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 80);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_that_leads_nowhere_does_not_keep_the_app_busy() {
        let folder = TempDir::new().unwrap();
        std::os::unix::fs::symlink("missing", folder.path().join("a.pdf")).unwrap();

        let error = reserve_path(folder.path(), "a.pdf").unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    }

    #[test]
    fn a_name_cannot_leave_the_folder() {
        for (name, expected) in [
            ("../../.bashrc", "_.._.bashrc"),
            ("/etc/passwd", "_etc_passwd"),
            (r"..\..\evil.exe", "_.._evil.exe"),
            (r"C:\evil.exe", "C__evil.exe"),
            ("a\0b\n.txt", "a_b_.txt"),
            ("CON", "_CON"),
            ("nul.txt", "_nul.txt"),
            ("com1.log", "_com1.log"),
            ("Console.txt", "Console.txt"),
        ] {
            assert_eq!(safe_file_name(name), expected, "{name:?}");
        }
    }

    #[test]
    fn a_login_page_is_not_the_upload() {
        let organization_url = ServerUrl::from_user_input("https://chat.example.com").unwrap();
        let find_upload = |path: &str, suggested_name: &str| {
            let url = Url::parse(&format!("https://chat.example.com{path}")).unwrap();
            upload_behind_login(&organization_url, &url, suggested_name)
        };
        // Only the first three can be pages of Zulip.
        for name in [
            "login.html",
            "login (1).html",
            "download.htm",
            "saml2.html",
            "signon.aspx",
            " (1)",
            "",
        ] {
            let upload = find_upload("/user_uploads/2/a%20b.pdf", name);
            assert_eq!(upload.as_deref(), Some("a b.pdf"), "{name}");
        }
        let upload = find_upload("/user_uploads/2/login.pdf", "login.html");
        assert_eq!(upload.as_deref(), Some("login.pdf"));

        assert_eq!(find_upload("/user_uploads/2/a.pdf", "a.pdf"), None);
        assert_eq!(find_upload("/user_uploads/2/a.html", "a.html"), None);
        assert_eq!(find_upload("/user_uploads/2/a-b.html", "a & b.html"), None);
        // This is what the server calls the file.
        assert_eq!(find_upload("/user_uploads/2/a.pdf", "login.pdf"), None);
        for (path, name) in [
            ("/user_uploads/2/login.html", "login.html"),
            ("/user_uploads/2/login.html", "login (1).html"),
            ("/user_uploads/2/login-1.html", "login (1).html"),
            ("/user_uploads/2/download-3.html", "download (3).html"),
        ] {
            assert_eq!(find_upload(path, name), None, "{path}");
        }
        assert_eq!(find_upload("/login/", "login.html"), None);
    }

    #[test]
    fn an_extension_cannot_look_like_another() {
        assert_eq!(safe_file_name("a\u{202e}fdp.exe"), "a_fdp.exe");
    }

    #[test]
    fn a_long_name_keeps_its_beginning_and_its_extension() {
        for extension in [".pdf", ".tar.gz"] {
            let name = safe_file_name(&format!("{}{extension}", "a".repeat(300)));
            let stem = "a".repeat(LONGEST_NAME - extension.len());
            assert_eq!(name, format!("{stem}{extension}"));
        }

        // Linux counts three bytes for each of these characters.
        let count = if cfg!(target_os = "linux") { 65 } else { 197 };
        let name = safe_file_name(&format!("1. {}", "中".repeat(300)));
        assert_eq!(name, format!("1. {}", "中".repeat(count)));

        let name = safe_file_name(&format!("{}. {}", "a".repeat(199), "b".repeat(100)));
        assert_eq!(name, "a".repeat(199));
    }

    #[test]
    fn every_system_accepts_a_long_name() {
        let folder = TempDir::new().unwrap();
        let name = format!("1. {}", "中".repeat(88));
        for _ in 0..2 {
            let path = reserve_path(folder.path(), &name).unwrap();
            let name = path.file_name().unwrap().to_str().unwrap();
            assert!(name.starts_with("1. 中中"), "{name}");
        }
    }

    #[test]
    fn a_name_is_never_hidden_or_empty() {
        for (name, expected) in [
            (".profile", "profile"),
            ("", "download"),
            ("...", "download"),
            (" .. ", "download"),
            ("setup.exe. ", "setup.exe"),
        ] {
            assert_eq!(safe_file_name(name), expected, "{name:?}");
        }
    }
}
