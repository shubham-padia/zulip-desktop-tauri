//! Gives a page the files that the user drops on it, on Linux.
//!
//! Since version 2.50, `WebKitGTK` gives a page no dropped files at all, because
//! a page could name any file in a drag that it started itself
//! (CVE-2025-13947). See <https://bugs.webkit.org/show_bug.cgi?id=323277>.
//!
//! So the app takes the drop, and offers the files to the page.

use std::{cell::RefCell, mem, path::PathBuf, rc::Rc};

use gtk::{
    gdk::DragContext,
    glib,
    prelude::{DragContextExtManual, WidgetExt},
};
use tauri::{AppHandle, Manager, Webview, async_runtime};
use zulip_desktop_core::OrganizationId;

use crate::{
    bridge::{PageConnections, PageMessage},
    offered_files::{self, existing_files, local_paths},
};

/// The number that `WebKitGTK` gives to a list of addresses, in the data of a
/// drag.
const URI_LIST: u32 = 2;

/// The files that are over a page.
#[derive(Default)]
struct Files {
    is_drag_over: bool,
    dragged: Vec<PathBuf>,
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
                async_runtime::spawn(async move {
                    let files = existing_files(paths).await;
                    if let Some(key) = offered_files::offer(&app, organization_id, files) {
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
}
