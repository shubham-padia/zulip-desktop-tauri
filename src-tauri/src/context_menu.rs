//! Changes the menu that `WebKitGTK` opens for a right click in a page.

use tauri::{AppHandle, Manager, Webview};
use webkit2gtk::{
    ContextMenu, ContextMenuAction, ContextMenuExt, ContextMenuItem, ContextMenuItemExt, WebView,
    WebViewExt,
    gio::{SimpleAction, prelude::ActionExt},
    glib::object::ObjectExt,
};
use zulip_desktop_core::OrganizationId;

use crate::{i18n::tr, pasted_picture};

pub(crate) fn watch(webview: &Webview, organization_id: OrganizationId) -> tauri::Result<()> {
    let app = webview.app_handle().clone();
    webview.with_webview(move |webview| {
        webview
            .inner()
            .connect_context_menu(move |webview, menu, _, _| {
                for (position, item) in (0..).zip(menu.items()) {
                    if item.stock_action() == ContextMenuAction::Paste {
                        let action = paste(&app, webview, organization_id);
                        action.set_enabled(is_enabled(&item));
                        replace(menu, position, &item, &action, &tr("Paste"));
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
