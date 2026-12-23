//! Shows `alert` and `confirm` of a page on macOS, where a web view ignores them.
//!
//! A page waits for the answer, which no command can do. So `bridge/dialogs.ts`
//! asks with a request that blocks the page. Every site that an organization
//! logs in through can do the same, so nothing in the request is trusted.
//!
//! The right place for this is wry, which could show the dialogs of its
//! `WKUIDelegate`. Once it does, remove this and the scheme.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::Deserialize;
use tauri::{
    AppHandle, Manager, UriSchemeContext, UriSchemeResponder, Url, Wry,
    http::{
        Request, Response,
        header::{ACCESS_CONTROL_ALLOW_ORIGIN, ORIGIN},
    },
};
use tauri_plugin_dialog::MessageDialogButtons;
use zulip_desktop_core::{OrganizationId, isolate};

use crate::{
    app_state::{AppState, lock},
    dialogs,
    i18n::tr,
    pages, shell,
};

pub(crate) const SCHEME: &str = "zulip-dialog";

/// A dialog covers every organization. Nobody needs this many in this time, but
/// a page could open another one each time that the user closes it.
const MAXIMUM_DIALOGS: usize = 5;
const LIMIT_INTERVAL: Duration = Duration::from_secs(60);
/// With more, the buttons would not fit on a screen.
const LONGEST_TEXT: usize = 1000;
const MAXIMUM_LINES: usize = 20;

/// The dialogs that pages open.
#[derive(Default)]
pub(crate) struct PageDialogs(Mutex<DialogHistory>);

#[derive(Default)]
struct DialogHistory {
    is_open: bool,
    recent: Vec<(OrganizationId, Instant)>,
}

impl DialogHistory {
    /// Returns whether a page may open a dialog now. There is only one at a time,
    /// because a page doesn't have to wait for an answer before it asks again.
    fn open(&mut self, organization_id: OrganizationId, now: Instant) -> bool {
        self.recent
            .retain(|(_, time)| now.duration_since(*time) < LIMIT_INTERVAL);
        let count = self
            .recent
            .iter()
            .filter(|(id, _)| *id == organization_id)
            .count();
        if self.is_open || count >= MAXIMUM_DIALOGS {
            return false;
        }
        self.is_open = true;
        self.recent.push((organization_id, now));
        true
    }
}

/// Lets pages open another dialog when this is dropped, also if the dialog could
/// not open.
struct OpenDialog(AppHandle);

impl Drop for OpenDialog {
    fn drop(&mut self) {
        lock(&self.0.state::<PageDialogs>().0).is_open = false;
    }
}

#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(tag = "type", content = "text", rename_all = "snake_case")]
enum PageDialog {
    Alert(String),
    Confirm(String),
}

/// Answers the request of a page once the user has closed the dialog. If there
/// is none, that is a no.
pub(crate) fn handle(
    context: &UriSchemeContext<'_, Wry>,
    request: &Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = context.app_handle();
    let Some((site, dialog, open_dialog)) = accept(app, context.webview_label(), request) else {
        responder.respond(response(false));
        return;
    };
    let (text, buttons) = match dialog {
        PageDialog::Alert(text) => (text, MessageDialogButtons::Ok),
        PageDialog::Confirm(text) => (
            text,
            MessageDialogButtons::OkCancelCustom(tr("OK"), tr("Cancel")),
        ),
    };
    dialogs::message(app, isolate(&site), shorten(&text))
        .buttons(buttons)
        .show(move |is_agreed| {
            drop(open_dialog);
            responder.respond(response(is_agreed));
        });
}

/// Returns the site that asks, and what it asks.
fn accept(
    app: &AppHandle,
    webview_label: &str,
    request: &Request<Vec<u8>>,
) -> Option<(String, PageDialog, OpenDialog)> {
    let organization_id = pages::organization_id(webview_label)?;
    let url = app.get_webview(webview_label)?.url().ok()?;
    let origin = request.headers().get(ORIGIN)?.to_str().ok()?;
    let site = site(&url, origin)?;
    let dialog = serde_json::from_slice(request.body()).ok()?;
    if !is_visible(app, organization_id) {
        log::info!("Organization {organization_id} has a message, but isn't on the screen");
        return None;
    }
    if !lock(&app.state::<PageDialogs>().0).open(organization_id, Instant::now()) {
        log::warn!("Organization {organization_id} shows too many messages");
        return None;
    }
    Some((site, dialog, OpenDialog(app.clone())))
}

