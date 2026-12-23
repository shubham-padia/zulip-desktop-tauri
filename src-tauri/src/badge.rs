//! Shows the number of unread messages on the app's icon.

#[cfg(not(target_os = "macos"))]
use std::io;

#[cfg(not(target_os = "macos"))]
use tauri::image::Image;
use tauri::{AppHandle, Manager};
#[cfg(not(target_os = "macos"))]
use zulip_desktop_core::{CountColors, count_icon};

use crate::app_state::{AppState, Shown};
#[cfg(not(target_os = "linux"))]
use crate::shell;

/// The number that the icon shows.
#[derive(Default)]
pub(crate) struct Badge(Shown<u32>);

pub(crate) fn update(app: &AppHandle) -> tauri::Result<()> {
    let count = app.state::<AppState>().read(|state| {
        if state.settings().settings.show_unread_badge {
            state.unread_counts().total()
        } else {
            0
        }
    });
    #[cfg(not(target_os = "linux"))]
    let Some(window) = shell::window(app) else {
        return Ok(());
    };
    app.state::<Badge>().0.update(count, |&count| {
        #[cfg(target_os = "macos")]
        let result = window.set_badge_label(dock_label(count));
        #[cfg(target_os = "linux")]
        let result = tell_dock(app, count);
        #[cfg(windows)]
        let result = window.set_overlay_icon(overlay(count)?);
        result
    })
}

/// Like in zulip-desktop, a large number doesn't cover the icon.
#[cfg(target_os = "macos")]
fn dock_label(count: u32) -> Option<String> {
    match count {
        0 => None,
        1..100 => Some(count.to_string()),
        100.. => Some(">99".to_owned()),
    }
}

/// Tells the dock of KDE, Ubuntu and others the number.
///
/// Tauri does this with a library that few people have. Without it, nothing
/// would show the number.
#[cfg(target_os = "linux")]
fn tell_dock(app: &AppHandle, count: u32) -> tauri::Result<()> {
    use gtk::gio::{self, BusType, Cancellable};

    let message = dock_message(&app.package_info().name, count);
    gio::bus_get_sync(BusType::Session, Cancellable::NONE)
        .and_then(|bus| {
            bus.emit_signal(
                None,
                "/com/canonical/unity/launcherentry",
                "com.canonical.Unity.LauncherEntry",
                "Update",
                Some(&message),
            )
        })
        .map_err(|error| io::Error::other(error).into())
}

/// The package names the desktop entry after the app.
#[cfg(target_os = "linux")]
fn dock_message(app_name: &str, count: u32) -> gtk::glib::Variant {
    use std::collections::BTreeMap;

    use gtk::glib::prelude::ToVariant;

    let properties = BTreeMap::from([
        ("count", i64::from(count).to_variant()),
        ("count-visible", (count > 0).to_variant()),
    ]);
    (format!("application://{app_name}.desktop"), properties).to_variant()
}

/// Shows the number on a new button in the taskbar. Hiding the window removes
/// the old one.
#[cfg(windows)]
pub(crate) fn show_again(app: &AppHandle) {
    app.state::<Badge>().0.forget();
    if let Err(error) = update(app) {
        log::error!("Could not update the badge: {error}");
    }
}

/// Windows has no badge for a number, only a small icon in a corner.
#[cfg(windows)]
fn overlay(count: u32) -> tauri::Result<Option<Image<'static>>> {
    /// Enough for a display at 200%.
    const SIZE: u16 = 32;
    const COLORS: CountColors = CountColors {
        background: [0xf4, 0x20, 0x20],
        text: [0xff, 0xff, 0xff],
    };

    if count == 0 {
        Ok(None)
    } else {
        draw(count, SIZE, COLORS).map(Some)
    }
}

/// Draws an icon with the number of unread messages.
#[cfg(not(target_os = "macos"))]
pub(crate) fn draw(count: u32, size: u16, colors: CountColors) -> tauri::Result<Image<'static>> {
    let pixels = count_icon(count, size, colors)
        .map_err(|error| tauri::Error::InvalidIcon(io::Error::other(error)))?;
    Ok(Image::new_owned(pixels, size.into(), size.into()))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use gtk::glib::Variant;

    use super::*;

    #[test]
    fn the_dock_hides_the_number_when_everything_is_read() {
        for (count, expected) in [
            (
                3,
                "('application://Zulip.desktop', {'count': <int64 3>, 'count-visible': <true>})",
            ),
            (
                0,
                "('application://Zulip.desktop', {'count': <int64 0>, 'count-visible': <false>})",
            ),
        ] {
            let expected = Variant::parse(None, expected).unwrap();
            assert_eq!(dock_message("Zulip", count), expected);
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn a_large_number_does_not_cover_the_icon() {
        for (count, expected) in [
            (0, None),
            (99, Some("99".to_owned())),
            (100, Some(">99".to_owned())),
        ] {
            assert_eq!(dock_label(count), expected);
        }
    }
}
