//! Tells the web app whether the user is at the computer.
//!
//! A page only sees what happens in the page, so without this it would show
//! the user as away while they work in another app.

use std::{thread, time::Duration};

use tauri::{AppHandle, Manager};
use user_idle2::UserIdle;

use crate::bridge::{PageConnections, PageMessage};

/// The web app uses the same time in a browser.
const IDLE_AFTER_SECONDS: u64 = 5 * 60;
const CHECK_INTERVAL: Duration = Duration::from_secs(15);

/// Starts to watch, unless the system can't tell. Some Linux desktops can't,
/// and then the web app decides by itself.
pub(crate) fn watch(app: &AppHandle) {
    if is_idle().is_none() {
        log::info!("This system doesn't tell whether the user is idle");
        return;
    }
    let app = app.clone();
    thread::spawn(move || {
        let mut last = None;
        loop {
            let current = is_idle();
            if let Some(is_idle) = current
                && current != last
            {
                app.state::<PageConnections>()
                    .send_to_all(&app, PageMessage::Activity { is_idle });
            }
            last = current;
            thread::sleep(CHECK_INTERVAL);
        }
    });
}

pub(crate) fn is_idle() -> Option<bool> {
    #[cfg(target_os = "linux")]
    if !is_x11() && !has_mutter().unwrap_or_default() {
        return None;
    }
    UserIdle::get_time()
        .ok()
        .map(|time| time.as_seconds() >= IDLE_AFTER_SECONDS)
}

/// A Wayland desktop doesn't always set its variable, because apps also find it by
/// its usual name. Then there is no X server either, or the app uses that.
#[cfg(target_os = "linux")]
fn is_x11() -> bool {
    let is_set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    is_set("DISPLAY") && !is_set("WAYLAND_DISPLAY")
}

/// Under Wayland, only Mutter tells `user_idle2` when the user was last active.
/// Without it, that asks the X server. This one knows only of the user's input in
/// apps for X11, and `user_idle2` crashes if there is none.
#[cfg(target_os = "linux")]
fn has_mutter() -> zbus::Result<bool> {
    let connection = zbus::blocking::Connection::session()?;
    let bus = zbus::blocking::fdo::DBusProxy::new(&connection)?;
    Ok(bus.name_has_owner("org.gnome.Mutter.IdleMonitor".try_into()?)?)
}
