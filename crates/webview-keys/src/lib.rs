//! Tells the app about a key before a web view on Windows gets it.
//!
//! `WebView2` gives a key only to the page that has the keyboard, so the menu of
//! the app never sees its own shortcuts. This connects the event that `WebView2`
//! has for that. The app decides what the key does.
//!
//! This is the only package that may contain `unsafe` code. Keep everything else
//! out of it.

#![cfg(windows)]

use webview2_com::{
    AcceleratorKeyPressedEventHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
        COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, COREWEBVIEW2_PHYSICAL_KEY_STATUS,
        ICoreWebView2AcceleratorKeyPressedEventArgs, ICoreWebView2Controller,
    },
};
use windows_core::Result;

/// A key that the user pressed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PressedKey {
    /// The virtual-key code of Windows.
    pub code: u32,
    /// Whether the user holds the key down, and Windows presses it again.
    pub is_repeat: bool,
}

/// Calls `take` when the user presses a key in the web view, for as long as the
/// web view exists. If that returns `true`, the page doesn't get the key.
///
/// `WebView2` only tells about keys that can be a shortcut. These are the ones
/// that the user presses together with Control or Alt, and those that don't
/// write anything, such as F11. A page can't cause this event.
///
/// The web view waits for the answer, so `take` must not wait for the web view.
/// It must not show a dialog or handle messages of Windows either, because then
/// the next key could call it before it ends.
///
/// # Errors
///
/// Returns an error if the web view has closed already.
pub fn listen(
    controller: &ICoreWebView2Controller,
    take: impl Fn(PressedKey) -> bool + 'static,
) -> Result<()> {
    let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, event| {
        if let Some(event) = event
            && let Some(key) = pressed_key(&event)?
            && take(key)
        {
            // SAFETY: `event` is a reference that `WebView2` gave to this
            // handler, which still runs. The other argument is a plain value.
            unsafe { event.SetHandled(true) }?;
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: `controller` is a reference to a live object, on its own thread,
    // because the type can't move to another one. `WebView2` keeps its own
    // reference to `handler`. It writes to `token` only during this call.
    unsafe { controller.add_AcceleratorKeyPressed(&handler, &raw mut token) }
}

/// Returns `None` when the user releases a key.
fn pressed_key(event: &ICoreWebView2AcceleratorKeyPressedEventArgs) -> Result<Option<PressedKey>> {
    let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
    // SAFETY: `event` is a reference to a live object, and `kind` is a value of
    // the right type that lives longer than this call.
    unsafe { event.KeyEventKind(&raw mut kind) }?;
    if ![
        COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
        COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN,
    ]
    .contains(&kind)
    {
        return Ok(None);
    }
    let mut code = 0;
    // SAFETY: As above, for `code`.
    unsafe { event.VirtualKey(&raw mut code) }?;
    let mut status = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
    // SAFETY: As above, for `status`.
    unsafe { event.PhysicalKeyStatus(&raw mut status) }?;
    Ok(Some(PressedKey {
        code,
        is_repeat: status.WasKeyDown.as_bool(),
    }))
}
