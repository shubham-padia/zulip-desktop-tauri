//! Ending the app, also to start it again. Everything that does this has to use
//! `quit` or `restart`.

use std::{
    fs, io,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use tauri::{AppHandle, Manager, async_runtime};
#[cfg(unix)]
use tokio::signal::unix::{SignalKind, signal};
use tokio::time;

#[cfg(unix)]
use crate::updates;
use crate::{app_state::AppState, pages, shell};

/// How long the pages get to save what the user typed. Nothing waits longer for
/// a page that doesn't respond. macOS writes to the disk half a second after a
/// page has saved something.
const SAVE_TIME: Duration = Duration::from_secs(1);

/// How long the app can take to quit when the system ends it.
#[cfg(unix)]
const MOST_QUIT_TIME: Duration = Duration::from_secs(10);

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
        app.state::<AppState>().save();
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

/// Quits when the system asks the app to end, as systemd does when the user logs
/// out or the computer shuts down. Without this, the app would stop at once.
#[cfg(unix)]
pub(crate) fn watch_for_termination(app: &AppHandle) {
    let app = app.clone();
    async_runtime::spawn(async move {
        let mut requests = match signal(SignalKind::terminate()) {
            Ok(requests) => requests,
            Err(error) => {
                log::error!("Could not watch for a request to end the app: {error}");
                return;
            }
        };
        requests.recv().await;
        log::info!("The system ends the app");
        // An app that doesn't respond still has to end.
        async_runtime::spawn(async {
            time::sleep(MOST_QUIT_TIME).await;
            std::process::exit(1);
        });
        // The system could stop the installer halfway.
        updates::skip_install(&app);
        quit(&app);
    });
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
