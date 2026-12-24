//! Ending the app, also to start it again. Everything that does this has to use
//! `quit` or `restart`.

#[cfg(windows)]
use std::sync::mpsc;
use std::{
    fs, io,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

use tauri::{AppHandle, Manager, async_runtime};
use tokio::time;
#[cfg(unix)]
use tokio::{
    runtime,
    signal::unix::{SignalKind, signal},
};
#[cfg(windows)]
use winsafe::{
    co,
    gui::{WindowMain, WindowMainOpts},
    prelude::*,
};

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

/// How long the main thread can take to tell the pages to save. Windows gives an
/// app five seconds to answer.
#[cfg(windows)]
const MOST_ANSWER_TIME: Duration = Duration::from_secs(3);

/// Tells the app that starts that the user was using it. This is not an
/// argument, because Tauri and installers pass on the old ones.
const FILE_NAME: &str = "restarted";

/// Whether the pages have been told to save what the user typed.
#[derive(Default)]
pub(crate) struct SavedDrafts(AtomicBool);

/// Whether the user opened the app while it was quitting.
#[derive(Default)]
pub(crate) struct Reopened(AtomicBool);

pub(crate) fn quit(app: &AppHandle) {
    save_and_end(app, |app| {
        // The app can quit before it has started completely.
        let is_reopened = app
            .try_state::<Reopened>()
            .is_some_and(|reopened| reopened.0.load(Ordering::Relaxed));
        if is_reopened {
            start_again(app);
        } else {
            app.exit(0);
        }
    });
}

/// Shows the window when the user opens the app again, with a second copy or in
/// the Dock. If the app is quitting, it starts again instead, because a hidden
/// page that has saved its drafts can't be used anymore.
pub(crate) fn reopen(app: &AppHandle) {
    let is_ending = app
        .try_state::<SavedDrafts>()
        .is_some_and(|saved| saved.0.load(Ordering::Relaxed));
    if is_ending {
        app.state::<Reopened>().0.store(true, Ordering::Relaxed);
    } else {
        shell::show(app);
    }
}

pub(crate) fn restart(app: &AppHandle) {
    save_and_end(app, start_again);
}

fn save_and_end(app: &AppHandle, end: impl FnOnce(&AppHandle) + Send + 'static) {
    #[cfg(target_os = "linux")]
    close_open_menu();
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

/// While the menu of an organization is open, `muda` waits for it in a loop of its
/// own, and Tauri handles nothing. That loop still runs what GTK has to do.
#[cfg(target_os = "linux")]
fn close_open_menu() {
    use gtk::{
        MenuShell, glib,
        prelude::{Cast, MenuShellExt},
    };

    glib::MainContext::default().invoke(|| {
        let menu = gtk::grab_get_current().and_then(|widget| widget.downcast::<MenuShell>().ok());
        if let Some(menu) = menu {
            menu.cancel();
        }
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
        thread::sleep(SAVE_TIME);
    }
}

/// Quits when the system asks the app to end, as systemd does when the user logs
/// out or the computer shuts down. Without this, the app would stop at once.
///
/// This has a thread and a runtime of its own. While a menu is open, a task can
/// wait for the main thread, and then the shared runtime may notice no signals.
#[cfg(unix)]
pub(crate) fn watch_for_termination(app: &AppHandle) {
    let app = app.clone();
    thread::spawn(move || {
        if let Err(error) = wait_for_termination() {
            log::error!("Could not watch for a request to end the app: {error}");
            return;
        }
        log::info!("The system ends the app");
        // An app that doesn't respond still has to end. This needs another thread,
        // because `quit` waits for the main thread.
        thread::spawn(|| {
            thread::sleep(MOST_QUIT_TIME);
            std::process::exit(1);
        });
        // The system could stop the installer halfway.
        updates::skip_install(&app);
        quit(&app);
    });
}

#[cfg(unix)]
fn wait_for_termination() -> io::Result<()> {
    runtime::Builder::new_current_thread()
        .enable_io()
        .build()?
        .block_on(async {
            signal(SignalKind::terminate())?.recv().await;
            Ok(())
        })
}

/// Lets the pages save when Windows asks whether the session can end, because the
/// user logs out or shuts it down. An installer that replaces the open app asks
/// the same.
///
/// Tauri can't be used for this. It has no event for the question, and it skips
/// `RunEvent::Exit` if the end arrives while it handles another event. So a hidden
/// window on its own thread waits for the question, and the app goes on until
/// Windows has an answer.
#[cfg(windows)]
pub(crate) fn watch_for_end_of_session(app: &AppHandle) {
    let app = app.clone();
    thread::spawn(move || {
        let window = WindowMain::new(WindowMainOpts {
            style: co::WS::POPUP,
            ..Default::default()
        });
        let app_to_save = app.clone();
        window.on().wm(co::WM::QUERYENDSESSION, move |_| {
            log::info!("The session of Windows ends");
            save_before_end_of_session(&app_to_save);
            // The session can end.
            Ok(1)
        });
        window.on().wm_end_session(move |end| {
            if !end.is_session_being_ended {
                log::info!("The session of Windows goes on");
                reload_after_canceled_end(&app);
            }
            Ok(())
        });
        if let Err(error) = window.run_main(Some(co::SW::HIDE)) {
            log::error!("Could not watch for the end of the session: {error}");
        }
    });
}

/// The user or another app can still stop the end of the session. So this doesn't
/// count as the time that `save_drafts` saves.
#[cfg(windows)]
fn save_before_end_of_session(app: &AppHandle) {
    let (sender, told) = mpsc::channel();
    let app_to_save = app.clone();
    let result = app.run_on_main_thread(move || {
        pages::save_drafts(&app_to_save);
        app_to_save.state::<AppState>().save();
        // Nothing waits anymore if this took too long.
        let _ = sender.send(());
    });
    if result.is_ok() && told.recv_timeout(MOST_ANSWER_TIME).is_ok() {
        thread::sleep(SAVE_TIME);
    } else {
        log::error!("Could not save drafts before the end of the session");
    }
}

/// The web app stops its work when it is told to save, because it expects that
/// its page goes away. Without this, no message would arrive or be sent.
#[cfg(windows)]
fn reload_after_canceled_end(app: &AppHandle) {
    let app_to_reload = app.clone();
    // The main thread does this after it has told the pages to save.
    if let Err(error) = app.run_on_main_thread(move || pages::reload_all(&app_to_reload)) {
        log::error!("Could not load the pages again: {error}");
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
