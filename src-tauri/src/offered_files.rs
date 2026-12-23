//! The files that the page of an organization may have, because the user dropped or
//! pasted them there, on Linux.
//!
//! The app tells the page that there are some. The page then asks for files like
//! for any upload, and the app answers with these in place of the user. The page
//! never tells the app which files it wants.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

use tauri::{AppHandle, Manager, Webview, async_runtime};
use tokio::time;
use uuid::Uuid;
use webkit2gtk::{FileChooserRequestExt, WebViewExt, glib};
use zulip_desktop_core::OrganizationId;

use crate::app_state::lock;

/// How long the page can ask for the files. It does that at once.
const ANSWER_TIME: Duration = Duration::from_secs(2);

/// How long a network folder can take to answer. Later, the user can be somewhere
/// else in the page.
const LONGEST_CHECK: Duration = Duration::from_secs(10);

/// What is here isn't stored on the disk. It shows running programs and devices.
const SYSTEM_FOLDERS: [&str; 3] = ["/dev", "/proc", "/sys"];

/// The last files for each page.
#[derive(Default)]
pub(crate) struct OfferedFiles(Mutex<HashMap<OrganizationId, Offer>>);

struct Offer {
    /// Another site in a frame of the page can also ask for files, but doesn't
    /// know this.
    key: String,
    time: Instant,
    files: Vec<String>,
}

impl OfferedFiles {
    /// Returns the key for the page, or `None` if there are no files.
    fn add(
        &self,
        organization_id: OrganizationId,
        files: Vec<String>,
        now: Instant,
    ) -> Option<String> {
        if files.is_empty() {
            return None;
        }
        let key = Uuid::new_v4().to_string();
        let offer = Offer {
            key: key.clone(),
            time: now,
            files,
        };
        lock(&self.0).insert(organization_id, offer);
        Some(key)
    }

    fn answer(
        &self,
        organization_id: OrganizationId,
        types: &[impl AsRef<str>],
        now: Instant,
    ) -> Answer {
        let mut offers = lock(&self.0);
        let is_for_offer = offers.get(&organization_id).is_some_and(|offer| {
            types
                .iter()
                .any(|name| name.as_ref().strip_prefix("application/") == Some(&offer.key))
        });
        if !is_for_offer {
            return Answer::AskUser;
        }
        match offers.remove(&organization_id) {
            Some(offer) if now.duration_since(offer.time) < ANSWER_TIME => {
                Answer::Files(offer.files)
            }
            _ => Answer::Nothing,
        }
    }
}

/// What happens when a page asks for files.
#[derive(Debug, Eq, PartialEq)]
enum Answer {
    Files(Vec<String>),
    Nothing,
    AskUser,
}

/// Lets a page ask for these files once. Returns the key for the page, or `None`
/// if there are no files.
pub(crate) fn offer(
    app: &AppHandle,
    organization_id: OrganizationId,
    files: Vec<String>,
) -> Option<String> {
    app.state::<OfferedFiles>()
        .add(organization_id, files, Instant::now())
}

pub(crate) fn watch(webview: &Webview, organization_id: OrganizationId) -> tauri::Result<()> {
    let app = webview.app_handle().clone();
    webview.with_webview(move |webview| {
        webview.inner().connect_run_file_chooser(move |_, request| {
            let offered_files = app.state::<OfferedFiles>();
            match offered_files.answer(organization_id, &request.mime_types(), Instant::now()) {
                Answer::Files(files) => {
                    let files: Vec<&str> = files.iter().map(String::as_str).collect();
                    request.select_files(&files);
                }
                Answer::Nothing => request.cancel(),
                Answer::AskUser => return false,
            }
            true
        });
    })
}

/// Leaves out everything that isn't on this computer.
pub(crate) fn local_paths(addresses: &[impl AsRef<str>]) -> Vec<PathBuf> {
    addresses
        .iter()
        .filter_map(|address| glib::filename_from_uri(address.as_ref()).ok())
        .filter_map(|(path, host)| host.is_none().then_some(path))
        .collect()
}

/// Leaves out folders, and what only looks like a file.
pub(crate) async fn existing_files(paths: Vec<PathBuf>) -> Vec<String> {
    find_files(paths, Some).await
}

/// Like `existing_files`, but follows links. So the user can read which files
/// these really are.
pub(crate) async fn real_files(paths: Vec<PathBuf>) -> Vec<String> {
    find_files(paths, |path| path.canonicalize().ok()).await
}

