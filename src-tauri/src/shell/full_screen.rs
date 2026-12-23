//! Closes a window that is in full screen, as zulip-desktop does, and follows the
//! window of a video.
//!
//! macOS only hides the window after it has left the full screen, which takes
//! about a second.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use objc2::{MainThreadMarker, rc::Retained, runtime::AnyObject};
use objc2_app_kit::{NSApplication, NSWindow, NSWindowStyleMask};
use tauri::{AppHandle, Manager};

use super::{hide, window};
use crate::app_state::lock;

/// macOS can refuse to leave the full screen. If the user leaves it later, the
/// window has to stay.
const LONGEST_CHANGE: Duration = Duration::from_secs(5);

/// When the user closed the window, while it leaves the full screen.
#[derive(Default)]
pub(crate) struct WaitingClose(Mutex<Option<Instant>>);

/// Returns whether the window closes later.
pub(super) fn leave_to_close(app: &AppHandle) -> bool {
    let window =
        own_window(app).filter(|window| window.styleMask().contains(NSWindowStyleMask::FullScreen));
    if let Some(window) = &window {
        // `Window::set_fullscreen` would say at once that the window has left.
        window.toggleFullScreen(None);
        *lock(&app.state::<WaitingClose>().0) = Some(Instant::now());
    }
    window.is_some()
}

/// The windows of the app, with those that it did not open itself.
fn windows() -> Vec<Retained<NSWindow>> {
    MainThreadMarker::new().map_or_else(Vec::new, |main_thread| {
        let app = NSApplication::sharedApplication(main_thread);
        app.windows().to_vec()
    })
}

fn own_window(app: &AppHandle) -> Option<Retained<NSWindow>> {
    let title = window(app)?.title().ok()?;
    windows()
        .into_iter()
        .find(|window| window.title().to_string() == title)
}

/// Whether a page shows a video in full screen. macOS then moves its web view
/// into another window, and puts this in its place.
pub(crate) fn has_video(app: &AppHandle) -> bool {
    own_window(app)
        .and_then(|window| window.contentView())
        .is_some_and(|content| {
            let views = content.subviews();
            views
                .iter()
                .any(|view| is_a(&view, "FullScreenPlaceholderView"))
        })
}

/// Brings the window of a video to the front. Returns whether there is one.
pub(super) fn show_video(app: &AppHandle) -> bool {
    if !has_video(app) {
        return false;
    }
    let window = windows()
        .into_iter()
        .find(|window| window.isVisible() && is_a(window, "WebCoreFullScreenWindow"));
    if let Some(window) = &window {
        window.makeKeyAndOrderFront(None);
    }
    window.is_some()
}

/// macOS puts something before the name of a class while it observes the object.
fn is_a(object: &AnyObject, end_of_name: &str) -> bool {
    object
        .class()
        .name()
        .to_bytes()
        .ends_with(end_of_name.as_bytes())
}

/// The window has left the full screen.
pub(super) fn finish_close(app: &AppHandle) {
    let closed_at = lock(&app.state::<WaitingClose>().0).take();
    if closed_at.is_some_and(|closed_at| closed_at.elapsed() < LONGEST_CHANGE)
        && let Err(error) = hide(app)
    {
        log::error!("Could not hide the window: {error}");
    }
}

/// The user wants the window after all.
pub(super) fn forget_close(app: &AppHandle) {
    lock(&app.state::<WaitingClose>().0).take();
}
