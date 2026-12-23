//! Gives a picture that the user pastes to the page, such as a screenshot.
//!
//! `WebKitGTK` 2.52 tells a page only that something was pasted. Later versions
//! give it the picture (<https://bugs.webkit.org/show_bug.cgi?id=325114>), and
//! then the page doesn't ask for this.

use std::{sync::Mutex, time::Duration};

use gtk::{Clipboard, gdk};
use tauri::{AppHandle, Manager, Webview, async_runtime};
use tokio::{
    sync::oneshot::{self, Receiver},
    time,
};
use webkit2gtk::{
    ContextMenuAction, ContextMenuExt, ContextMenuItem, ContextMenuItemExt, WebView, WebViewExt,
    gio::{SimpleAction, prelude::ActionExt},
    glib::object::ObjectExt,
};
use zulip_desktop_core::OrganizationId;

use crate::{app_state::lock, i18n::tr, pages};

/// Some programs answer with their text, whatever the app asks for.
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
/// A page asks as soon as it hears of the paste, but on a busy computer that can
/// take many seconds.
const LONGEST_WAIT: Duration = Duration::from_secs(60);

/// The picture that the user pasted last, for the page where they did it.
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
}

impl PastedPicture {
    /// Returns the number of the paste.
    fn keep(&self, organization_id: OrganizationId, picture: Receiver<Vec<u8>>) -> u64 {
        let mut pastes = lock(&self.0);
        pastes.count += 1;
        let number = pastes.count;
        pastes.last = Some(Paste {
            number,
            organization_id,
            picture,
        });
        number
    }

    fn take(&self, organization_id: OrganizationId) -> Option<Receiver<Vec<u8>>> {
        lock(&self.0)
            .last
            .take_if(|paste| paste.organization_id == organization_id)
            .map(|paste| paste.picture)
    }

    /// Does nothing if the user has pasted again.
    fn forget(&self, number: u64) {
        lock(&self.0).last.take_if(|paste| paste.number == number);
    }
}

/// Reads the picture that the user pastes into the page now. The page can ask for
/// it later, but never for something that is copied after the paste.
///
/// This has to run on the main thread, like everything of GTK.
pub(crate) fn keep(app: &AppHandle, organization_id: OrganizationId) {
    // The page of another site, such as a login, can't ask.
    if !pages::is_at_home(app, organization_id) {
        return;
    }
    let (sender, picture) = oneshot::channel();
    Clipboard::get(&gdk::SELECTION_CLIPBOARD).request_contents(
        &gdk::Atom::intern("image/png"),
        move |_, contents| {
            let _ = sender.send(contents.data());
        },
    );
    let number = app.state::<PastedPicture>().keep(organization_id, picture);
    let app = app.clone();
    async_runtime::spawn(async move {
        time::sleep(LONGEST_WAIT).await;
        app.state::<PastedPicture>().forget(number);
    });
}

/// Replaces "Paste" in the context menu, which belongs to the web view and doesn't
/// tell the app about a paste.
pub(crate) fn watch_context_menu(
    webview: &Webview,
    organization_id: OrganizationId,
) -> tauri::Result<()> {
    let app = webview.app_handle().clone();
    webview.with_webview(move |webview| {
        webview
            .inner()
            .connect_context_menu(move |webview, menu, _, _| {
                for (position, item) in (0..).zip(menu.items()) {
                    if item.stock_action() == ContextMenuAction::Paste {
                        let is_enabled = item.gaction().is_some_and(|action| action.is_enabled());
                        let action = paste_action(&app, webview, organization_id);
                        action.set_enabled(is_enabled);
                        menu.remove(&item);
                        menu.insert(
                            &ContextMenuItem::from_gaction(&action, &tr("Paste"), None),
                            position,
                        );
                    }
                }
                // The menu opens as usual.
                false
            });
    })
}

fn paste_action(
    app: &AppHandle,
    webview: &WebView,
    organization_id: OrganizationId,
) -> SimpleAction {
    let action = SimpleAction::new("paste", None);
    let app = app.clone();
    let webview = webview.downgrade();
    action.connect_activate(move |_, _| {
        if let Some(webview) = webview.upgrade() {
            keep(&app, organization_id);
            webview.execute_editing_command("Paste");
        }
    });
    action
}

/// Returns the picture as a PNG file, or `None` if there is none for this page.
/// A page gets it only once.
pub(crate) async fn read(app: &AppHandle, organization_id: OrganizationId) -> Option<Vec<u8>> {
    let picture = app.state::<PastedPicture>().take(organization_id)?;
    let picture = picture.await.ok()?;
    picture.starts_with(PNG_SIGNATURE).then_some(picture)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paste(last: &PastedPicture, organization_id: OrganizationId, picture: &[u8]) -> u64 {
        let (sender, receiver) = oneshot::channel();
        sender.send(picture.to_vec()).unwrap();
        last.keep(organization_id, receiver)
    }

    fn take(last: &PastedPicture, organization_id: OrganizationId) -> Option<Vec<u8>> {
        last.take(organization_id)?.try_recv().ok()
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
