use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::PathBuf,
    time::{Duration, Instant},
};

use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use thiserror::Error;
use url::Url;

const TIME_BETWEEN_ATTEMPTS: Duration = Duration::from_mins(5);

#[derive(Debug, Error)]
pub enum IconError {
    #[error("the file is not a picture that the app can show")]
    UnknownType,
    #[error("the file could not be written: {0}")]
    NotSaved(#[from] io::Error),
}

/// Copies of the organizations' icons, so that the list looks the same while a
/// server is down.
#[derive(Debug, Default)]
pub(crate) struct OrganizationIcons {
    folder: PathBuf,
    /// Each name comes from the address of the icon, which changes with the
    /// icon.
    names: HashSet<String>,
    /// When the app last asked for each address.
    attempts: HashMap<Url, Instant>,
}

impl OrganizationIcons {
    /// Finds the copies of the icons in use, and deletes the others.
    pub(crate) fn load<'a>(folder: PathBuf, icon_urls: impl Iterator<Item = &'a Url>) -> Self {
        let names_in_use: HashSet<String> = icon_urls.map(file_name).collect();
        let mut names = HashSet::new();
        // Without the folder, there are no copies yet.
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            match entry.file_name().into_string() {
                Ok(name) if names_in_use.contains(&name) => {
                    names.insert(name);
                }
                _ => {
                    if let Err(error) = fs::remove_file(entry.path()) {
                        log::warn!("Could not delete the copy of an icon: {error}");
                    }
                }
            }
        }
        Self {
            folder,
            names,
            attempts: HashMap::new(),
        }
    }

    /// The address of the copy, for the app's own page.
    pub(crate) fn copy_url(&self, icon_url: &Url) -> Option<Url> {
        let name = file_name(icon_url);
        if !self.names.contains(&name) {
            return None;
        }
        // Tauri gives a scheme of the app another form on Windows.
        let origin = if cfg!(windows) {
            "http://icon.localhost"
        } else {
            "icon://localhost"
        };
        Url::parse(&format!("{origin}/{name}")).ok()
    }

    /// Reads a copy, and says which type of file it is.
    pub(crate) fn read(&self, name: &str) -> Option<(&'static str, Vec<u8>)> {
        // A name that isn't known could lead to another file.
        let name = self.names.get(name)?;
        let content = fs::read(self.folder.join(name)).ok()?;
        Some((content_type(&content)?, content))
    }

    /// Whether to load an icon now. It is not asked for again at once.
    pub(crate) fn start_attempt(&mut self, icon_url: &Url, now: Instant) -> bool {
        let is_due = !self.names.contains(&file_name(icon_url))
            && self
                .attempts
                .get(icon_url)
                .is_none_or(|last| now.duration_since(*last) >= TIME_BETWEEN_ATTEMPTS);
        if is_due {
            self.attempts.insert(icon_url.clone(), now);
        }
        is_due
    }

    /// Makes the next attempt happen without a wait.
    pub(crate) fn forget_attempt(&mut self, icon_url: &Url) {
        self.attempts.remove(icon_url);
    }

    /// Deletes the copy, and loads the icon at once if it is needed again.
    pub(crate) fn remove(&mut self, icon_url: &Url) {
        self.forget_attempt(icon_url);
        let name = file_name(icon_url);
        if self.names.remove(&name)
            && let Err(error) = fs::remove_file(self.folder.join(name))
        {
            log::warn!("Could not delete the copy of an icon: {error}");
        }
    }

    pub(crate) fn save(&mut self, icon_url: &Url, content: &[u8]) -> Result<(), IconError> {
        content_type(content).ok_or(IconError::UnknownType)?;
        fs::create_dir_all(&self.folder)?;
        let name = file_name(icon_url);
        let mut file = NamedTempFile::new_in(&self.folder)?;
        io::Write::write_all(&mut file, content)?;
        file.persist(self.folder.join(&name))
            .map_err(|error| error.error)?;
        self.names.insert(name);
        Ok(())
    }
}

