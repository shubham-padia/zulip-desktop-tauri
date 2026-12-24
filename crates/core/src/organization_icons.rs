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

/// Zulip makes icons of 100 pixels. In memory, a picture has four bytes for each
/// pixel, so a small file could take gigabytes.
const LONGEST_SIDE: u32 = 2048;

#[derive(Debug, Error)]
pub enum IconError {
    #[error("the file is not a small, still PNG picture")]
    Unusable,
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

    /// Reads a copy, which is a PNG.
    pub(crate) fn read(&self, name: &str) -> Option<Vec<u8>> {
        // A name that isn't known could lead to another file.
        let name = self.names.get(name)?;
        let content = fs::read(self.folder.join(name)).ok()?;
        is_small_png(&content).then_some(content)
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

    /// Deletes the copies of all other icons, and loads them at once if they are
    /// needed again.
    pub(crate) fn keep_only(&mut self, icon_urls: &[Url]) {
        self.attempts.retain(|url, _| icon_urls.contains(url));
        let names_in_use: HashSet<String> = icon_urls.iter().map(file_name).collect();
        for name in self.names.extract_if(|name| !names_in_use.contains(name)) {
            if let Err(error) = fs::remove_file(self.folder.join(name)) {
                log::warn!("Could not delete the copy of an icon: {error}");
            }
        }
    }

    pub(crate) fn save(&mut self, icon_url: &Url, content: &[u8]) -> Result<(), IconError> {
        if !is_small_png(content) {
            return Err(IconError::Unusable);
        }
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

/// Zulip makes a PNG of each icon. The start of another type can say one size while
/// the web view shows a larger one. An SVG can contain scripts and links.
fn is_small_png(content: &[u8]) -> bool {
    let Some(size) = content.strip_prefix(b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR") else {
        return false;
    };
    let [w0, w1, w2, w3, h0, h1, h2, h3, ..] = *size else {
        return false;
    };
    let width = u32::from_be_bytes([w0, w1, w2, w3]);
    let height = u32::from_be_bytes([h0, h1, h2, h3]);
    // WebKit keeps every picture of an animation in memory.
    let is_animated = content.windows(4).any(|name| name == b"acTL");
    width.max(height) <= LONGEST_SIDE && !is_animated
}

#[cfg(test)]
pub(crate) mod tests {
    use tempfile::TempDir;

    use super::*;

    /// The start of a file, up to the size of the picture.
    pub(crate) const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x64\0\0\0\x64";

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
            assert_eq!(icons.read(&name), Some(PNG.to_vec()));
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
    fn only_small_png_pictures_are_saved() {
        let folder = TempDir::new().unwrap();
        let mut icons = load(&folder, &[]);
        let mut too_large = PNG.to_vec();
        too_large[16..20].copy_from_slice(&20_000_u32.to_be_bytes());
        let mut too_tall = PNG.to_vec();
        too_tall[20..24].copy_from_slice(&20_000_u32.to_be_bytes());
        let animated = [PNG, b"\x08\0\0\0\0\0\0\0\0\0\0\0\x08acTL"].concat();
        for content in [
            &b"<svg>"[..],
            b"<html>",
            b"",
            &too_large,
            &too_tall,
            &animated,
            &PNG[..20],
            b"GIF89a\x64\0\x64\0\0\0\0",
            b"\xff\xd8\xff\xc0\0\x11\x08\0\x64\0\x64\x03",
        ] {
            assert!(matches!(
                icons.save(&icon_url(1), content),
                Err(IconError::Unusable)
            ));
        }
        assert_eq!(icons.copy_url(&icon_url(1)), None);
    }

    #[test]
    fn a_copy_of_another_type_is_not_shown() {
        let folder = TempDir::new().unwrap();
        let url = icon_url(1);
        let icons = load(&folder, &[]);
        fs::create_dir_all(&icons.folder).unwrap();
        fs::write(
            icons.folder.join(file_name(&url)),
            b"GIF89a\x64\0\x64\0\0\0\0",
        )
        .unwrap();

        let icons = load(&folder, &[&url]);

        let name = name_of_copy(&icons, &url).unwrap();
        assert_eq!(icons.read(&name), None);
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
}
