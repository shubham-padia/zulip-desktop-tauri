//! Gives the page what the user pastes: a picture, such as a screenshot, or files
//! that they copied in a file manager.
//!
//! `WebKitGTK` 2.52 tells a page only that something was pasted. Later versions
//! give it the picture (<https://bugs.webkit.org/show_bug.cgi?id=325114>), and
//! then the page doesn't ask for this.

use std::{path::PathBuf, sync::Mutex, time::Duration};

use gtk::{Clipboard, gdk};
use tauri::{AppHandle, Manager, async_runtime};
use tokio::{
    sync::oneshot::{self, Receiver},
    time,
};
use zulip_desktop_core::{OrganizationId, isolate, list_files};

use crate::{
    app_state::{AppState, lock},
    confirm::{self, Question},
    i18n::{display_name, tr, tr_with},
    offered_files::{local_paths, real_files},
    pages,
};

/// Some programs answer with their text, whatever the app asks for.
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
/// The addresses of copied files, in the kinds of data that only file managers use.
/// The first is from GNOME, Xfce and others, and the second from KDE.
///
/// An address in `text/uri-list` can also come from a website.
const COPIED_FILES: [&str; 2] = ["x-special/gnome-copied-files", "application/x-kde4-urilist"];
/// A page asks as soon as it hears of the paste, but on a busy computer that can
/// take many seconds.
const LONGEST_WAIT: Duration = Duration::from_secs(60);

/// What the user pasted last, for the page where they did it.
#[derive(Default)]
pub(crate) struct PastedPicture(Mutex<Pastes>);

#[derive(Default)]
struct Pastes {
    count: u64,
    last: Option<Paste>,
}

struct Paste {
    number: u64,
    organization_id: OrganizationId,
    picture: Receiver<Vec<u8>>,
    files: Receiver<Vec<PathBuf>>,
}

impl PastedPicture {
    /// Returns the number of the paste.
    fn keep(
        &self,
        organization_id: OrganizationId,
        picture: Receiver<Vec<u8>>,
        files: Receiver<Vec<PathBuf>>,
    ) -> u64 {
        let mut pastes = lock(&self.0);
        pastes.count += 1;
        let number = pastes.count;
        pastes.last = Some(Paste {
            number,
            organization_id,
            picture,
            files,
        });
        number
    }

    fn take(&self, organization_id: OrganizationId) -> Option<Paste> {
        lock(&self.0)
            .last
            .take_if(|paste| paste.organization_id == organization_id)
    }

    /// Does nothing if the user has pasted again.
    fn forget(&self, number: u64) {
        lock(&self.0).last.take_if(|paste| paste.number == number);
    }
}

/// Reads the picture or the files that the user pastes into the page now. The page
/// can ask for them later, but never for something that is copied after the paste.
///
/// This has to run on the main thread, like everything of GTK.
pub(crate) fn keep(app: &AppHandle, organization_id: OrganizationId) {
    // The page of another site, such as a login, can't ask.
    if !pages::is_at_home(app, organization_id) {
        return;
    }
    let clipboard = Clipboard::get(&gdk::SELECTION_CLIPBOARD);
    let (sender, picture) = oneshot::channel();
    clipboard.request_contents(&gdk::Atom::intern("image/png"), move |_, contents| {
        let _ = sender.send(contents.data());
    });
    let (sender, files) = oneshot::channel();
    clipboard.request_contents(&gdk::Atom::intern("TARGETS"), move |clipboard, kinds| {
        let kinds = kinds.targets().unwrap_or_default();
        let kinds: Vec<_> = kinds.into_iter().map(gdk::Atom::name).collect();
        if let Some(kind) = kind_of_copied_files(&kinds) {
            clipboard.request_contents(&gdk::Atom::intern(kind), move |_, contents| {
                let _ = sender.send(read_copied_files(&contents.data()));
            });
        }
    });
    let pasted_picture = app.state::<PastedPicture>();
    let number = pasted_picture.keep(organization_id, picture, files);
    let app = app.clone();
    async_runtime::spawn(async move {
        time::sleep(LONGEST_WAIT).await;
        app.state::<PastedPicture>().forget(number);
    });
}

fn kind_of_copied_files(kinds: &[impl AsRef<str>]) -> Option<&'static str> {
    COPIED_FILES
        .into_iter()
        .find(|name| kinds.iter().any(|kind| kind.as_ref() == *name))
}

/// Reads one address on each line. GNOME begins with the word "copy" or "cut".
fn read_copied_files(contents: &[u8]) -> Vec<PathBuf> {
    let contents = String::from_utf8_lossy(contents);
    let addresses: Vec<&str> = contents
        .lines()
        .map(|line| line.trim_end_matches('\0'))
        .collect();
    local_paths(&addresses)
}

