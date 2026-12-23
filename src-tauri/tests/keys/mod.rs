//! The real keyboard, which only one window has.

#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;

pub(crate) use system::{give_to, press};

#[derive(Clone, Copy)]
pub(crate) enum Key {
    /// The app doesn't use it.
    Unused,
    /// It goes to the list of organizations, and back to the page.
    F6,
}
