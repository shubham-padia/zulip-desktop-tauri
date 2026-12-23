//! Gives a page the files that the user drops on it, on Linux.
//!
//! Since version 2.50, `WebKitGTK` gives a page no dropped files at all, because
//! a page could name any file in a drag that it started itself
//! (CVE-2025-13947). See <https://bugs.webkit.org/show_bug.cgi?id=323277>.
//!
//! So the app takes the drop, and tells the page. The page then asks for files
//! like for any upload, and the app answers with the dropped ones in place of the
//! user. The page never tells the app which files it wants.

use std::{
    cell::RefCell,
    mem,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use gtk::{
    gdk::DragContext,
    glib,
    prelude::{DragContextExtManual, WidgetExt},
};
use tauri::{AppHandle, Manager, Webview, async_runtime};
use uuid::Uuid;
use webkit2gtk::{FileChooserRequestExt, WebViewExt};
use zulip_desktop_core::OrganizationId;

use crate::bridge::{PageConnections, PageMessage};

/// The number that `WebKitGTK` gives to a list of addresses, in the data of a
/// drag.
const URI_LIST: u32 = 2;

/// How long the page can ask for the files after the drop. It does that at once.
const ANSWER_TIME: Duration = Duration::from_secs(2);

/// How long a network folder can take to answer. Later, the user can be somewhere
/// else in the page.
const LONGEST_CHECK: Duration = Duration::from_secs(10);

/// The files that are over a page, and the ones that were dropped there.
#[derive(Default)]
struct Files {
    is_drag_over: bool,
    dragged: Vec<PathBuf>,
    dropped: Option<Drop>,
}

struct Drop {
    /// Another site in a frame of the page can also ask for files, but doesn't
    /// know this.
    key: String,
    time: Instant,
    files: Vec<String>,
}

impl Files {
    /// A drag moves over the page.
    ///
    /// Under Wayland, GTK uses the same object for each drag. So only the moment
    /// when one enters or leaves the page tells it from the one before.
    fn moved(&mut self) {
        if !self.is_drag_over {
            self.is_drag_over = true;
            self.dragged.clear();
        }
    }

    /// The files of a drag have arrived. That can be too late.
    fn received(&mut self, files: Vec<PathBuf>) {
        if self.is_drag_over {
            self.dragged = files;
        }
    }

    /// The drag leaves the page, or its files are dropped right after this.
    const fn left(&mut self) {
        self.is_drag_over = false;
    }

    /// Forgets the files of a drag that has left without a drop.
    fn forget_left(&mut self) {
        if !self.is_drag_over {
            self.dragged.clear();
        }
    }

    /// Returns the key for the page, or `None` if there are no files.
    fn dropped(&mut self, files: Vec<String>, now: Instant) -> Option<String> {
        if files.is_empty() {
            return None;
        }
        let key = Uuid::new_v4().to_string();
        self.dropped = Some(Drop {
            key: key.clone(),
            time: now,
            files,
        });
        Some(key)
    }

    fn answer(&mut self, types: &[impl AsRef<str>], now: Instant) -> Answer {
        let is_for_drop = |drop: &mut Drop| {
            types
                .iter()
                .any(|name| name.as_ref().strip_prefix("application/") == Some(&drop.key))
        };
        match self.dropped.take_if(is_for_drop) {
            Some(drop) if now.duration_since(drop.time) < ANSWER_TIME => Answer::Files(drop.files),
            Some(_) => Answer::Nothing,
            None => Answer::AskUser,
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

pub(crate) fn watch(webview: &Webview, organization_id: OrganizationId) -> tauri::Result<()> {
    let app = webview.app_handle().clone();
    webview.with_webview(move |webview| {
        let webview = webview.inner();
        let files = Rc::new(RefCell::new(Files::default()));

        // `WebKitGTK` asks for the files after this.
        webview.connect_drag_motion({
            let files = files.clone();
            move |_, _, _, _, _| {
                files.borrow_mut().moved();
                false
            }
        });
        webview.connect_drag_data_received({
            let files = files.clone();
            move |_, drag, _, _, data, info, _| {
                if info == URI_LIST && !is_from_app(drag) {
                    files.borrow_mut().received(local_paths(&data.uris()));
                }
            }
        });
        // GTK also says this right before a drop.
        webview.connect_drag_leave({
            let files = files.clone();
            move |_, _, _| {
                files.borrow_mut().left();
                let files = files.clone();
                glib::idle_add_local_once(move || files.borrow_mut().forget_left());
            }
        });
        // `WebKitGTK` only asks for the drop if the page wants it.
        webview.connect_drag_drop({
            let files = files.clone();
            move |webview, drag, x, y, time| {
                if is_from_app(drag) {
                    return false;
                }
                let paths = mem::take(&mut files.borrow_mut().dragged);
                if paths.is_empty() {
                    return false;
                }
                let place = [
                    (x, webview.allocated_width()),
                    (y, webview.allocated_height()),
                ];
                let [x, y] = place.map(|(place, size)| f64::from(place) / f64::from(size.max(1)));
                let app = app.clone();
                let files = files.clone();
                glib::spawn_future_local(async move {
                    let dropped = without_folders(paths).await;
                    let key = files.borrow_mut().dropped(dropped, Instant::now());
                    if let Some(key) = key {
                        tell_page(
                            &app,
                            organization_id,
                            PageMessage::FilesDropped { key, x, y },
                        );
                    }
                });
                drag.drag_finish(true, false, time);
                true
            }
        });
        webview.connect_run_file_chooser(move |_, request| {
            let answer = files
                .borrow_mut()
                .answer(&request.mime_types(), Instant::now());
            match answer {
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

fn tell_page(app: &AppHandle, organization_id: OrganizationId, message: PageMessage) {
    app.state::<PageConnections>()
        .send(app, organization_id, message);
}

/// Whether a page of the app started the drag. The page chose the addresses in
/// it then.
fn is_from_app(drag: &DragContext) -> bool {
    drag.drag_get_source_widget().is_some()
}

/// Leaves out everything that isn't on this computer.
fn local_paths(addresses: &[glib::GString]) -> Vec<PathBuf> {
    addresses
        .iter()
        .filter_map(|address| glib::filename_from_uri(address).ok())
        .filter_map(|(path, host)| host.is_none().then_some(path))
        .collect()
}

/// A folder on the network can answer late or never, so another thread looks at
/// the paths.
async fn without_folders(paths: Vec<PathBuf>) -> Vec<String> {
    let files = async_runtime::spawn_blocking(|| existing_files(paths));
    match glib::future_with_timeout(LONGEST_CHECK, files).await {
        Ok(Ok(files)) => files,
        Ok(Err(error)) => {
            log::error!("Could not look at the dropped files: {error}");
            Vec::new()
        }
        Err(_) => {
            log::warn!("The folder of the dropped files doesn't answer");
            Vec::new()
        }
    }
}

/// Leaves out folders.
fn existing_files(paths: Vec<PathBuf>) -> Vec<String> {
    paths
        .into_iter()
        .filter(|path| path.is_file())
        .filter_map(|path| path.into_os_string().into_string().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file moves over the page.
    fn dragged() -> Files {
        let mut files = Files::default();
        files.moved();
        files.received(vec!["/file".into()]);
        files.moved();
        files
    }

    #[test]
    fn a_page_gets_dropped_files_once() {
        let now = Instant::now();
        let mut files = Files::default();
        let key = files.dropped(vec!["/file".to_owned()], now).unwrap();
        let accepted = [format!("application/{key}")];

        assert_eq!(files.answer(&["image/png"], now), Answer::AskUser);
        assert_eq!(files.answer(&["application/other"], now), Answer::AskUser);
        assert_eq!(
            files.answer(&accepted, now),
            Answer::Files(vec!["/file".to_owned()])
        );
        assert_eq!(files.answer(&accepted, now), Answer::AskUser);
        assert_eq!(files.dropped(Vec::new(), now), None);
    }

    #[test]
    fn a_page_gets_dropped_files_only_at_once() {
        let now = Instant::now();
        let mut files = Files::default();
        let key = files.dropped(vec!["/file".to_owned()], now).unwrap();

        let answer = files.answer(&[format!("application/{key}")], now + ANSWER_TIME);

        assert_eq!(answer, Answer::Nothing);
    }

    #[test]
    fn a_page_never_gets_files_that_left_again() {
        // The next drag has no files, and enters before or after the app is idle.
        for is_idle_between in [true, false] {
            let mut files = dragged();
            files.left();
            if is_idle_between {
                files.forget_left();
            }
            files.moved();
            files.left();
            assert_eq!(files.dragged, Vec::<PathBuf>::new());
        }

        let mut files = Files::default();
        files.moved();
        files.left();
        files.received(vec!["/late".into()]);
        assert_eq!(files.dragged, Vec::<PathBuf>::new());
    }

    #[test]
    fn only_files_on_this_computer_count() {
        let file = tempfile::Builder::new().prefix("a b").tempfile().unwrap();
        let address = glib::filename_to_uri(file.path(), None).unwrap();
        let folder = glib::filename_to_uri(file.path().parent().unwrap(), None).unwrap();

        let paths = local_paths(&[
            address,
            folder,
            "https://example.com/".into(),
            "file://elsewhere/file".into(),
            "file:///no/such/file".into(),
        ]);
        let files = existing_files(paths);

        assert_eq!(files, [file.path().to_str().unwrap()]);
    }
}
