//! Printing the page of an organization.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

#[cfg(target_os = "linux")]
use tauri::Webview;
use tauri::{AppHandle, Manager};
#[cfg(target_os = "linux")]
use webkit2gtk::{PrintOperation, PrintOperationExt, PrintOperationResponse, WebViewExt};
use zulip_desktop_core::{OrganizationId, State};

use crate::{
    app_state::{AppState, lock},
    pages, shell,
};

/// How long a page has to wait before it can print again. This doubles each
/// time, up to the longest wait. Chromium has the same limits. It starts again
/// after the page has not printed for a while.
const SHORTEST_WAIT: Duration = Duration::from_secs(2);
const LONGEST_WAIT: Duration = Duration::from_secs(32);
const CALM_TIME: Duration = Duration::from_secs(64);

/// The print dialog covers every organization. Without a limit, a page could
/// open it again each time that the user closes it.
#[derive(Default)]
pub(crate) struct PrintLimit(Mutex<Option<LastPrint>>);

/// The page that printed last.
struct LastPrint {
    organization_id: OrganizationId,
    wait: Duration,
    /// When the wait began. That is when the user closed the dialog, or before
    /// that, when it opened.
    start: Instant,
    is_dialog_open: bool,
}

impl PrintLimit {
    fn is_next_allowed(&self, organization_id: OrganizationId, now: Instant) -> bool {
        let mut last = lock(&self.0);
        let wait = match &*last {
            Some(last) if last.organization_id == organization_id => {
                let passed = now.duration_since(last.start);
                if passed < last.wait {
                    return false;
                }
                if passed < CALM_TIME {
                    LONGEST_WAIT.min(last.wait * 2)
                } else {
                    SHORTEST_WAIT
                }
            }
            _ => SHORTEST_WAIT,
        };
        *last = Some(LastPrint {
            organization_id,
            wait,
            start: now,
            is_dialog_open: true,
        });
        true
    }

    /// The dialog gives the keyboard back when the user closes it.
    pub(crate) fn window_got_keyboard(&self, now: Instant) {
        if let Some(last) = &mut *lock(&self.0)
            && last.is_dialog_open
        {
            last.start = now;
            last.is_dialog_open = false;
        }
    }
}

/// Prints the page that the user sees.
pub(crate) fn print(app: &AppHandle) -> tauri::Result<()> {
    let active = app.state::<AppState>().read(State::active_organization_id);
    if let (Some(webview), Some(organization_id)) = (pages::active(app), active)
        && may_print(app, organization_id)
    {
        #[cfg(target_os = "linux")]
        open_dialog(&webview)?;
        #[cfg(not(target_os = "linux"))]
        webview.print()?;
    }
    Ok(())
}

/// Tells the page when the user cancels, because WebKitGTK only does so after it
/// printed. The web app adds what it prints to the page, and takes it away then.
/// Otherwise, the next print would have it twice.
#[cfg(target_os = "linux")]
fn open_dialog(webview: &Webview) -> tauri::Result<()> {
    let page = webview.clone();
    webview.with_webview(move |webview| {
        let response = PrintOperation::new(&webview.inner()).run_dialog(gtk::Window::NONE);
        if response == PrintOperationResponse::Cancel
            && let Err(error) = page.eval(r#"window.dispatchEvent(new Event("afterprint"));"#)
        {
            log::error!("Could not tell the page that it was not printed: {error}");
        }
    })
}

/// Whether the dialog for a page may open now. The limit counts this as an
/// opened dialog.
fn may_print(app: &AppHandle, organization_id: OrganizationId) -> bool {
    // The dialog takes the keyboard from the window. So a page can't cover one
    // with another.
    let has_keyboard = shell::has_focus(app);
    let active = app.state::<AppState>().read(State::active_organization_id);
    if !has_keyboard || active != Some(organization_id) {
        return false;
    }
    let is_allowed = app
        .state::<PrintLimit>()
        .is_next_allowed(organization_id, Instant::now());
    if !is_allowed {
        log::warn!("Organization {organization_id} prints too often");
    }
    is_allowed
}

/// Keeps a page from opening the dialog by itself when it may not.
///
/// The bridge replaces `window.print` only in the page itself, not in a frame.
/// On macOS, a web view ignores it there.
#[cfg(target_os = "linux")]
pub(crate) fn watch(webview: &Webview, organization_id: OrganizationId) -> tauri::Result<()> {
    let app = webview.app_handle().clone();
    webview.with_webview(move |webview| {
        // `true` stops WebKitGTK, which would open its dialog after this.
        webview
            .inner()
            .connect_print(move |_, _| !may_print(&app, organization_id));
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_has_to_wait_longer_each_time() {
        let limit = PrintLimit::default();
        let organization_id = OrganizationId::generate();
        let mut closed = Instant::now();

        assert!(limit.is_next_allowed(organization_id, closed));
        for seconds in [2, 4, 8, 16, 32, 32] {
            // The user reads the dialog for a while.
            closed += Duration::from_secs(60);
            limit.window_got_keyboard(closed);
            let end = closed + Duration::from_secs(seconds);
            let too_soon = closed + Duration::from_millis(seconds * 1000 - 1);

            assert!(!limit.is_next_allowed(organization_id, too_soon));
            assert!(limit.is_next_allowed(organization_id, end), "{seconds}");
            closed = end;
        }

        limit.window_got_keyboard(closed);
        let mut later = closed + CALM_TIME;
        assert!(limit.is_next_allowed(organization_id, later));
        // This one is not about the dialog.
        limit.window_got_keyboard(later);
        later += SHORTEST_WAIT;
        limit.window_got_keyboard(later);
        assert!(limit.is_next_allowed(organization_id, later));
    }

    #[test]
    fn a_page_does_not_keep_another_from_printing() {
        let limit = PrintLimit::default();
        let now = Instant::now();

        assert!(limit.is_next_allowed(OrganizationId::generate(), now));
        assert!(limit.is_next_allowed(OrganizationId::generate(), now));
    }
}
