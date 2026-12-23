//! What the page of an organization and the app can tell each other.
//!
//! The page is code from a server, so nothing from it is trusted. It can only
//! use the commands here, and only about its own organization.

#![expect(
    clippy::needless_pass_by_value,
    reason = "Tauri passes every argument by value"
)]

use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::json;
#[cfg(target_os = "linux")]
use tauri::ipc::Response;
use tauri::{
    AppHandle, Manager, Webview, async_runtime,
    ipc::{CapabilityBuilder, Channel},
};
use tokio::time;
use ts_rs::TS;
use zulip_desktop_core::{
    LoginKey, Organization, OrganizationId, OrganizationUpdate, PageReport, PageReports, PageState,
    ServerUrl, User,
};

use crate::{
    app_state::{self, AppState, lock},
    attention, idle, login, menu,
    notifications::{self, Notification, PageNotifications, PagePicture, PictureSource, Topic},
    pages, sounds,
};
#[cfg(target_os = "linux")]
use crate::{offered_files, pasted_picture};

/// Defines `electron_bridge` in the page. It is built from `bridge/`.
const SCRIPT: &str = include_str!("../../dist/bridge/bridge.js");

const PERMISSIONS: &[&str] = &[
    "allow-close-notification",
    "allow-connect-page",
    "allow-offer-pasted-files",
    "allow-read-pasted-picture",
    "allow-report-page-event",
    "allow-show-notification",
    "allow-wait-for-login-token",
];

/// Each report updates the whole app, and can write to the disk.
const TIME_BETWEEN_REPORTS: Duration = Duration::from_millis(100);

/// The name of a user can also change the title and the menus, and it hardly
/// ever does.
const TIME_BETWEEN_USERS: Duration = Duration::from_secs(3);

/// The user waits apart from the rest, so that the unread count stays fast.
#[derive(Default)]
pub(crate) struct WaitingReports {
    fast: Mutex<PageReports>,
    slow: Mutex<PageReports>,
}

#[derive(Clone, Copy)]
enum Pace {
    Fast,
    Slow,
}

impl Pace {
    const fn of(report: &PageReport) -> Self {
        if report.user.is_some() {
            Self::Slow
        } else {
            Self::Fast
        }
    }

    const fn pause(self) -> Duration {
        match self {
            Self::Fast => TIME_BETWEEN_REPORTS,
            Self::Slow => TIME_BETWEEN_USERS,
        }
    }
}

impl WaitingReports {
    fn at(&self, pace: Pace) -> MutexGuard<'_, PageReports> {
        lock(match pace {
            Pace::Fast => &self.fast,
            Pace::Slow => &self.slow,
        })
    }

    fn clear(&self, organization_id: OrganizationId) {
        for pace in [Pace::Fast, Pace::Slow] {
            self.at(pace).clear(organization_id);
        }
    }
}

/// A key that the user holds down comes about 30 times each second. Nobody
/// notices if the zoom follows only every second one.
const TIME_BETWEEN_SHORTCUTS: Duration = Duration::from_millis(50);

/// When the app last followed a shortcut from a page.
#[derive(Default)]
pub(crate) struct LastShortcut(Mutex<Option<Instant>>);

impl LastShortcut {
    /// Returns whether the app may follow another one. Each can reload the page
    /// or change the window, and a page may send them faster than any user.
    pub(crate) fn is_next_allowed(&self, now: Instant) -> bool {
        let mut last = lock(&self.0);
        let is_allowed = last.is_none_or(|last| now.duration_since(last) >= TIME_BETWEEN_SHORTCUTS);
        if is_allowed {
            *last = Some(now);
        }
        is_allowed
    }
}

/// What the app can ask the web app to do. These are the web app's own names.
#[derive(Clone, Copy, Debug, Serialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub(crate) enum WebAppEvent {
    Logout,
    ShowKeyboardShortcuts,
    ShowNotificationSettings,
}

