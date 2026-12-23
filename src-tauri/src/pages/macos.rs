//! Keeps the keyboard at the page that the user sees.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSView};
use tauri::AppHandle;

use super::focus;

/// macOS gives the keyboard to a page that puts the cursor in a field, as the
/// login page does, even if the page is hidden. No event tells about that, so
/// this runs after each round of events, before the next key arrives.
pub(crate) fn take_keyboard_from_hidden_page(app: &AppHandle) {
    let has_hidden_view_keyboard = MainThreadMarker::new()
        .and_then(|main_thread| NSApplication::sharedApplication(main_thread).keyWindow())
        .and_then(|window| window.firstResponder())
        .and_then(|responder| responder.downcast::<NSView>().ok())
        .is_some_and(|view| view.isHiddenOrHasHiddenAncestor());
    if has_hidden_view_keyboard {
        focus(app);
    }
}
