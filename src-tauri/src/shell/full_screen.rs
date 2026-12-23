//! Closes a window that is in full screen, as zulip-desktop does.
//!
//! macOS only hides the window after it has left the full screen, which takes
//! about a second.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSWindowStyleMask};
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
    let is_leaving = window(app)
        .and_then(|window| window.title().ok())
        .is_some_and(|title| leave(&title));
    if is_leaving {
        *lock(&app.state::<WaitingClose>().0) = Some(Instant::now());
    }
    is_leaving
}

/// `Window::set_fullscreen` would say at once that the window has left.
fn leave(title: &str) -> bool {
    let Some(main_thread) = MainThreadMarker::new() else {
        return false;
    };
    let windows = NSApplication::sharedApplication(main_thread).windows();
    // A video can have a window of its own.
    let window = windows.iter().find(|window| {
        window.styleMask().contains(NSWindowStyleMask::FullScreen)
            && window.title().to_string() == title
    });
    if let Some(window) = &window {
        window.toggleFullScreen(None);
    }
    window.is_some()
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