/// What the user asked for with a key or the mouse in the page.
#[derive(Clone, Copy, Debug, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub(crate) enum PageShortcut {
    Back,
    FocusRail,
    Forward,
    Print,
    ReloadAll,
    ResetZoom,
    ShowMenuBar,
    ZoomIn,
    ZoomOut,
}

#[derive(Debug, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub(crate) enum PageEvent {
    UnreadCount {
        count: u32,
    },
    Name {
        name: String,
    },
    IconUrl {
        url: String,
    },
    /// Who is logged in. Before Zulip 7.0, `delivery_email` isn't always there.
    User {
        full_name: String,
        delivery_email: Option<String>,
        email: String,
    },
    History {
        can_go_back: bool,
    },
    /// Whether the page shows a video or another part in full screen.
    FullScreen {
        is_full_screen: bool,
    },
    Shortcut {
        shortcut: PageShortcut,
    },
}

#[derive(Clone, Debug, Serialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub(crate) enum PageMessage {
    Activity {
        is_idle: bool,
    },
    Event {
        name: WebAppEvent,
    },
    /// The user dropped files on the page. The place is a part of its width and
    /// height. Only on Linux.
    #[cfg_attr(not(target_os = "linux"), expect(dead_code, reason = "see drops.rs"))]
    FilesDropped {
        key: String,
        x: f64,
        y: f64,
    },
    /// The user pasted files that they had copied. Only on Linux.
    #[cfg_attr(
        not(target_os = "linux"),
        expect(dead_code, reason = "see pasted_picture.rs")
    )]
    FilesPasted {
        key: String,
    },
    NotificationClicked {
        number: u32,
    },
    NotificationClosed {
        number: u32,
    },
    Sounds {
        are_muted: bool,
    },
}

/// The pages that listen to the app.
#[derive(Default)]
pub(crate) struct PageConnections(Mutex<HashMap<OrganizationId, Channel<PageMessage>>>);

impl PageConnections {
    pub(crate) fn send(
        &self,
        app: &AppHandle,
        organization_id: OrganizationId,
        message: PageMessage,
    ) {
        // Another site can be in the web view by now, during a login.
        if !pages::is_at_home(app, organization_id) {
            return;
        }
        let channel = lock(&self.0).get(&organization_id).cloned();
        if let Some(Err(error)) = channel.map(|channel| channel.send(message)) {
            log::warn!("Could not send a message to a page: {error}");
        }
    }

    pub(crate) fn forget(&self, organization_id: OrganizationId) {
        lock(&self.0).remove(&organization_id);
    }

