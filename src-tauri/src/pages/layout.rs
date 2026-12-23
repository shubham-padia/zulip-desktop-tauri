//! Which page the user sees, and where it is in the window.

use std::{
    collections::HashMap,
    mem,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use serde::Deserialize;
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, Rect, Window};
#[cfg(target_os = "macos")]
use tauri::{Webview, async_runtime};
#[cfg(target_os = "macos")]
use tokio::time;
use ts_rs::TS;
use zulip_desktop_core::OrganizationId;

use super::{label, organization_id, run_script};
#[cfg(target_os = "linux")]
use crate::organization_menu::KeyMenu;
use crate::{
    app_state::{AppState, lock},
    links, menu, shell,
};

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
pub(super) const LONGEST_ANSWER: Duration = Duration::from_secs(10);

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

    pub(super) fn set_full_screen(&self, organization_id: OrganizationId, is_full_screen: bool) {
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

    pub(super) fn forget(&self, organization_id: OrganizationId) {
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

/// The active organization, if its page can be used.
fn usable_page(app: &AppHandle) -> Option<OrganizationId> {
    app.state::<AppState>().read(|state| {
        state
            .active_organization_id()
            .filter(|organization_id| state.page(*organization_id).is_usable())
    })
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
}
