//! Shows the number of unread messages on the app's icon.

#[cfg(not(target_os = "macos"))]
use std::io;

#[cfg(not(target_os = "macos"))]
use tauri::image::Image;
use tauri::{AppHandle, Manager};
#[cfg(not(target_os = "macos"))]
use zulip_desktop_core::{CountColors, count_icon};

use crate::{
    app_state::{AppState, Shown},
    shell,
};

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
    let Some(window) = shell::window(app) else {
        return Ok(());
    };
    app.state::<Badge>().0.update(count, |&count| {
        // On Linux, this only works on desktops with Unity's launcher API.
        #[cfg(not(windows))]
        let result = window.set_badge_count((count > 0).then_some(count.into()));
        #[cfg(windows)]
        let result = window.set_overlay_icon(overlay(count)?);
        result
    })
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