    pub(crate) fn send_to_all(&self, app: &AppHandle, message: PageMessage) {
        let organization_ids: Vec<OrganizationId> = lock(&self.0).keys().copied().collect();
        for organization_id in organization_ids {
            self.send(app, organization_id, message.clone());
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum BridgeError {
    NotAnOrganization,
    /// The page was left before the login was complete.
    PageClosed,
}

/// The script to run at the start of each page in an organization's web view.
pub(crate) fn script(organization: &Organization) -> String {
    let origin = json!(organization.url);
    format!("{{\nconst page_origin = {origin};\n{SCRIPT}\n}}")
}

/// Lets the page of an organization use the commands here.
///
/// The address is a part of the permission, so another site in the same web
/// view can't use them.
pub(crate) fn capability(webview_label: &str, organization: &Organization) -> CapabilityBuilder {
    PERMISSIONS.iter().fold(
        CapabilityBuilder::new(webview_label)
            .local(false)
            .webview(webview_label)
            .remote(address_pattern(&organization.url)),
        |capability, permission| capability.permission(*permission),
    )
}

/// Matches every page of an organization.
///
/// Tauri panics if this isn't a valid pattern. A colon has a meaning in the host
/// of a pattern, and an IPv6 address has some. `ServerUrl` has no other
/// characters like that.
fn address_pattern(url: &ServerUrl) -> String {
    let url = url.to_string();
    match url
        .split_once('[')
        .and_then(|(scheme, rest)| Some((scheme, rest.split_once(']')?)))
    {
        Some((scheme, (address, port))) => {
            format!("{scheme}[{}]{port}/*", address.replace(':', "\\:"))
        }
        None => format!("{url}/*"),
    }
}

/// Finds out which organization's page used a command.
///
/// Tauri has checked the address already. But WebKitGTK reports the address of
/// the page even if a frame in it used the command, so this makes sure that at
/// least the page is right.
fn calling_organization(webview: &Webview) -> Result<Organization, BridgeError> {
    pages::organization_id(webview.label())
        .filter(|organization_id| pages::is_at_home(webview.app_handle(), *organization_id))
        .and_then(|organization_id| {
            webview
                .state::<AppState>()
                .read(|state| state.organizations().get(organization_id).cloned())
        })
        .ok_or(BridgeError::NotAnOrganization)
}

/// Sends messages to the page from now on, until another one takes its place.
#[tauri::command]
pub(crate) fn connect_page(
    webview: Webview,
    channel: Channel<PageMessage>,
) -> Result<(), BridgeError> {
    let organization_id = calling_organization(&webview)?.organization_id;
    webview.state::<WaitingReports>().clear(organization_id);
    // The page has just loaded. Without a user, such as after logging out, it
    // never reports a count. A page can connect as often as it wants, so this
    // updates the app only if there is something to change.
    let has_count = webview
        .state::<AppState>()
        .read(|state| state.unread_counts().get(organization_id) != 0);
    if has_count {
        app_state::change(webview.app_handle(), |state| {
            state.set_unread_count(organization_id, 0);
        });
    }
    let connections = webview.state::<PageConnections>();
    lock(&connections.0).insert(organization_id, channel);
    let app = webview.app_handle();
    connections.send(app, organization_id, sounds::message(app));
    if let Some(is_idle) = idle::is_idle() {
        connections.send(app, organization_id, PageMessage::Activity { is_idle });
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn report_page_event(webview: Webview, event: PageEvent) -> Result<(), BridgeError> {
    let organization = calling_organization(&webview)?;
    let organization_id = organization.organization_id;
    let app = webview.app_handle();
    let mut report = PageReport::default();
    match event {
        PageEvent::UnreadCount { count } => report.unread_count = Some(count),
        PageEvent::Name { name } => report.name = Some(name),
        PageEvent::History { can_go_back } => report.can_go_back = Some(can_go_back),
        PageEvent::IconUrl { url } => report.icon_url = organization.url.icon_url(&url),
        PageEvent::User {
            full_name,
            delivery_email,
            email,
        } => report.user = User::new(&full_name, &[&delivery_email.unwrap_or_default(), &email]),
        PageEvent::FullScreen { is_full_screen } => {
            pages::set_full_screen(app, organization_id, is_full_screen);
            return Ok(());
        }
        PageEvent::Shortcut { shortcut } => {
            menu::follow_shortcut(app, organization_id, shortcut);
            return Ok(());
        }
    }
    let pace = Pace::of(&report);
    let ready = app
        .state::<WaitingReports>()
        .at(pace)
        .add(organization_id, report);
    if let Some(report) = ready {
        show_report(app, organization_id, report);
        let app = app.clone();
        async_runtime::spawn(async move { show_later_reports(&app, organization_id, pace).await });
    }
    Ok(())
}

async fn show_later_reports(app: &AppHandle, organization_id: OrganizationId, pace: Pace) {
    loop {
        time::sleep(pace.pause()).await;
        let next = app.state::<WaitingReports>().at(pace).next(organization_id);
        let Some(report) = next else { return };
        show_report(app, organization_id, report);
    }
}

fn show_report(app: &AppHandle, organization_id: OrganizationId, report: PageReport) {
    let mut has_new_messages = false;
    app_state::change(app, |state| {
        if let Some(count) = report.unread_count {
            state.set_unread_count(organization_id, count);
            has_new_messages = state
                .update_page(organization_id, |page| page.unread_count_reported(count))
                .unwrap_or_default();
        }
        if let Some(name) = report.name {
            state.update_organization(organization_id, OrganizationUpdate::Name(name));
        }
        if let Some(can_go_back) = report.can_go_back {
            state.update_page(organization_id, |page| {
                page.history_reported(can_go_back);
            });
        }
        if let Some(url) = report.icon_url {
            state.update_organization(organization_id, OrganizationUpdate::IconUrl(url));
        }
        if let Some(user) = report.user {
            state.update_organization(organization_id, OrganizationUpdate::User(user));
            state.update_page(organization_id, PageState::user_reported);
        }
    });
    if has_new_messages {
        attention::ask(app);
    }
}

/// Shows a notification. The page chooses the number, to recognize it later.
#[tauri::command]
pub(crate) fn show_notification(
    webview: Webview,
    number: u32,
    title: String,
    body: String,
    picture: Option<PagePicture>,
) -> Result<(), BridgeError> {
    let organization = calling_organization(&webview)?;
    let title = webview
        .state::<AppState>()
        .read(|state| state.notification_title(organization.organization_id, title));
    notifications::show_from_page(
        webview.app_handle(),
        organization.organization_id,
        number,
        Notification {
            title,
            body,
            topic: Topic::Message,
            picture: picture.and_then(|picture| PictureSource::from_page(picture, &organization)),
        },
    );
    Ok(())
}

#[tauri::command]
pub(crate) fn close_notification(webview: Webview, number: u32) -> Result<(), BridgeError> {
    let organization_id = calling_organization(&webview)?.organization_id;
    webview
        .state::<PageNotifications>()
        .close(organization_id, number);
    Ok(())
}

/// Returns the picture that the user just pasted into the page, as a PNG file. It
/// is empty if there is none.
#[cfg(target_os = "linux")]
#[tauri::command]
pub(crate) async fn read_pasted_picture(webview: Webview) -> Result<Response, BridgeError> {
    let organization_id = calling_organization(&webview)?.organization_id;
    let picture = pasted_picture::read(webview.app_handle(), organization_id).await;
    // The answer goes to the page that is there now.
    calling_organization(&webview)?;
    Ok(Response::new(picture.unwrap_or_default()))
}

/// Offers the files that the user just pasted to the page, if the user agrees.
/// Returns whether there are any.
#[cfg(target_os = "linux")]
#[tauri::command]
pub(crate) async fn offer_pasted_files(webview: Webview) -> Result<bool, BridgeError> {
    let organization_id = calling_organization(&webview)?.organization_id;
    let app = webview.app_handle();
    let files = pasted_picture::read_files(app, organization_id).await;
    if files.is_empty() {
        return Ok(false);
    }
    if pasted_picture::may_have_files(app, organization_id, &files).await {
        // Another page can be there by now.
        calling_organization(&webview)?;
        if let Some(key) = offered_files::offer(app, organization_id, files) {
            // A page may ask for files after a message, but not after an answer.
            webview.state::<PageConnections>().send(
                app,
                organization_id,
                PageMessage::FilesPasted { key },
            );
        }
    }
    Ok(true)
}

/// Returns the token of a login that the user completed in their browser. The
/// server encrypts it with the key, which the page chose.
#[tauri::command]
pub(crate) async fn wait_for_login_token(
    webview: Webview,
    key: LoginKey,
) -> Result<String, BridgeError> {
    let organization_id = calling_organization(&webview)?.organization_id;
    let token = login::wait_for_token(webview.app_handle(), organization_id, key)
        .await
        .ok_or(BridgeError::PageClosed)?;
    // The answer goes to the page that is there now.
    calling_organization(&webview)?;
    Ok(token)
}

#[cfg(test)]
mod tests {
    use tauri::ipc::{Origin, RuntimeAuthority};
    use zulip_desktop_core::{OrganizationList, ServerInfo};

    use super::*;

    const LABEL: &str = "organization-1";

    #[test]
    fn a_page_cannot_flood_the_app_with_shortcuts() {
        let last = LastShortcut::default();
        let start = Instant::now();
        let [soon, later] = [1, 50].map(|time| start + Duration::from_millis(time));

        assert!(last.is_next_allowed(start));
        assert!(!last.is_next_allowed(soon));
        assert!(last.is_next_allowed(later));
    }

    #[test]
    fn a_page_cannot_flood_the_app_with_names_of_its_user() {
        let user = |name: &str| PageReport {
            user: User::new(name, &["user@a.test"]),
            ..PageReport::default()
        };
        let count = PageReport {
            unread_count: Some(1),
            ..PageReport::default()
        };
        let waiting = WaitingReports::default();
        let organization_id = OrganizationId::generate();
        let add = |report: PageReport| {
            let pace = Pace::of(&report);
            waiting.at(pace).add(organization_id, report)
        };

        let shown: Vec<_> = (0..100)
            .filter_map(|number: u32| add(user(&number.to_string())))
            .collect();

        assert_eq!(shown, [user("0")]);
        assert_eq!(add(count.clone()), Some(count));
        let pace = Pace::of(&user("99"));
        assert_eq!(pace.pause(), Duration::from_secs(3));
        assert_eq!(waiting.at(pace).next(organization_id), Some(user("99")));
        assert_eq!(waiting.at(pace).next(organization_id), None);
    }

    /// The commands of the app's own page, from its capability.
    fn shell_commands() -> Vec<String> {
        let capability: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/shell.json")).unwrap();
        capability["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|permission| command(permission.as_str().unwrap()))
            .collect()
    }

    fn command(permission: &str) -> String {
        permission.strip_prefix("allow-").unwrap().replace('-', "_")
    }

    /// Calls `test` with the permissions of the app after the page of an
    /// organization has opened.
    fn with_page_of(url: &str, test: impl FnOnce(&RuntimeAuthority)) {
        let mut organizations = OrganizationList::default();
        let info = ServerInfo::not_yet_known(url.parse().unwrap());
        let organization_id = organizations.add(info);
        let organization = organizations.get(organization_id).unwrap();
        let mut context = crate::context();
        let authority = context.runtime_authority_mut();
        authority
            .add_capability(capability(LABEL, organization))
            .unwrap();
        test(authority);
    }

    fn is_allowed(authority: &RuntimeAuthority, command: &str, webview: &str, url: &str) -> bool {
        let origin = Origin::Remote {
            url: url.parse().unwrap(),
        };
        authority
            .resolve_access(command, "main", webview, &origin)
            .is_some()
    }

    #[test]
    fn a_page_can_only_use_the_bridge() {
        with_page_of("https://zulip.example.com", |authority| {
            let is_allowed = |command: &str| {
                is_allowed(
                    authority,
                    command,
                    LABEL,
                    "https://zulip.example.com/login/",
                )
            };

            for permission in PERMISSIONS {
                assert!(is_allowed(&command(permission)), "{permission}");
            }
            for command in shell_commands() {
                assert!(!is_allowed(&command), "{command}");
            }
            for command in [
                "a_command_without_a_permission",
                "plugin:dialog|message",
                "plugin:event|listen",
                "plugin:log|log",
                "plugin:opener|open_url",
                "plugin:webview|create_webview",
            ] {
                assert!(!is_allowed(command), "{command}");
            }
        });
    }

    #[test]
    fn only_the_page_of_the_organization_can_use_the_bridge() {
        with_page_of("https://zulip.example.com", |authority| {
            for (webview, url) in [
                (LABEL, "https://login.example.org/"),
                (LABEL, "http://zulip.example.com/"),
                (LABEL, "https://zulip.example.com:8443/"),
                (LABEL, "https://zulip.example.com.example.org/"),
                ("organization-2", "https://zulip.example.com/"),
            ] {
                for permission in PERMISSIONS {
                    let command = command(permission);
                    assert!(!is_allowed(authority, &command, webview, url), "{url}");
                }
            }
        });
    }

    #[test]
    fn every_kind_of_address_can_use_the_bridge() {
        for url in [
            "http://localhost:9991",
            "http://192.0.2.1",
            "http://[2001:db8::1]:9991",
            "https://zulip_1.example.com",
        ] {
            with_page_of(url, |authority| {
                assert!(
                    is_allowed(authority, "report_page_event", LABEL, url),
                    "{url}"
                );
            });
        }
    }
}
