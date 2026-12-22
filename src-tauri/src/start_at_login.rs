//! Starting the app when the user logs in to the computer.

use tauri::{AppHandle, Manager};
use tauri_plugin_autostart::AutoLaunchManager;
use zulip_desktop_core::{EffectiveSettings, State};

use crate::app_state::{AppState, Shown};

type Result = std::result::Result<(), tauri_plugin_autostart::Error>;

/// Whether the setting is on, as the system was last told.
#[derive(Default)]
pub(crate) struct StartAtLogin(Shown<bool>);

/// Makes the system agree with the setting when the app starts.
///
/// The user can also turn this off in the system, which has to last. The system
/// then keeps the app's entry with a mark, or a record elsewhere. So this only
/// adds an entry if there is none, and only if the administrator wants it. On
/// Windows, a mark counts as no entry, so there the administrator's setting
/// wins.
pub(crate) fn check(app: &AppHandle) -> Result {
    let EffectiveSettings {
        settings, locked, ..
    } = app.state::<AppState>().read(State::settings);
    let is_on = settings.start_at_login;
    let shown = &app.state::<StartAtLogin>().0;
    shown.update(is_on, |_| Ok::<_, tauri_plugin_autostart::Error>(()))?;
    let Some(system) = app.try_state::<AutoLaunchManager>() else {
        return Ok(());
    };
    let is_locked = locked.contains(&"start_at_login");
    let has_entry = system.is_enabled()?;
    if is_on && !has_entry && is_locked {
        system.enable()?;
    } else if !is_on && has_entry && is_locked {
        system.disable()?;
    }
    #[cfg(target_os = "linux")]
    if is_on && has_entry && has_old_path(app) {
        system.enable()?;
    }
    Ok(())
}

/// Whether the entry is for an earlier version of an `AppImage`, which can have
/// another path.
#[cfg(target_os = "linux")]
fn has_old_path(app: &AppHandle) -> bool {
    use std::{env, fs};

    use tauri::utils::{config::BundleType, platform::bundle_type};

    // Desktops write one of these if the user turns the entry off. A new entry
    // would lose it.
    const OFF: [&str; 2] = ["Hidden=true", "X-GNOME-Autostart-enabled=false"];

    // Every program that an AppImage starts gets this variable too.
    if bundle_type() != Some(BundleType::AppImage) {
        return false;
    }
    let Some(path) = env::var_os("APPIMAGE") else {
        return false;
    };
    let name = format!("autostart/{}.desktop", app.package_info().name);
    app.path()
        .config_dir()
        .ok()
        .and_then(|folder| fs::read_to_string(folder.join(name)).ok())
        .is_some_and(|entry| {
            !entry.contains(&*path.to_string_lossy()) && !OFF.iter().any(|off| entry.contains(off))
        })
}

/// Removes the app's entry, whatever the setting says.
pub(crate) fn turn_off(app: &AppHandle) -> Result {
    app.try_state::<AutoLaunchManager>()
        .map_or(Ok(()), |system| system.disable())
}

/// Tells the system when the setting changes.
pub(crate) fn update(app: &AppHandle) -> Result {
    let is_on = app
        .state::<AppState>()
        .read(|state| state.settings().settings.start_at_login);
    app.state::<StartAtLogin>()
        .0
        .update(is_on, |_| match app.try_state::<AutoLaunchManager>() {
            Some(system) if is_on => system.enable(),
            Some(system) => system.disable(),
            None => Ok(()),
        })
}
