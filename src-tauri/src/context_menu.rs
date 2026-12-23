//! Changes the menu that `WebKitGTK` opens for a right click in a page.

use gtk::{Clipboard, gdk};
use tauri::{AppHandle, Manager, Url, Webview};
use webkit2gtk::{
    ContextMenu, ContextMenuAction, ContextMenuExt, ContextMenuItem, ContextMenuItemExt,
    HitTestResultExt, WebView, WebViewExt,
    gio::{SimpleAction, prelude::ActionExt},
    glib::{Uri, object::ObjectExt},
};
use zulip_desktop_core::OrganizationId;

use crate::{i18n::tr, pasted_picture};

pub(crate) fn watch(webview: &Webview, organization_id: OrganizationId) -> tauri::Result<()> {
    let app = webview.app_handle().clone();
    webview.with_webview(move |webview| {
        webview
            .inner()
            .connect_context_menu(move |webview, menu, _, place| {
                for (position, item) in (0..).zip(menu.items()) {
                    match item.stock_action() {
                        ContextMenuAction::Paste => {
                            let action = paste(&app, webview, organization_id);
                            action.set_enabled(is_enabled(&item));
                            replace(menu, position, &item, &action, &tr("Paste"));
                        }
                        ContextMenuAction::CopyLinkToClipboard => {
                            let link = place.link_uri();
                            if let Some(address) = link.as_deref().and_then(email_address) {
                                let action = copy_text(address);
                                let label = tr("Copy email address");
                                replace(menu, position, &item, &action, &label);
                            }
                        }
                        _ => {}
                    }
                }
                // The menu opens as usual.
                false
            });
    })
}

fn is_enabled(item: &ContextMenuItem) -> bool {
    item.gaction().is_some_and(|action| action.is_enabled())
}

fn replace(
    menu: &ContextMenu,
    position: i32,
    item: &ContextMenuItem,
    action: &SimpleAction,
    label: &str,
) {
    menu.remove(item);
    menu.insert(
        &ContextMenuItem::from_gaction(action, label, None),
        position,
    );
}

/// The menu of the web view doesn't tell the app about a paste.
fn paste(app: &AppHandle, webview: &WebView, organization_id: OrganizationId) -> SimpleAction {
    let action = SimpleAction::new("paste", None);
    let app = app.clone();
    let webview = webview.downgrade();
    action.connect_activate(move |_, _| {
        if let Some(webview) = webview.upgrade() {
            pasted_picture::keep(&app, organization_id);
            webview.execute_editing_command("Paste");
        }
    });
    action
}

fn copy_text(text: String) -> SimpleAction {
    let action = SimpleAction::new("copy-text", None);
    action.connect_activate(move |_, _| {
        Clipboard::get(&gdk::SELECTION_CLIPBOARD).set_text(&text);
    });
    action
}

fn email_address(link: &str) -> Option<String> {
    let link = Url::parse(link).ok()?;
    if link.scheme() != "mailto" {
        return None;
    }
    let address = Uri::unescape_string(link.path(), None)
        // A line break could end a command where the user pastes this.
        .filter(|address| !address.contains(char::is_control));
    Some(address.map_or_else(|| link.path().to_owned(), Into::into))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copied_email_address_is_only_the_address() {
        assert_eq!(
            email_address("mailto:a%2Bb@example.com?subject=Hello").as_deref(),
            Some("a+b@example.com")
        );
        for address in [
            "%zz@example.com",
            "a%0Ab@example.com",
            "a%0Db@example.com",
            "a%1Bb@example.com",
            "a%7Fb@example.com",
        ] {
            let link = format!("mailto:{address}");
            assert_eq!(email_address(&link).as_deref(), Some(address));
        }
        assert_eq!(
            email_address("https://example.com/mailto:a@example.com"),
            None
        );
    }
}
