//! The web app of each organization, in a web view of its own.
//!
//! All of them stay loaded, so that each can notify the user. Only the active
//! one is visible.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
pub(crate) mod macos;

use std::{
    collections::HashMap,
    mem,
    sync::{
        Arc, Mutex, Once,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
#[cfg(target_os = "linux")]
use std::{io::ErrorKind, path::PathBuf};

use serde::Deserialize;
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, Rect, Url, Webview, Window, Wry,
    async_runtime,
    utils::config::BackgroundThrottlingPolicy,
    webview::{
        NewWindowResponse, PageLoadEvent, PageLoadPayload, PermissionKind, PermissionResponse,
        WebviewBuilder,
    },
};
#[cfg(target_os = "macos")]
use tokio::sync::mpsc;
use tokio::time;
use ts_rs::TS;
use zulip_desktop_core::{
    Connection, ConnectionProblem, Organization, OrganizationId, PageContent, PageState,
    ServerInfo, ServerUrl, State, StateError,
};

#[cfg(windows)]
use crate::crashes;
use crate::{
    app_state::{self, AppState, StateChanged, lock},
    bridge::{self, PageConnections},
    connections::{self, Connections},
    crashes::Crashes,
    custom_css, dialogs, downloads,
    i18n::tr,
    links,
    login::Logins,
    menu,
    notifications::PageNotifications,
    platform, proxy, shell, spelling,
    zoom::{self, ZoomLevels},
};
#[cfg(target_os = "linux")]
use crate::{memory, organization_menu::KeyMenu};

/// How long to wait before the app tries again to open a page.
const OPENING_INTERVAL: Duration = Duration::from_mins(1);

const EXIT_FULL_SCREEN: &str =
    "if (document.fullscreenElement !== null) void document.exitFullscreen();";

/// The space that the shell needs on each side of the page. The shell gives it
/// in CSS pixels, which are larger than logical ones if the text is.
///
/// With this, a page can follow the size of the window without waiting for the
/// shell.
#[derive(Clone, Copy, Debug, Deserialize, TS)]
#[ts(export)]
pub(crate) struct PageInsets {
    top: f64,
    right: f64,
    bottom: f64,
    left: f64,
}

impl PageInsets {
    const NONE: Self = Self {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    };

    pub(crate) fn scaled(self, scale: f64) -> Self {
        Self {
            top: self.top * scale,
            right: self.right * scale,
            bottom: self.bottom * scale,
            left: self.left * scale,
        }
    }

    fn bounds(self, window: LogicalSize<f64>) -> Rect {
        let width = (window.width - self.left - self.right).max(0.0);
        let height = (window.height - self.top - self.bottom).max(0.0);
        Rect {
            position: LogicalPosition::new(self.left, self.top).into(),
            size: LogicalSize::new(width, height).into(),
        }
    }
}

/// Where the page goes, or `None` while the shell covers the whole window.
#[derive(Default)]
pub(crate) struct PageLayout {
    insets: Mutex<Option<PageInsets>>,
    /// The page that shows a video in full screen.
    full_screen: Mutex<Option<OrganizationId>>,
    was_window_full_screen: AtomicBool,
    /// The page that macOS moved into a window of its own, for a video.
    #[cfg(any(target_os = "macos", test))]
    in_video_window: Mutex<Option<OrganizationId>>,
    /// Since when that page has to end its video, because the user left it.
    #[cfg(any(target_os = "macos", test))]
    ending_video: Mutex<Option<Instant>>,
    /// The page that the user sees.
    shown: Mutex<Option<OrganizationId>>,
    /// When the user last left each page.
    left_at: Mutex<HashMap<OrganizationId, Instant>>,
}

/// How long a server may take to answer a click, after which the user can have
/// gone to another page.
const LONGEST_ANSWER: Duration = Duration::from_secs(10);

/// How long a page may take to end a video in full screen. After that, it can
/// only be hidden.
#[cfg(any(target_os = "macos", test))]
const LONGEST_VIDEO_END: Duration = Duration::from_secs(3);

#[cfg(target_os = "macos")]
const VIDEO_END_INTERVAL: Duration = Duration::from_millis(100);

/// What to do with a page that shows a video in full screen when the user goes
/// to another one.
#[cfg(any(target_os = "macos", test))]
#[derive(Debug, PartialEq, Eq)]
enum VideoEnd {
    Start,
    Wait,
    GiveUp,
}

impl PageLayout {
    pub(crate) fn set(&self, insets: Option<PageInsets>) {
        *lock(&self.insets) = insets;
    }

    fn set_full_screen(&self, organization_id: OrganizationId, is_full_screen: bool) {
        let mut full_screen = lock(&self.full_screen);
        if is_full_screen {
            *full_screen = Some(organization_id);
        } else if *full_screen == Some(organization_id) {
            *full_screen = None;
        }
    }

    /// Whether the active page shows a video in full screen. A page can say so
    /// at any time, so this only counts while the window covers the screen, and
    /// while the shell has a place for the page.
    fn has_video(&self, active: Option<OrganizationId>, is_window_full_screen: bool) -> bool {
        is_window_full_screen
            && lock(&self.insets).is_some()
            && active.is_some()
            && *lock(&self.full_screen) == active
    }

    /// Returns the page that still shows a video in full screen after the window
    /// has left it. A page can also say so before the window gets there.
    fn follow_window(&self, is_window_full_screen: bool) -> Option<OrganizationId> {
        let was_window_full_screen = self
            .was_window_full_screen
            .swap(is_window_full_screen, Ordering::Relaxed);
        if was_window_full_screen && !is_window_full_screen {
            lock(&self.full_screen).take()
        } else {
            None
        }
    }

    /// Returns the page in the window of a video. Only the page that the user sees
    /// can open one. This doesn't rely on what the page says, which comes later.
    #[cfg(any(target_os = "macos", test))]
    fn follow_video_window(&self, has_window: bool) -> Option<OrganizationId> {
        let mut page = lock(&self.in_video_window);
        if !has_window {
            *page = None;
            *lock(&self.ending_video) = None;
        } else if page.is_none() {
            *page = *lock(&self.shown);
        }
        *page
    }

    #[cfg(any(target_os = "macos", test))]
    fn end_video(&self, now: Instant) -> VideoEnd {
        let mut ending = lock(&self.ending_video);
        match *ending {
            None => {
                *ending = Some(now);
                VideoEnd::Start
            }
            Some(since) if now.duration_since(since) < LONGEST_VIDEO_END => VideoEnd::Wait,
            Some(_) => VideoEnd::GiveUp,
        }
    }

    /// Returns whether another page than before is shown.
    fn show(&self, organization_id: Option<OrganizationId>, now: Instant) -> bool {
        let previous = mem::replace(&mut *lock(&self.shown), organization_id);
        if let Some(previous) = previous.filter(|_| previous != organization_id) {
            lock(&self.left_at).insert(previous, now);
        }
        previous != organization_id
    }

    fn forget(&self, organization_id: OrganizationId) {
        lock(&self.left_at).remove(&organization_id);
    }

    /// Whether the user can have clicked something in this page a moment ago.
    pub(crate) fn is_or_was_just_shown(
        &self,
        organization_id: OrganizationId,
        now: Instant,
    ) -> bool {
        *lock(&self.shown) == Some(organization_id)
            || lock(&self.left_at)
                .get(&organization_id)
                .is_some_and(|left_at| now.duration_since(*left_at) < LONGEST_ANSWER)
    }
}

/// The address of the page that each web view of an organization has now. When the
/// app opens another one, WebKitGTK says at once that the web view is there,
/// although the old page stays until the server answers.
#[derive(Default)]
pub(crate) struct ArrivedPages(Mutex<HashMap<OrganizationId, Url>>);

impl ArrivedPages {
    #[cfg(any(target_os = "linux", test))]
    fn arrived(&self, organization_id: OrganizationId, url: Url) {
        lock(&self.0).insert(organization_id, url);
    }

    /// Whether the page belongs to a server. The other systems don't need this,
    /// so there is no address there.
    fn is_from(&self, organization_id: OrganizationId, server: &ServerUrl) -> bool {
        lock(&self.0)
            .get(&organization_id)
            .is_none_or(|url| server.contains(url))
    }
}

/// The new addresses of the organizations that move when their page loads again.
#[derive(Default)]
pub(crate) struct WaitingMoves(Mutex<HashMap<OrganizationId, ServerInfo>>);

/// Held while a page opens. A second one with the same label would fail, and
/// close the first one.
///
/// The main thread must never wait for this. Whoever holds it can wait for the
/// main thread, which makes the web views.
#[derive(Default)]
pub(crate) struct Opening(Mutex<()>);

/// How long the other pages wait for the first one, if it doesn't load.
const LONGEST_HEAD_START: Duration = Duration::from_secs(3);

/// Loads the page of every organization. This doesn't wait for them.
///
/// The page that the user waits for loads first, without the others, which
/// would take the processor and the network from it.
pub(crate) fn open_all(app: &AppHandle) {
    let first = app
        .state::<AppState>()
        .read(|state| state.opening_order().first().copied());
    let Some(first) = first else { return };
    let app = app.clone();
    async_runtime::spawn(async move {
        open_in_turn(&app, vec![first]).await;
        // It doesn't matter why this ends.
        let _ = time::timeout(LONGEST_HEAD_START, wait_with_user(&app, first)).await;
        // The user can have gone to another organization.
        let organization_ids = app.state::<AppState>().read(State::opening_order);
        open_in_turn(&app, organization_ids).await;
    });
}

/// Waits while the user waits for the page of this organization.
async fn wait_with_user(app: &AppHandle, organization_id: OrganizationId) {
    while app
        .state::<AppState>()
        .read(|state| state.is_user_waiting_for(organization_id))
    {
        app.state::<StateChanged>().0.notified().await;
    }
}

/// Opens those that are not open yet.
async fn open_in_turn(app: &AppHandle, organization_ids: Vec<OrganizationId>) {
    let app = app.clone();
    let opening = async_runtime::spawn_blocking(move || {
        for organization_id in organization_ids {
            open(&app, organization_id);
        }
    });
    if let Err(error) = opening.await {
        log::error!("Could not open the pages: {error}");
    }
}

/// Loads the page of an organization. It is shown when it is ready.
///
/// Don't call this on the main thread, see `Opening`.
pub(crate) fn open(app: &AppHandle, organization_id: OrganizationId) {
    let opening = app.state::<Opening>();
    let _guard = lock(&opening.0);
    open_next(app, organization_id);
}

/// Loads a page while the caller holds `Opening`.
fn open_next(app: &AppHandle, organization_id: OrganizationId) {
    if app.get_webview(&label(organization_id)).is_some() {
        return;
    }
    // While this waited, the organization could have moved.
    let organization = app
        .state::<AppState>()
        .read(|state| state.organizations().get(organization_id).cloned());
    let Some(organization) = organization else {
        return;
    };
    // This comes first, because `opening_failed` replaces it.
    connections::check(app, organization_id);
    if let Err(error) = add_webview(app, &organization) {
        log::error!("Could not open the page of organization {organization_id}: {error}");
        opening_failed(app, organization_id, ConnectionProblem::Crashed);
    }
    // The user can remove an organization while its page opens.
    let is_removed = app
        .state::<AppState>()
        .read(|state| state.organizations().get(organization_id).is_none());
    if is_removed {
        close(app, organization_id);
    }
    // The page can be ready before `add_webview` hides it.
    lay_out(app);
}

/// Shows why an organization has no page, and tries to open it again later.
pub(crate) fn opening_failed(
    app: &AppHandle,
    organization_id: OrganizationId,
    problem: ConnectionProblem,
) {
    // A web view that isn't ready could go around the user's proxy.
    if let Some(webview) = app.get_webview(&label(organization_id))
        && let Err(error) = webview.close()
    {
        log::error!("Could not close a page that isn't ready: {error}");
    }
    connections::check_later(app, organization_id, problem, OPENING_INTERVAL);
}

/// What the page of an organization shows. A page that still loads can already
/// do something, before `PageState` knows this.
pub(crate) fn content(app: &AppHandle, organization_id: OrganizationId) -> Option<PageContent> {
    let url = app.get_webview(&label(organization_id))?.url().ok()?;
    content_at(app, organization_id, &url)
}

pub(crate) fn content_at(
    app: &AppHandle,
    organization_id: OrganizationId,
    url: &Url,
) -> Option<PageContent> {
    app.state::<AppState>().read(|state| {
        let organization = state.organizations().get(organization_id)?;
        Some(PageContent::at(&organization.url, url))
    })
}

/// Reloads the page of an organization. The user sees the old one until then.
pub(crate) fn reload(app: &AppHandle, organization_id: OrganizationId) {
    if finish_move(app, organization_id) {
        return;
    }
    let connection = app
        .state::<AppState>()
        .read(|state| state.page(organization_id).connection());
    match connection {
        Connection::Connected | Connection::LoggedOut => {
            // The other systems do this by themselves.
            #[cfg(target_os = "macos")]
            save_draft(app, organization_id);
            if !leave_page(app, organization_id) {
                load_again(app, organization_id);
            }
        }
        // There may be nothing to reload yet.
        Connection::Loading => load(app, organization_id),
        Connection::Failed {
            problem: ConnectionProblem::Unresponsive,
            ..
        } => {
            stop(app, organization_id);
            return;
        }
        // The page loads when the server answers.
        Connection::Failed { .. } => {}
    }
    // A page also asks for this when it starts. But macOS only says that it does
    // once the server has answered.
    connections::check(app, organization_id);
}

/// Opens the page that `ServerUrl::reload_target` has for the one that an
/// organization shows. Returns whether there is one.
fn leave_page(app: &AppHandle, organization_id: OrganizationId) -> bool {
    let Some((webview, target)) = find_for_page(app, organization_id, ServerUrl::reload_target)
    else {
        return false;
    };
    if let Err(error) = webview.navigate(target) {
        log::error!("Could not leave the page of an organization: {error}");
    }
    true
}

/// Returns the web view of an organization, with what `find` has for the address
/// of its page.
fn find_for_page<T>(
    app: &AppHandle,
    organization_id: OrganizationId,
    find: impl FnOnce(&ServerUrl, &Url) -> Option<T>,
) -> Option<(Webview, T)> {
    let webview = app.get_webview(&label(organization_id))?;
    // The main thread answers this, and it can be waiting for the state.
    let page_url = webview.url().ok()?;
    let found = app.state::<AppState>().read(|state| {
        let organization = state.organizations().get(organization_id)?;
        find(&organization.url, &page_url)
    })?;
    Some((webview, found))
}

/// Ends a page that doesn't respond, because nothing else can stop it. It loads
/// again after that, as after a crash.
fn stop(app: &AppHandle, organization_id: OrganizationId) {
    #[cfg(target_os = "linux")]
    if let Some(webview) = app.get_webview(&label(organization_id))
        && let Err(error) = linux::stop(&webview)
    {
        log::error!("Could not stop the page of an organization: {error}");
    }
    // The other systems don't tell the app about such a page.
    #[cfg(not(target_os = "linux"))]
    let _ = (app, organization_id);
}

/// Loads the address again that the page is at.
pub(crate) fn load_again(app: &AppHandle, organization_id: OrganizationId) {
    if let Some(webview) = app.get_webview(&label(organization_id))
        && let Err(error) = webview.reload()
    {
        log::error!("Could not reload the page of an organization: {error}");
    }
}

pub(crate) fn reload_active(app: &AppHandle) {
    let organization_id = app.state::<AppState>().read(State::active_organization_id);
    if let Some(organization_id) = organization_id {
        reload(app, organization_id);
    }
}

pub(crate) fn reload_all(app: &AppHandle) {
    let organization_ids = app
        .state::<AppState>()
        .read(|state| state.organizations().ids());
    for organization_id in organization_ids {
        reload(app, organization_id);
    }
}

pub(crate) fn go_back(app: &AppHandle, organization_id: OrganizationId) {
    let script = find_for_page(app, organization_id, |url, page_url| {
        Some(url.back_script(page_url))
    });
    if let Some((webview, script)) = script
        && let Err(error) = webview.eval(script)
    {
        log::error!("Could not go back: {error}");
    }
}

pub(crate) fn go_back_in_active(app: &AppHandle) {
    let organization_id = app.state::<AppState>().read(State::active_organization_id);
    if let Some(organization_id) = organization_id {
        go_back(app, organization_id);
    }
}

/// Tells every page that the app ends.
pub(crate) fn save_drafts(app: &AppHandle) {
    let organization_ids = app
        .state::<AppState>()
        .read(|state| state.organizations().ids());
    for organization_id in organization_ids {
        save_draft(app, organization_id);
    }
}

/// Tells a page that the user leaves it. The web app saves a draft only once in
/// a while, but also at this event.
///
/// macOS doesn't send it by itself, not even if the page loads again, because
/// the app has no dialog that asks whether to leave.
fn save_draft(app: &AppHandle, organization_id: OrganizationId) {
    const SCRIPT: &str = "window.dispatchEvent(new Event(\"beforeunload\"))";
    if let Some(webview) = app.get_webview(&label(organization_id))
        && let Err(error) = webview.eval(SCRIPT)
    {
        log::error!("Could not save the draft of an organization: {error}");
    }
}

/// Loads the web app once its server works. There is no web view yet if the
/// problem was that it didn't open.
pub(crate) fn load_after_problem(app: &AppHandle, organization_id: OrganizationId) {
    if app.get_webview(&label(organization_id)).is_some() {
        load(app, organization_id);
    } else {
        open(app, organization_id);
    }
}

/// Where a page starts, which is the web app or an invitation to it.
fn start_url(app: &AppHandle, organization: &Organization) -> Url {
    app.state::<AppState>().read(|state| {
        let page = state.page(organization.organization_id);
        page.invitation()
            .unwrap_or_else(|| organization.url.as_url())
            .clone()
    })
}

/// Opens the invitation at an address in the page of an organization that is
/// already there. Returns whether it did.
pub(crate) fn open_invitation(app: &AppHandle, address: &str) -> Result<bool, StateError> {
    let organization_ids = app
        .state::<AppState>()
        .read(|state| state.organizations().ids());
    // The main thread answers this, and it can be waiting for the state.
    let page_urls: HashMap<OrganizationId, Url> = organization_ids
        .into_iter()
        .filter_map(|organization_id| {
            let url = app.get_webview(&label(organization_id))?.url().ok()?;
            Some((organization_id, url))
        })
        .collect();
    let invited_id = app_state::change(app, |state| {
        let invited = state.invited_organization(address, |organization_id| {
            page_urls.get(&organization_id).cloned()
        });
        let Some((organization_id, invitation)) = invited else {
            return Ok(None);
        };
        state.activate_organization(organization_id)?;
        state.update_page(organization_id, |page| page.invite(invitation));
        Ok::<_, StateError>(Some(organization_id))
    })?;
    if let Some(organization_id) = invited_id {
        load(app, organization_id);
        // The page counts as not loaded, so its start doesn't ask for this.
        connections::check(app, organization_id);
    }
    Ok(invited_id.is_some())
}

/// Loads the web app again.
fn load(app: &AppHandle, organization_id: OrganizationId) {
    let organization = app
        .state::<AppState>()
        .read(|state| state.organizations().get(organization_id).cloned());
    let url = organization.map(|organization| start_url(app, &organization));
    // The other systems do this by themselves.
    #[cfg(target_os = "macos")]
    save_draft(app, organization_id);
    if let Some(url) = url {
        load_url(app, organization_id, url);
    }
}

pub(crate) fn load_url(app: &AppHandle, organization_id: OrganizationId, url: Url) {
    if let Some(webview) = app.get_webview(&label(organization_id))
        && let Err(error) = webview.navigate(url)
    {
        log::error!("Could not load the page of an organization: {error}");
    }
}

/// Removes an organization, and logs the user out of it on this computer.
pub(crate) fn remove(app: &AppHandle, organization_id: OrganizationId) -> Result<(), StateError> {
    app_state::change(app, |state| state.remove_organization(organization_id))?;
    close(app, organization_id);
    Ok(())
}

/// Removes an organization that is in the list a second time.
pub(crate) fn remove_repeated_preset(
    app: &AppHandle,
    organization_id: OrganizationId,
    url: &ServerUrl,
) {
    if app_state::change(app, |state| {
        state.remove_repeated_preset(organization_id, url)
    }) {
        log::info!("Organization {organization_id} was in the list already");
        close(app, organization_id);
    }
}

/// Opens an organization at the new address of its server. The user has to log
/// in again there, because a login belongs to one address. So do saved drafts.
///
/// If the user could be writing in the page, this waits until the page loads
/// again. But if the old address has led the page to the new one, the page
/// doesn't work as a part of the app, so it can't stay.
pub(crate) fn relocate(app: &AppHandle, organization_id: OrganizationId, info: ServerInfo) {
    let is_in_use = app
        .state::<AppState>()
        .read(|state| state.page(organization_id).is_in_use());
    if is_in_use && !is_at(app, organization_id, &info.url) {
        log::info!("Organization {organization_id} moves when its page loads again");
        lock(&app.state::<WaitingMoves>().0).insert(organization_id, info);
    } else {
        move_to(app, organization_id, info);
    }
}

/// Opens an organization at its new address if that had to wait. Returns whether
/// it did.
pub(crate) fn finish_move(app: &AppHandle, organization_id: OrganizationId) -> bool {
    let info = lock(&app.state::<WaitingMoves>().0).remove(&organization_id);
    info.is_some_and(|info| move_to(app, organization_id, info))
}

/// This needs another web view, because the script that runs in one belongs to
/// one address. The permission for the old address stays, since Tauri can't take
/// it back. But the commands also check the address of the page.
fn move_to(app: &AppHandle, organization_id: OrganizationId, info: ServerInfo) -> bool {
    let has_moved = app_state::change(app, |state| {
        state.relocate_organization(organization_id, info)
    });
    if has_moved {
        log::info!("Organization {organization_id} follows its server to a new address");
        // The main thread can be here, see `Opening`.
        let app = app.clone();
        async_runtime::spawn_blocking(move || {
            let opening = app.state::<Opening>();
            let _guard = lock(&opening.0);
            close_webview(&app, organization_id);
            open_next(&app, organization_id);
        });
    }
    has_moved
}

/// Closes the page of an organization, and deletes everything that it saved.
fn close(app: &AppHandle, organization_id: OrganizationId) {
    if let Some(webview) = app.get_webview(&label(organization_id)) {
        // This logs the user out even if the profile can't be deleted below.
        if let Err(error) = webview.clear_all_browsing_data() {
            log::error!("Could not delete the data of an organization: {error}");
        }
    }
    close_webview(app, organization_id);
    app.state::<Connections>().forget(organization_id);
    lock(&app.state::<WaitingMoves>().0).remove(&organization_id);
    lock(&app.state::<ArrivedPages>().0).remove(&organization_id);
    app.state::<PageLayout>().forget(organization_id);
    app.state::<ZoomLevels>().forget(organization_id);
    delete_profile(app, organization_id, Arc::default());
}

/// Closes the page of an organization, and forgets what belongs to that page.
fn close_webview(app: &AppHandle, organization_id: OrganizationId) {
    if let Some(webview) = app.get_webview(&label(organization_id))
        && let Err(error) = webview.close()
    {
        log::error!("Could not close the page of an organization: {error}");
    }
    app.state::<Crashes>().forget(organization_id);
    downloads::cancel(app, organization_id);
    app.state::<Logins>().stop(organization_id);
    app.state::<PageConnections>().forget(organization_id);
    app.state::<PageNotifications>().close_all(organization_id);
}

/// Deletes what is left of organizations if the app stopped too early.
pub(crate) fn delete_removed_profiles(app: &AppHandle) {
    let organization_ids = app
        .state::<AppState>()
        .read(|state| state.removed_organization_ids().to_vec());
    let explanation = Arc::default();
    for organization_id in organization_ids {
        delete_profile(app, organization_id, Arc::clone(&explanation));
    }
}

/// Whether the user knows that something is left.
struct Explanation(Once);

impl Default for Explanation {
    fn default() -> Self {
        Self(Once::new())
    }
}

/// One dialog is enough for all that have the same `explanation`.
fn delete_profile(app: &AppHandle, organization_id: OrganizationId, explanation: Arc<Explanation>) {
    let app = app.clone();
    async_runtime::spawn(async move {
        // The system still uses the profile for a moment after the page closes.
        let mut result = Ok(());
        for _ in 0..10 {
            time::sleep(Duration::from_secs(1)).await;
            result = remove_profile(&app, organization_id).await;
            if result.is_ok() {
                app_state::change(&app, |state| state.browsing_data_deleted(organization_id));
                return;
            }
        }
        if let Err(error) = result {
            log::error!("Could not delete the profile of an organization: {error}");
            explanation.0.call_once(|| explain_undeleted_login(&app));
        }
    });
}

/// Without this, the user would believe that they are logged out. Someone else
/// can use the computer after them.
fn explain_undeleted_login(app: &AppHandle) {
    let title = tr("Zulip couldn't delete everything");
    let text = tr(
        "Some logins may still be on this computer. Zulip will try again the next time it starts.",
    );
    dialogs::report(app, title, text);
}

#[cfg(not(target_os = "linux"))]
async fn remove_profile(app: &AppHandle, organization_id: OrganizationId) -> tauri::Result<()> {
    app.remove_profile(*organization_id.as_bytes()).await
}

#[cfg(target_os = "linux")]
async fn remove_profile(app: &AppHandle, organization_id: OrganizationId) -> tauri::Result<()> {
    match tokio::fs::remove_dir_all(data_folder(app, organization_id)?).await {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

/// WebKitGTK has no profiles, only folders.
#[cfg(target_os = "linux")]
fn data_folder(app: &AppHandle, organization_id: OrganizationId) -> tauri::Result<PathBuf> {
    Ok(app
        .path()
        .app_local_data_dir()?
        .join("organizations")
        .join(organization_id.to_string()))
}

fn add_webview(app: &AppHandle, organization: &Organization) -> tauri::Result<()> {
    if app.state::<AppState>().read(|state| state.proxy().is_err()) {
        return Ok(());
    }
    let Some(window) = shell::window(app) else {
        return Ok(());
    };
    let organization_id = organization.organization_id;
    let organization_url = organization.url.clone();
    let app_for_links = app.clone();
    let label = label(organization_id);
    app.add_capability(bridge::capability(&label, organization))?;
    let url = start_url(app, organization);
    let builder = WebviewBuilder::<Wry>::new(label, proxy::first_url(&url))
        .user_agent(&platform::user_agent())
        // Its own cookies and storage, which no other organization can read.
        .profile_identifier(*organization_id.as_bytes())
        // A page that is throttled would show notifications late.
        .background_throttling(BackgroundThrottlingPolicy::Disabled)
        // It would take the keyboard from the page that the user sees.
        .focused(false)
        // This handler would keep files from reaching the page's own upload box.
        .disable_drag_drop_handler()
        .background_color(shell::page_background(app, &window))
        .initialization_script(bridge::script(organization))
        .on_navigation(move |url| links::may_navigate(&app_for_links, organization_id, url))
        .on_page_load(move |webview, payload| {
            follow_load(&webview, organization_id, &organization_url, &payload);
        })
        .on_new_window({
            let app = app.clone();
            move |url, _| {
                links::follow(&app, organization_id, url);
                NewWindowResponse::Deny
            }
        })
        .on_download({
            let app = app.clone();
            move |_, event| downloads::handle(&app, organization_id, event)
        })
        .on_permission_request(move |webview, permission| {
            let is_at_home = is_at_home(webview.app_handle(), organization_id);
            answer_permission_request(is_at_home, permission)
        });
    #[cfg(target_os = "linux")]
    let builder = builder.data_directory(data_folder(app, organization_id)?);

    let webview = proxy::open_webview(
        &window,
        Some(&url),
        builder,
        LogicalPosition::new(0.0, 0.0),
        LogicalSize::new(0, 0),
    )?;
    #[cfg(target_os = "linux")]
    linux::prepare(&webview, organization_id)?;
    zoom::apply(&webview, organization_id)?;
    webview.hide()
}

fn follow_load(
    webview: &Webview,
    organization_id: OrganizationId,
    organization_url: &ServerUrl,
    payload: &PageLoadPayload<'_>,
) {
    // This only comes before the page. See `proxy::first_url`.
    if payload.url().scheme() == "about" {
        return;
    }
    let app = webview.app_handle();
    match payload.event() {
        PageLoadEvent::Started => {
            app.state::<Logins>().stop(organization_id);
            app.state::<PageLayout>()
                .set_full_screen(organization_id, false);
            #[cfg(target_os = "linux")]
            async_runtime::spawn_blocking(memory::end_pages_first);
            let has_to_check =
                app_state::update_page(app, organization_id, PageState::loading_started);
            // A login on another site doesn't need the server yet.
            if has_to_check == Some(true) && organization_url.contains(payload.url()) {
                connections::check(app, organization_id);
            }
        }
        PageLoadEvent::Finished => {
            let content = PageContent::at(organization_url, payload.url());
            #[cfg(windows)]
            find_failed_load(webview, organization_id, payload.url(), content);
            // The page for an error would look as if another site had answered.
            if cfg!(not(windows)) || content != PageContent::LoginElsewhere {
                app_state::update_page(app, organization_id, |page| page.page_loaded(content));
            }
            show_background(webview, organization_id);
            custom_css::apply(webview);
            if let Err(error) = spelling::apply(webview) {
                log::error!("Could not turn spelling on or off: {error}");
            }
        }
    }
}

/// Puts the background of a page that has loaded behind it too. A page that sets
/// none is on white in a browser, or on a dark color with `color-scheme: dark`.
/// `WebKitGTK` shows what is behind any page for a moment while it scrolls fast.
fn show_background(webview: &Webview, organization_id: OrganizationId) {
    const SCRIPT: &str = r#"(() => {
        const styles = [document.documentElement, document.body]
            .filter((element) => element !== null)
            .map((element) => getComputedStyle(element));
        const own_color = styles
            .map(({backgroundColor}) => backgroundColor)
            .find((color) => !color.startsWith("rgba("));
        const has_light_text = styles[0].color === "rgb(255, 255, 255)";
        return own_color ?? (has_light_text ? "rgb(30, 30, 30)" : "rgb(255, 255, 255)");
    })()"#;
    let app = webview.app_handle().clone();
    let result = webview.eval_with_callback(SCRIPT, move |answer| {
        let background = parse_color(&answer);
        app_state::update_page(&app, organization_id, |page| page.background = background);
    });
    if let Err(error) = result {
        log::error!("Could not find out the background of a page: {error}");
    }
}

/// Asks the pages that have loaded for their background again. It can change with
/// the theme of the system.
pub(crate) fn update_backgrounds(app: &AppHandle) {
    for webview in shell::window(app).map_or_else(Vec::new, |window| window.webviews()) {
        let Some(organization_id) = organization_id(webview.label()) else {
            continue;
        };
        let has_loaded = app
            .state::<AppState>()
            .read(|state| state.page(organization_id).background.is_some());
        if has_loaded {
            show_background(&webview, organization_id);
        }
    }
}

/// Reads an opaque color as a page tells it, such as `"rgb(30, 30, 30)"`.
fn parse_color(answer: &str) -> Option<[u8; 3]> {
    let parts = answer.strip_prefix(r#""rgb("#)?.strip_suffix(r#")""#)?;
    let parts: Vec<u8> = parts
        .split(", ")
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    parts.try_into().ok()
}

/// WebView2 says of its own page for an error that it has loaded, and gives it the
/// address of the page that is missing. Only a script in it can tell.
#[cfg(windows)]
fn find_failed_load(
    webview: &Webview,
    organization_id: OrganizationId,
    url: &Url,
    content: PageContent,
) {
    let app = webview.app_handle().clone();
    let url = url.clone();
    let failed_webview = webview.clone();
    let result = webview.eval_with_callback("location.protocol", move |protocol| {
        // The page can have gone on to another one, which then has the error.
        let is_still_there = || failed_webview.url().is_ok_and(|current| current == url);
        if protocol == r#""chrome-error:""# && is_still_there() {
            crashes::recover_load(&app, organization_id, Some(&url));
        } else if content == PageContent::LoginElsewhere {
            app_state::update_page(&app, organization_id, |page| page.page_loaded(content));
        }
    });
    if let Err(error) = result {
        log::error!("Could not find out whether a page has loaded: {error}");
    }
}

/// How much of its page the web view has, to find out whether that still grows.
/// Returns `None` if the page doesn't answer.
#[cfg(target_os = "macos")]
pub(crate) async fn load_progress(
    app: &AppHandle,
    organization_id: OrganizationId,
) -> Option<String> {
    const SCRIPT: &str = "[document.readyState, document.all.length, \
        performance.getEntriesByType('resource').length].join()";
    let webview = app.get_webview(&label(organization_id))?;
    let (sender, mut answer) = mpsc::unbounded_channel();
    let result = webview.eval_with_callback(SCRIPT, move |progress| {
        // Nothing waits anymore if this took too long.
        let _ = sender.send(progress);
    });
    if let Err(error) = result {
        log::error!("Could not find out whether a page still loads: {error}");
    }
    let progress = time::timeout(LONGEST_ANSWER, answer.recv()).await.ok()??;
    // This is what an error in the script gives.
    (!progress.is_empty()).then_some(progress)
}

/// Allows what the web app needs, and nothing else.
///
/// By default, the user is asked. WebKitGTK can't ask, and refuses.
fn answer_permission_request(is_at_home: bool, permission: PermissionKind) -> PermissionResponse {
    // The user only sees the name of the app, and not that another site asks.
    if !is_at_home {
        return PermissionResponse::Deny;
    }
    match permission {
        // The sound of a notification plays without a click.
        PermissionKind::Autoplay => PermissionResponse::Allow,
        PermissionKind::AutomaticDownloads => PermissionResponse::Default,
        _ => PermissionResponse::Deny,
    }
}

/// Whether the web view of an organization is at the organization's address,
/// and not at that of another site that it logs in through.
pub(crate) fn is_at_home(app: &AppHandle, organization_id: OrganizationId) -> bool {
    let home = app.state::<AppState>().read(|state| {
        let organization = state.organizations().get(organization_id)?;
        Some(organization.url.clone())
    });
    home.is_some_and(|home| {
        is_at(app, organization_id, &home)
            && app.state::<ArrivedPages>().is_from(organization_id, &home)
    })
}

/// Whether the web view of an organization is at an address.
fn is_at(app: &AppHandle, organization_id: OrganizationId, address: &ServerUrl) -> bool {
    app.get_webview(&label(organization_id))
        .and_then(|webview| webview.url().ok())
        .is_some_and(|url| address.contains(&url))
}

/// Gives a page the whole window while it shows a video in full screen. The web
/// view only makes the window cover the screen. On macOS, it opens another
/// window for the video.
pub(crate) fn set_full_screen(
    app: &AppHandle,
    organization_id: OrganizationId,
    is_full_screen: bool,
) {
    app.state::<PageLayout>()
        .set_full_screen(organization_id, is_full_screen);
    lay_out(app);
    // If the video ends, the window leaves the full screen a moment later.
    if is_full_screen {
        shell::follow_full_screen(app);
    }
}

/// Whether a video takes the whole window, and not only the place of a page.
pub(crate) fn has_video(app: &AppHandle, is_window_full_screen: bool) -> bool {
    let active = usable_page(app);
    app.state::<PageLayout>()
        .has_video(active, is_window_full_screen)
}

/// Whether the window was in full screen when the pages last got their place.
pub(crate) fn was_window_full_screen(app: &AppHandle) -> bool {
    app.state::<PageLayout>()
        .was_window_full_screen
        .load(Ordering::Relaxed)
}

/// Whether the user is in this page.
///
/// A page can ask for something at any time, and web views don't say whether
/// the user clicked. A page that the user doesn't see must not interrupt them.
pub(crate) fn is_user_in(app: &AppHandle, organization_id: OrganizationId) -> bool {
    app.state::<AppState>()
        .read(|state| state.is_on_screen(organization_id))
        && shell::has_focus(app)
}

/// The active organization, if its page can be used.
fn usable_page(app: &AppHandle) -> Option<OrganizationId> {
    app.state::<AppState>().read(|state| {
        state
            .active_organization_id()
            .filter(|organization_id| state.page(*organization_id).is_usable())
    })
}

pub(crate) fn run_script(
    app: &AppHandle,
    organization_id: OrganizationId,
    script: &str,
) -> tauri::Result<()> {
    app.get_webview(&label(organization_id))
        .ok_or(tauri::Error::WebviewNotFound)?
        .eval(script)
}

/// The web app follows this part of its address. Before the user logs in, it
/// means nothing.
pub(crate) fn open_web_app_settings(
    app: &AppHandle,
    organization_id: OrganizationId,
) -> tauri::Result<()> {
    if !is_at_home(app, organization_id) {
        return Ok(());
    }
    run_script(app, organization_id, "location.hash = \"#settings\";")
}

pub(crate) fn run_script_in_active(app: &AppHandle, script: &str) -> tauri::Result<()> {
    let organization_id = app.state::<AppState>().read(State::active_organization_id);
    organization_id.map_or(Ok(()), |organization_id| {
        run_script(app, organization_id, script)
    })
}

pub(crate) fn active(app: &AppHandle) -> Option<Webview> {
    let organization_id = app
        .state::<AppState>()
        .read(State::active_organization_id)?;
    app.get_webview(&label(organization_id))
}

/// An error in one page doesn't keep this from the others.
pub(crate) fn for_each(app: &AppHandle, act: impl Fn(&Webview) -> tauri::Result<()>) {
    for webview in app.webviews().values() {
        if organization_id(webview.label()).is_some()
            && let Err(error) = act(webview)
        {
            log::error!("Could not change {}: {error}", webview.label());
        }
    }
}

/// Shows the page of the active organization in its place, and hides the rest.
/// The shell shows what is wrong with a page that can't be used.
///
/// This happens on the main thread. Elsewhere, the user could switch to another
/// page between a look at the state and the change to the pages.
pub(crate) fn lay_out(app: &AppHandle) {
    let app_to_change = app.clone();
    let result = app.run_on_main_thread(move || {
        if let Err(error) = try_lay_out(&app_to_change) {
            log::error!("Could not place the page: {error}");
        }
    });
    if let Err(error) = result {
        log::error!("Could not place the page: {error}");
    }
}

fn try_lay_out(app: &AppHandle) -> tauri::Result<()> {
    let Some(window) = shell::window(app) else {
        return Ok(());
    };
    let layout = app.state::<PageLayout>();
    let active = usable_page(app);
    let active_label = active.map(label);
    let is_window_full_screen = shell::covers_screen(&window)?;
    // The user can also leave it with the menu. macOS shows the video in a window
    // of its own.
    if let Some(organization_id) = layout.follow_window(is_window_full_screen)
        && !cfg!(target_os = "macos")
        && let Err(error) = run_script(app, organization_id, EXIT_FULL_SCREEN)
    {
        log::error!("Could not end the full screen of a page: {error}");
    }
    if let Err(error) = menu::follow_full_screen(app, is_window_full_screen) {
        log::error!("Could not show or hide the menu bar: {error}");
    }
    let insets = if layout.has_video(active, is_window_full_screen) {
        Some(PageInsets::NONE)
    } else {
        *lock(&layout.insets)
    };
    let size = room(&window)?;
    #[cfg(target_os = "macos")]
    let video_label = layout
        .follow_video_window(shell::full_screen::has_video(app))
        .map(label);

    for webview in window.webviews() {
        if webview.label() == shell::WEBVIEW_LABEL {
            continue;
        }
        // It is in the window of the video, where this would move it. If it were
        // hidden, the video could not end.
        #[cfg(target_os = "macos")]
        if Some(webview.label()) == video_label.as_deref() {
            let is_shown = insets.is_some() && Some(webview.label()) == active_label.as_deref();
            if is_shown || waits_for_video(app, &webview) {
                continue;
            }
        }
        let result = match insets {
            Some(insets) if Some(webview.label()) == active_label.as_deref() => webview
                .set_bounds(insets.bounds(size))
                .and_then(|()| webview.show()),
            _ => webview.hide(),
        };
        // The others still have to be right.
        if let Err(error) = result {
            log::error!("Could not place {}: {error}", webview.label());
        }
    }

    let shown = active.filter(|organization_id| {
        insets.is_some() && app.get_webview(&label(*organization_id)).is_some()
    });
    if layout.show(shown, Instant::now()) {
        focus(app);
    }
    Ok(())
}

/// Whether a page that the user left still has to end its video in full screen.
/// This asks it to do that.
#[cfg(target_os = "macos")]
fn waits_for_video(app: &AppHandle, webview: &Webview) -> bool {
    let end = app.state::<PageLayout>().end_video(Instant::now());
    if end == VideoEnd::Start {
        if let Err(error) = webview.eval(EXIT_FULL_SCREEN) {
            log::error!("Could not end the full screen of a page: {error}");
        }
        let app = app.clone();
        async_runtime::spawn(async move {
            // No event says that the web view is back in its place.
            let start = Instant::now();
            while start.elapsed() < LONGEST_VIDEO_END
                && lock(&app.state::<PageLayout>().ending_video).is_some()
            {
                time::sleep(VIDEO_END_INTERVAL).await;
                lay_out(&app);
            }
            lay_out(&app);
        });
    }
    end != VideoEnd::GiveUp
}

/// The space for web views in the window.
fn room(window: &Window) -> tauri::Result<LogicalSize<f64>> {
    // On Linux, the size of the window includes the menu bar. The shell always
    // has the size of the rest.
    let size = match window.get_webview(shell::WEBVIEW_LABEL) {
        Some(shell) if cfg!(target_os = "linux") => shell.size()?,
        _ => window.inner_size()?,
    };
    Ok(size.to_logical(window.scale_factor()?))
}

/// Gives the keyboard to the page that the user sees, or else to the shell, so
/// that typing works at once.
///
/// This does nothing while the user works in another app.
pub(crate) fn focus(app: &AppHandle) {
    if let Err(error) = try_focus(app) {
        log::error!("Could not focus the page: {error}");
    }
}

fn try_focus(app: &AppHandle) -> tauri::Result<()> {
    if !shell::has_focus(app) {
        // A menu can still have it. The page gets it after that.
        #[cfg(target_os = "linux")]
        app.state::<KeyMenu>().forget_list();
        return Ok(());
    }
    let shown = *lock(&app.state::<PageLayout>().shown);
    let webview = shown
        .and_then(|organization_id| app.get_webview(&label(organization_id)))
        .or_else(|| app.get_webview(shell::WEBVIEW_LABEL));
    if let Some(organization_id) = webview
        .as_ref()
        .and_then(|webview| organization_id(webview.label()))
    {
        links::follow_waiting(app, organization_id);
    }
    webview.map_or(Ok(()), |webview| webview.set_focus())
}

const LABEL_PREFIX: &str = "organization-";

/// The name of the web view of an organization.
pub(crate) fn label(organization_id: OrganizationId) -> String {
    format!("{LABEL_PREFIX}{organization_id}")
}

/// The organization that a web view belongs to, if it isn't the shell.
pub(crate) fn organization_id(label: &str) -> Option<OrganizationId> {
    label.strip_prefix(LABEL_PREFIX)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSETS: PageInsets = PageInsets {
        top: 30.0,
        right: 0.0,
        bottom: 0.0,
        left: 60.0,
    };

    #[test]
    fn only_an_opaque_color_of_a_page_goes_behind_it() {
        assert_eq!(parse_color(r#""rgb(28, 0, 255)""#), Some([28, 0, 255]));
        for answer in [
            "",
            "null",
            r#""rgba(28, 28, 28, 0.5)""#,
            r#""color(srgb 0.1 0.1 0.1)""#,
            r#""rgb(1, 2)""#,
            r#""rgb(1, 2, 3, 4)""#,
            r#""rgb(1, 2, 256)""#,
        ] {
            assert_eq!(parse_color(answer), None, "{answer}");
        }
    }

    fn bounds(width: f64, height: f64) -> Rect {
        INSETS.bounds(LogicalSize::new(width, height))
    }

    #[test]
    fn a_page_fills_the_rest_of_the_window() {
        let bounds = bounds(800.0, 600.0);

        assert_eq!(bounds.position, LogicalPosition::new(60.0, 30.0).into());
        assert_eq!(bounds.size, LogicalSize::new(740.0, 570.0).into());
    }

    #[test]
    fn a_page_is_never_smaller_than_nothing() {
        assert_eq!(bounds(20.0, 20.0).size, LogicalSize::new(0.0, 0.0).into());
    }

    #[test]
    fn a_page_gets_the_whole_window_for_a_video() {
        let layout = PageLayout::default();
        let [id, other_id] = [OrganizationId::generate(), OrganizationId::generate()];
        layout.set_full_screen(id, true);
        assert!(!layout.has_video(Some(id), true));

        layout.set(Some(INSETS));
        assert!(layout.has_video(Some(id), true));
        assert!(!layout.has_video(Some(id), false));
        assert!(!layout.has_video(Some(other_id), true));
        assert!(!layout.has_video(None, true));

        layout.set_full_screen(other_id, false);
        assert!(layout.has_video(Some(id), true));
        layout.set_full_screen(id, false);
        assert!(!layout.has_video(Some(id), true));
    }

    #[test]
    fn a_video_leaves_the_full_screen_with_the_window() {
        let layout = PageLayout::default();
        let id = OrganizationId::generate();
        layout.set(Some(INSETS));
        assert_eq!(layout.follow_window(false), None);

        // The page can be faster than the window.
        layout.set_full_screen(id, true);
        assert_eq!(layout.follow_window(false), None);
        assert_eq!(layout.follow_window(true), None);
        assert!(layout.has_video(Some(id), true));

        assert_eq!(layout.follow_window(false), Some(id));
        assert_eq!(layout.follow_window(false), None);
        assert_eq!(layout.follow_window(true), None);
        assert!(!layout.has_video(Some(id), true));
    }

    #[test]
    fn a_page_has_a_moment_to_end_its_video() {
        let layout = PageLayout::default();
        let [id, other_id] = [OrganizationId::generate(), OrganizationId::generate()];
        let left_at = Instant::now();
        layout.show(Some(id), left_at);
        assert_eq!(layout.follow_video_window(false), None);
        assert_eq!(layout.follow_video_window(true), Some(id));

        layout.show(Some(other_id), left_at);
        assert_eq!(layout.follow_video_window(true), Some(id));
        assert_eq!(layout.end_video(left_at), VideoEnd::Start);
        assert_eq!(layout.end_video(left_at), VideoEnd::Wait);
        let too_late = left_at + LONGEST_VIDEO_END;
        assert_eq!(layout.end_video(too_late), VideoEnd::GiveUp);

        assert_eq!(layout.follow_video_window(false), None);
        assert_eq!(layout.end_video(too_late), VideoEnd::Start);
    }

    #[test]
    fn a_page_stays_until_the_next_one_arrives() {
        let pages = ArrivedPages::default();
        let id = OrganizationId::generate();
        let server = ServerUrl::from_user_input("https://chat.example.com").unwrap();
        let arrive = |url: &str| pages.arrived(id, Url::parse(url).unwrap());

        arrive("https://login.example.org/");
        assert!(!pages.is_from(id, &server));
        arrive("https://chat.example.com/login/");
        assert!(pages.is_from(id, &server));
        arrive("about:blank");
        assert!(!pages.is_from(id, &server));
    }

    #[test]
    fn a_page_counts_for_a_moment_after_the_user_leaves_it() {
        let layout = PageLayout::default();
        let [id, other_id] = [OrganizationId::generate(), OrganizationId::generate()];
        let start = Instant::now();
        let soon = start + Duration::from_secs(9);
        let later = start + Duration::from_secs(11);

        assert!(layout.show(Some(id), start));
        assert!(!layout.show(Some(id), start));
        assert!(layout.is_or_was_just_shown(id, later));
        assert!(!layout.is_or_was_just_shown(other_id, start));

        assert!(layout.show(Some(other_id), start));
        assert!(layout.is_or_was_just_shown(id, soon));
        assert!(!layout.is_or_was_just_shown(id, later));
    }

    #[test]
    fn another_site_gets_no_permissions() {
        for permission in [PermissionKind::Autoplay, PermissionKind::AutomaticDownloads] {
            assert_ne!(
                answer_permission_request(true, permission),
                PermissionResponse::Deny
            );
            assert_eq!(
                answer_permission_request(false, permission),
                PermissionResponse::Deny
            );
        }
    }

    #[test]
    fn no_page_can_record_the_user() {
        for permission in [
            PermissionKind::Camera,
            PermissionKind::Microphone,
            PermissionKind::DisplayCapture,
        ] {
            assert_eq!(
                answer_permission_request(true, permission),
                PermissionResponse::Deny
            );
        }
    }

    #[test]
    fn a_web_view_belongs_to_one_organization() {
        let id = OrganizationId::generate();

        assert_eq!(organization_id(&label(id)), Some(id));
        assert_eq!(organization_id(shell::WEBVIEW_LABEL), None);
    }
}
