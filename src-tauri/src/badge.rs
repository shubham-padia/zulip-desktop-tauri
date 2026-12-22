//! Shows the number of unread messages on the app's icon.

use tauri::{AppHandle, Manager};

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
fn overlay(count: u32) -> tauri::Result<Option<tauri::image::Image<'static>>> {
    use std::io;

    use zulip_desktop_core::{CountColors, count_icon};

    /// Enough for a display at 200%.
    const SIZE: u16 = 32;
    const COLORS: CountColors = CountColors {
        background: [0xf4, 0x20, 0x20],
        text: [0xff, 0xff, 0xff],
    };

    if count == 0 {
        return Ok(None);
    }
    let pixels = count_icon(count, SIZE, COLORS)
        .map_err(|error| tauri::Error::InvalidIcon(io::Error::other(error)))?;
    Ok(Some(tauri::image::Image::new_owned(
        pixels,
        SIZE.into(),
        SIZE.into(),
    )))
}
