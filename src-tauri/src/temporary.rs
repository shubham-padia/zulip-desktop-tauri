//! Files that nobody needs once the app stops.
//!
//! The app can stop before it deletes one of them. So they are all in one
//! folder, which the app empties when it starts.

use std::{fs, io, path::PathBuf};

use tauri::{AppHandle, Manager};

/// Returns a folder for one kind of file, and creates it if it isn't there.
pub(crate) fn folder(app: &AppHandle, name: &str) -> tauri::Result<PathBuf> {
    let folder = root(app)?.join(name);
    fs::create_dir_all(&folder)?;
    Ok(folder)
}

pub(crate) fn delete_all(app: &AppHandle) -> tauri::Result<()> {
    match fs::remove_dir_all(root(app)?) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

fn root(app: &AppHandle) -> tauri::Result<PathBuf> {
    Ok(app.path().app_cache_dir()?.join("temporary"))
}
