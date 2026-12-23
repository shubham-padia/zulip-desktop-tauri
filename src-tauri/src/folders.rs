//! The folders with the files of the app, and with those of zulip-desktop.

use std::path::PathBuf;

use tauri::{AppHandle, Manager, Wry};
use zulip_desktop_core::{Folders, last_used_folder, make_private_folder};

use crate::platform;

/// The name of zulip-desktop's folder in the system's folder for settings.
const ELECTRON_FOLDER: &str = "Zulip";
/// The system's folder for settings, as the snap and the Flatpak of
/// zulip-desktop see it, in the home folder.
const SANDBOXED_CONFIG_FOLDERS: [&str; 2] = [
    "snap/zulip/current/.config",
    ".var/app/org.zulip.Zulip/config",
];

/// Where the app and its web views save files. Two of these can be the same.
pub(crate) fn own(app: &AppHandle) -> tauri::Result<[PathBuf; 4]> {
    let path = app.path();
    Ok([
        path.app_config_dir()?,
        path.app_data_dir()?,
        path.app_local_data_dir()?,
        path.app_cache_dir()?,
    ])
}

/// Keeps other users of the computer from the logins and the messages in the
/// app's folders. Some systems let them open the home folder, and WebKitGTK
/// lets everyone read its files.
pub(crate) fn protect(app: &AppHandle) -> tauri::Result<()> {
    // On macOS, the logs are somewhere else.
    let logs = app.path().app_log_dir()?;
    for folder in own(app)?.iter().chain([&logs]) {
        if let Err(error) = make_private_folder(folder) {
            log::error!("Could not protect {}: {error}", folder.display());
        }
    }
    Ok(())
}

/// `has_own_profile` is for a copy of the app that is being tested, which must
/// not show the organizations that the developer uses.
pub(crate) fn find(app: &impl Manager<Wry>, has_own_profile: bool) -> tauri::Result<Folders> {
    let electron_data = if has_own_profile {
        None
    } else {
        let mut config_folders = vec![app.path().config_dir()?];
        if cfg!(target_os = "linux") {
            let home = app.path().home_dir()?;
            config_folders.extend(SANDBOXED_CONFIG_FOLDERS.map(|folder| home.join(folder)));
        }
        last_used_folder(
            config_folders
                .iter()
                .map(|folder| folder.join(ELECTRON_FOLDER))
                .collect(),
        )
    };
    Ok(Folders {
        config: app.path().app_config_dir()?,
        electron_data,
        enterprise_config: platform::enterprise_config(),
    })
}