/// A folder on the network can answer late or never, so another thread looks at
/// the paths.
async fn find_files(paths: Vec<PathBuf>, follow: fn(PathBuf) -> Option<PathBuf>) -> Vec<String> {
    let files = async_runtime::spawn_blocking(move || {
        paths
            .into_iter()
            .filter(|path| path.is_file() && !is_in_system_folder(path))
            .filter_map(follow)
            .filter_map(|path| path.into_os_string().into_string().ok())
            .collect()
    });
    match time::timeout(LONGEST_CHECK, files).await {
        Ok(Ok(files)) => files,
        Ok(Err(error)) => {
            log::error!("Could not look at the files: {error}");
            Vec::new()
        }
        Err(_) => {
            log::warn!("The folder of the files doesn't answer");
            Vec::new()
        }
    }
}

fn is_in_system_folder(path: &Path) -> bool {
    // Links there lead out again, so the path has to be followed step by step.
    path.ancestors().any(|path| {
        path.canonicalize()
            .is_ok_and(|path| SYSTEM_FOLDERS.iter().any(|folder| path.starts_with(folder)))
    })
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    fn offer_file(files: &OfferedFiles, id: OrganizationId, now: Instant) -> [String; 1] {
        let key = files.add(id, vec!["/file".to_owned()], now).unwrap();
        [format!("application/{key}")]
    }

    #[test]
    fn a_page_gets_files_once() {
        let now = Instant::now();
        let files = OfferedFiles::default();
        let [id, other_id] = [(); 2].map(|()| OrganizationId::generate());
        let accepted = offer_file(&files, id, now);

        assert_eq!(files.answer(id, &["image/png"], now), Answer::AskUser);
        assert_eq!(
            files.answer(id, &["application/other"], now),
            Answer::AskUser
        );
        assert_eq!(files.answer(other_id, &accepted, now), Answer::AskUser);
        assert_eq!(
            files.answer(id, &accepted, now),
            Answer::Files(vec!["/file".to_owned()])
        );
        assert_eq!(files.answer(id, &accepted, now), Answer::AskUser);
        assert_eq!(files.add(id, Vec::new(), now), None);
    }

    #[test]
    fn a_page_gets_files_only_at_once() {
        let now = Instant::now();
        let files = OfferedFiles::default();
        let id = OrganizationId::generate();
        let accepted = offer_file(&files, id, now);

        let answer = files.answer(id, &accepted, now + ANSWER_TIME);

        assert_eq!(answer, Answer::Nothing);
    }

    #[test]
    fn only_files_on_this_computer_count() {
        let file = tempfile::Builder::new().prefix("a b").tempfile().unwrap();
        let address = glib::filename_to_uri(file.path(), None).unwrap();
        let folder = glib::filename_to_uri(file.path().parent().unwrap(), None).unwrap();

        let paths = local_paths(&[
            address.as_str(),
            folder.as_str(),
            "https://example.com/",
            "file://elsewhere/file",
            "file:///no/such/file",
        ]);
        let files = async_runtime::block_on(existing_files(paths));

        assert_eq!(files, [file.path().to_str().unwrap()]);
    }

    #[test]
    fn a_link_to_a_file_can_be_followed() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().canonicalize().unwrap();
        let [file, link] = ["file", "link"].map(|name| folder.join(name));
        std::fs::write(&file, "").unwrap();
        symlink(&file, &link).unwrap();
        let detour = format!("{}{}./file", folder.display(), "/".repeat(1000));

        let files = async_runtime::block_on(real_files(vec![link.clone(), detour.into()]));
        assert_eq!(files, [file.to_str().unwrap(); 2]);
        let files = async_runtime::block_on(existing_files(vec![link.clone()]));
        assert_eq!(files, [link.to_str().unwrap()]);
    }

    #[test]
    fn a_page_never_gets_the_files_of_the_system() {
        let folder = tempfile::tempdir().unwrap();
        let link = folder.path().join("link");
        symlink("/proc/version", &link).unwrap();
        let paths = [
            link,
            "/proc/version".into(),
            "/home/../proc/version".into(),
            // This leads out of the folder.
            "/proc/self/cwd/Cargo.toml".into(),
        ];
        for path in &paths {
            assert!(path.is_file(), "{}", path.display());
        }

        let files = async_runtime::block_on(existing_files(paths.to_vec()));

        assert_eq!(files, Vec::<String>::new());
    }
}
