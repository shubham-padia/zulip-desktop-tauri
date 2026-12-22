//! Ending the app, also to start it again. Everything that does this has to use
//! `quit` or `restart`.

use std::{
    fs, io,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use tauri::{AppHandle, Manager, async_runtime};
use tokio::time;

use crate::{pages, shell};

/// How long the pages get to save what the user typed. Nothing waits longer for
/// a page that doesn't respond. macOS writes to the disk half a second after a
/// page has saved something.
const SAVE_TIME: Duration = Duration::from_secs(1);

/// Tells the app that starts that the user was using it. This is not an
/// argument, because Tauri and installers pass on the old ones.
const FILE_NAME: &str = "restarted";

/// Whether the pages have been told to save what the user typed.
#[derive(Default)]
pub(crate) struct SavedDrafts(AtomicBool);

pub(crate) fn quit(app: &AppHandle) {
    save_and_end(app, |app| app.exit(0));
}

pub(crate) fn restart(app: &AppHandle) {
    save_and_end(app, start_again);
}

fn save_and_end(app: &AppHandle, end: impl FnOnce(&AppHandle) + Send + 'static) {
    save_drafts(app);
    // What the user types from now on would be lost.
    if let Err(error) = shell::hide(app) {
        log::error!("Could not hide the window: {error}");
    }
    let app = app.clone();
    async_runtime::spawn(async move {
        time::sleep(SAVE_TIME).await;
        end(&app);
    });
}

/// Returns whether this was the first time.
fn save_drafts(app: &AppHandle) -> bool {
    // The app can quit before it has started completely.
    let is_first = app
        .try_state::<SavedDrafts>()
        .is_some_and(|saved| !saved.0.swap(true, Ordering::Relaxed));
    if is_first {
        pages::save_drafts(app);
    }
    is_first
}

/// Lets the pages save if macOS ends the app: after Quit in the menu or in the
/// Dock, or when the user logs out. It doesn't ask the app before that, so the
/// app can only take a moment longer.
#[cfg(target_os = "macos")]
pub(crate) fn finish_pages(app: &AppHandle) {
    if save_drafts(app) {
        std::thread::sleep(SAVE_TIME);
    }
}

fn start_again(app: &AppHandle) {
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