/// Returns the picture as a PNG file, or `None` if there is none for this page.
/// A page gets it only once.
pub(crate) async fn read(app: &AppHandle, organization_id: OrganizationId) -> Option<Vec<u8>> {
    let paste = app.state::<PastedPicture>().take(organization_id)?;
    let picture = paste.picture.await.ok()?;
    picture.starts_with(PNG_SIGNATURE).then_some(picture)
}

/// Returns the files that the user pasted into this page. They can be read only once.
pub(crate) async fn read_files(app: &AppHandle, organization_id: OrganizationId) -> Vec<String> {
    let Some(paste) = app.state::<PastedPicture>().take(organization_id) else {
        return Vec::new();
    };
    real_files(paste.files.await.unwrap_or_default()).await
}

/// Asks the user whether the page may have these files.
///
/// The clipboard can have changed since they copied something, so this names the
/// files.
pub(crate) async fn may_have_files(
    app: &AppHandle,
    organization_id: OrganizationId,
    files: &[String],
) -> bool {
    let name = app.state::<AppState>().read(|state| {
        let organization = state.organizations().get(organization_id)?;
        Some(display_name(state, organization))
    });
    let Some(name) = name else { return false };
    let question = Question {
        title: tr_with(
            "Upload {count, plural, one {# file} other {# files}} to {name}?",
            &[
                ("count", &files.len().to_string()),
                ("name", &isolate(&name)),
            ],
        ),
        text: list_files(files),
        agree: tr("Upload"),
        refuse: tr("Cancel"),
        is_warning: false,
    };
    confirm::is_agreed(app, question).await && are_unchanged(files).await
}

/// Another program can have put a link in the place of a file while the user
/// read the question.
async fn are_unchanged(files: &[String]) -> bool {
    let paths = files.iter().map(PathBuf::from).collect();
    real_files(paths).await == files
}

#[cfg(test)]
mod tests {
    use std::{fs, os::unix::fs::symlink};

    use super::*;

    fn paste(last: &PastedPicture, organization_id: OrganizationId, picture: &[u8]) -> u64 {
        let (sender, receiver) = oneshot::channel();
        sender.send(picture.to_vec()).unwrap();
        let (_, files) = oneshot::channel();
        last.keep(organization_id, receiver, files)
    }

    fn take(last: &PastedPicture, organization_id: OrganizationId) -> Option<Vec<u8>> {
        last.take(organization_id)?.picture.try_recv().ok()
    }

    #[tokio::test]
    async fn a_file_that_became_a_link_is_not_the_same() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().canonicalize().unwrap();
        let [file, other] = ["file", "other"].map(|name| folder.join(name));
        for path in [&file, &other] {
            fs::write(path, "").unwrap();
        }
        let files = [file.to_str().unwrap().to_owned()];
        assert!(are_unchanged(&files).await);

        fs::remove_file(&file).unwrap();
        assert!(!are_unchanged(&files).await);
        symlink(&other, &file).unwrap();
        assert!(!are_unchanged(&files).await);
    }

    #[test]
    fn only_a_file_manager_can_copy_files() {
        assert_eq!(kind_of_copied_files(&["text/uri-list", "text/plain"]), None);
        for kind in COPIED_FILES {
            assert_eq!(kind_of_copied_files(&["text/uri-list", kind]), Some(kind));
        }
    }

    #[test]
    fn the_files_of_every_file_manager_are_found() {
        for contents in [
            "copy\nfile:///a%20b\nfile:///c",
            // PCManFM
            "cut\nfile:///a%20b\nfile:///c\0",
            // KDE
            "file:///a%20b\r\nfile:///c\r\n",
        ] {
            let paths = read_copied_files(contents.as_bytes());
            assert_eq!(paths, ["/a b", "/c"].map(PathBuf::from), "{contents:?}");
        }
        assert_eq!(read_copied_files(b""), Vec::<PathBuf>::new());
    }

    #[test]
    fn only_the_page_of_the_paste_gets_the_picture_and_only_once() {
        let last = PastedPicture::default();
        let [id, other_id] = [(); 2].map(|()| OrganizationId::generate());
        assert_eq!(take(&last, id), None);

        paste(&last, id, b"a");
        assert_eq!(take(&last, other_id), None);
        assert_eq!(take(&last, id).as_deref(), Some(b"a".as_slice()));
        assert_eq!(take(&last, id), None);
    }

    #[test]
    fn a_picture_is_forgotten_but_not_the_one_after_it() {
        let last = PastedPicture::default();
        let id = OrganizationId::generate();
        let first = paste(&last, id, b"a");
        assert!(take(&last, id).is_some());

        let second = paste(&last, id, b"b");
        last.forget(first);
        assert_eq!(take(&last, id).as_deref(), Some(b"b".as_slice()));

        paste(&last, id, b"c");
        last.forget(second);
        let fourth = paste(&last, id, b"d");
        last.forget(fourth);
        assert_eq!(take(&last, id), None);
    }
}