fn file_name(icon_url: &Url) -> String {
    hex::encode(Sha256::digest(icon_url.as_str()))
}

/// Leaves out SVG, which is a document that can contain scripts and links.
fn content_type(content: &[u8]) -> Option<&'static str> {
    match content {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nicon";

    fn icon_url(version: u32) -> Url {
        format!("https://a.test/icon.png?version={version}")
            .parse()
            .unwrap()
    }

    fn load(folder: &TempDir, icon_urls: &[&Url]) -> OrganizationIcons {
        OrganizationIcons::load(folder.path().join("icons"), icon_urls.iter().copied())
    }

    fn name_of_copy(icons: &OrganizationIcons, icon_url: &Url) -> Option<String> {
        let url = icons.copy_url(icon_url)?;
        Some(url.path().trim_start_matches('/').to_owned())
    }

    #[test]
    fn a_copy_is_there_after_a_restart() {
        let folder = TempDir::new().unwrap();
        let url = icon_url(1);
        let mut icons = load(&folder, &[&url]);
        assert_eq!(icons.copy_url(&url), None);

        icons.save(&url, PNG).unwrap();

        for icons in [icons, load(&folder, &[&url])] {
            let name = name_of_copy(&icons, &url).unwrap();
            assert_eq!(icons.read(&name), Some(("image/png", PNG.to_vec())));
        }
    }

    #[test]
    fn a_copy_that_no_organization_uses_is_deleted() {
        let folder = TempDir::new().unwrap();
        let mut icons = load(&folder, &[]);
        icons.save(&icon_url(1), PNG).unwrap();
        icons.save(&icon_url(2), PNG).unwrap();

        let icons = load(&folder, &[&icon_url(2)]);

        assert_eq!(icons.copy_url(&icon_url(1)), None);
        assert!(icons.copy_url(&icon_url(2)).is_some());
        assert_eq!(fs::read_dir(&icons.folder).unwrap().count(), 1);
    }

    #[test]
    fn only_pictures_are_saved() {
        let folder = TempDir::new().unwrap();
        let mut icons = load(&folder, &[]);
        for content in [b"<svg>".as_slice(), b"<html>", b""] {
            assert!(matches!(
                icons.save(&icon_url(1), content),
                Err(IconError::UnknownType)
            ));
        }
        assert_eq!(icons.copy_url(&icon_url(1)), None);
    }

    #[test]
    fn no_other_file_can_be_read() {
        let folder = TempDir::new().unwrap();
        fs::write(folder.path().join("secret.png"), PNG).unwrap();
        let mut icons = load(&folder, &[]);
        icons.save(&icon_url(1), PNG).unwrap();

        for name in ["../secret.png", "", "."] {
            assert_eq!(icons.read(name), None, "{name}");
        }
    }

    #[test]
    fn an_icon_that_fails_is_not_asked_for_again_at_once() {
        let folder = TempDir::new().unwrap();
        let url = icon_url(1);
        let mut icons = load(&folder, &[&url]);
        let start = Instant::now();

        assert!(icons.start_attempt(&url, start));
        assert!(!icons.start_attempt(&url, start));
        assert!(icons.start_attempt(&url, start + TIME_BETWEEN_ATTEMPTS));

        // The server is back.
        icons.forget_attempt(&url);
        assert!(icons.start_attempt(&url, start));

        icons.save(&url, PNG).unwrap();
        icons.forget_attempt(&url);
        assert!(!icons.start_attempt(&url, start));
    }

    #[test]
    fn each_type_of_picture_is_recognized() {
        for (content, name) in [
            (PNG, "image/png"),
            (b"\xff\xd8\xff\xe0", "image/jpeg"),
            (b"GIF89a", "image/gif"),
            (b"RIFF\x24\x00\x00\x00WEBPVP8 ", "image/webp"),
        ] {
            assert_eq!(content_type(content), Some(name));
        }
        assert_eq!(content_type(b"RIFF\x24\x00\x00\x00WAVEfmt "), None);
    }
}
