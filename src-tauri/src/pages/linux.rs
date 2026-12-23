//! What `WebKitGTK` leaves to the app in the page of an organization.

use tauri::{Manager, Url, Webview};
use webkit2gtk::{LoadEvent, NetworkError, PolicyError, SettingsExt, WebViewExt};
use zulip_desktop_core::OrganizationId;

use super::ArrivedPages;
use crate::{app_state, crashes, drops, pasted_picture, print, spelling};

pub(super) fn prepare(webview: &Webview, organization_id: OrganizationId) -> tauri::Result<()> {
    let_logins_open_browser(webview)?;
    watch_for_arrivals(webview, organization_id)?;
    watch_for_crash(webview, organization_id)?;
    watch_for_hang(webview, organization_id)?;
    watch_for_failed_load(webview, organization_id)?;
    drops::watch(webview, organization_id)?;
    pasted_picture::watch_context_menu(webview, organization_id)?;
    print::watch(webview, organization_id)?;
    spelling::choose_languages(webview)
}

/// The login page opens the browser by itself. By default, `WebKitGTK` blocks
/// that without a click.
fn let_logins_open_browser(webview: &Webview) -> tauri::Result<()> {
    webview.with_webview(|webview| {
        if let Some(settings) = webview.inner().settings() {
            settings.set_javascript_can_open_windows_automatically(true);
        }
    })
}

/// Keeps the address of the page that is there, see `ArrivedPages`.
fn watch_for_arrivals(webview: &Webview, organization_id: OrganizationId) -> tauri::Result<()> {
    let app = webview.app_handle().clone();
    webview.with_webview(move |webview| {
        webview.inner().connect_load_changed(move |webview, event| {
            if event == LoadEvent::Committed
                && let Some(url) = webview.uri().and_then(|url| Url::parse(&url).ok())
            {
                app.state::<ArrivedPages>().arrived(organization_id, url);
            }
        });
    })
}

/// Tauri only does this on macOS. On Windows, WebView2 shows a page with a
/// button to load the crashed one again.
fn watch_for_crash(webview: &Webview, organization_id: OrganizationId) -> tauri::Result<()> {
    let app = webview.app_handle().clone();
    webview.with_webview(move |webview| {
        webview.inner().connect_web_process_terminated(move |_, _| {
            crashes::recover(&app, organization_id);
        });
    })
}

/// Only WebKitGTK tells an app that a page doesn't respond, unless the app uses
/// unsafe code.
fn watch_for_hang(webview: &Webview, organization_id: OrganizationId) -> tauri::Result<()> {
    let app = webview.app_handle().clone();
    webview.with_webview(move |webview| {
        webview
            .inner()
            .connect_is_web_process_responsive_notify(move |webview| {
                let is_responsive = webview.is_web_process_responsive();
                app_state::update_page(&app, organization_id, |page| {
                    page.responsiveness_changed(is_responsive);
                });
            });
    })
}

/// WebKitGTK would show its own error, which nothing replaces when the server
/// works again.
fn watch_for_failed_load(webview: &Webview, organization_id: OrganizationId) -> tauri::Result<()> {
    let app = webview.app_handle().clone();
    webview.with_webview(move |webview| {
        webview
            .inner()
            .connect_load_failed(move |_, _, url, error| {
                // Another page loads instead, or the link was a download.
                if error.matches(NetworkError::Cancelled) || error.kind::<PolicyError>().is_some() {
                    return false;
                }
                log::warn!("The page of {organization_id} could not load: {error}");
                crashes::recover_load(&app, organization_id, Url::parse(url).ok().as_ref());
                true
            });
    })
}

/// Ends a page that doesn't respond. This also counts as a crash.
pub(super) fn stop(webview: &Webview) -> tauri::Result<()> {
    webview.with_webview(|webview| webview.inner().terminate_web_process())
}