/// The address to show for a page, or `None` if a frame of another site asks. The
/// user would take that for a message of the page.
///
/// A domain with other letters stays in its encoded form, because it can look
/// like another one.
fn site(url: &Url, origin: &str) -> Option<String> {
    let own_origin = url.origin();
    let site = own_origin.ascii_serialization();
    (own_origin.is_tuple() && site == origin).then_some(site)
}

fn shorten(text: &str) -> String {
    let is_line_end = |character| {
        matches!(
            character,
            '\n' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
        )
    };
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .take(LONGEST_TEXT)
        .collect::<String>()
        .split(is_line_end)
        .take(MAXIMUM_LINES)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether the user sees this page. A dialog of another one would look like a
/// message of the page that they see.
fn is_visible(app: &AppHandle, organization_id: OrganizationId) -> bool {
    app.state::<AppState>()
        .read(|state| state.is_on_screen(organization_id))
        && shell::window(app).is_some_and(|window| {
            window.is_visible().unwrap_or_default() && !window.is_minimized().unwrap_or_default()
        })
}

fn response(is_agreed: bool) -> Response<Vec<u8>> {
    let mut response = Response::new(is_agreed.to_string().into_bytes());
    // `accept` has checked who asks.
    response.headers_mut().insert(
        ACCESS_CONTROL_ALLOW_ORIGIN,
        tauri::http::HeaderValue::from_static("*"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_can_not_open_dialogs_without_an_end() {
        let mut dialogs = DialogHistory::default();
        let [id, other_id] = [OrganizationId::generate(), OrganizationId::generate()];
        let start = Instant::now();

        for _ in 0..MAXIMUM_DIALOGS {
            assert!(dialogs.open(id, start));
            dialogs.is_open = false;
        }
        assert!(!dialogs.open(id, start));
        assert!(dialogs.open(other_id, start));
        dialogs.is_open = false;
        assert!(dialogs.open(id, start + LIMIT_INTERVAL));
    }

    #[test]
    fn only_one_dialog_is_open_at_a_time() {
        let mut dialogs = DialogHistory::default();
        let [id, other_id] = [OrganizationId::generate(), OrganizationId::generate()];
        let now = Instant::now();

        assert!(dialogs.open(id, now));
        assert!(!dialogs.open(id, now));
        assert!(!dialogs.open(other_id, now));
        dialogs.is_open = false;
        assert!(dialogs.open(other_id, now));
    }

    #[test]
    fn a_long_text_leaves_room_for_the_buttons() {
        assert_eq!(shorten("Leave?\r\nReally?"), "Leave?\nReally?");
        assert_eq!(shorten(&"a".repeat(2000)).len(), LONGEST_TEXT);
        for line_end in ["\n", "\r", "\r\n", "\u{2028}"] {
            let text = shorten(&line_end.repeat(1000));
            assert_eq!(text, "\n".repeat(MAXIMUM_LINES - 1), "{line_end:?}");
        }
    }

    #[test]
    fn only_the_page_itself_can_ask() {
        let url = "https://zulip.test/#narrow".parse().unwrap();

        assert_eq!(
            site(&url, "https://zulip.test").as_deref(),
            Some("https://zulip.test")
        );
        assert_eq!(site(&url, "https://other.test"), None);
        // The first letter is Cyrillic.
        assert_eq!(
            site(
                &"https://аpple.test/".parse().unwrap(),
                "https://xn--pple-43d.test"
            )
            .as_deref(),
            Some("https://xn--pple-43d.test")
        );
        assert_eq!(site(&url, "null"), None);
        assert_eq!(site(&"data:text/html,".parse().unwrap(), "null"), None);
    }

    #[test]
    fn a_request_is_one_of_two_dialogs() {
        let read = |json: &str| serde_json::from_str::<PageDialog>(json).ok();

        assert_eq!(
            read(r#"{"type": "confirm", "text": "Sure?"}"#),
            Some(PageDialog::Confirm("Sure?".to_owned()))
        );
        assert_eq!(read(r#"{"type": "prompt", "text": "Password?"}"#), None);
        assert_eq!(read("Sure?"), None);
    }
}
