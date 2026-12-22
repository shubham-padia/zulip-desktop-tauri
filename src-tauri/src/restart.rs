//! Starting the app again. Everything that does this has to use `restart`.

use std::{fs, io, path::PathBuf};

use tauri::{AppHandle, Manager};

/// Tells the app that starts that the user was using it. This is not an
/// argument, because Tauri and installers pass on the old ones.
const FILE_NAME: &str = "restarted";

pub(crate) fn restart(app: &AppHandle) {
    let result = path(app).and_then(|path| Ok(fs::write(path, "")?));
    if let Err(error) = result {
        log::warn!("The window may start hidden: {error}");
    }
    // The event `ExitRequested` has the code `RESTART_EXIT_CODE` then.
    app.request_restart();
}

/// Whether the app stopped only to start again. Only the first call can tell.
pub(crate) fn finish(app: &AppHandle) -> bool {
    match path(app).and_then(|path| Ok(fs::remove_file(path)?)) {
        Ok(()) => true,
        Err(tauri::Error::Io(error)) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => {
            log::warn!("Could not find out whether this is a restart: {error}");
            false
        }
    }
}

fn path(app: &AppHandle) -> tauri::Result<PathBuf> {
    Ok(app.path().app_config_dir()?.join(FILE_NAME))
}
