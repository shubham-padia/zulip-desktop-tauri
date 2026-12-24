//! Tells the user about updates outside of the app's own page.

use std::{
    future,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use tauri::{AppHandle, Manager, WindowEvent, async_runtime};
use tauri_plugin_dialog::{MessageDialogButtons, MessageDialogResult};
use tokio::sync::oneshot;
use zulip_desktop_core::{Announcement, Installation, UpdateStatus};

use crate::{
    app_state::{AppState, lock},
    confirm::{self, Question},
    dialogs,
    i18n::{tr, tr_with},
    installation,
    notifications::{self, Notification, Topic},
    shell,
    updates::{self, Trigger},
};

#[derive(Default)]
pub(crate) struct Announcements {
    /// The last version that the user was told to be ready.
    ready: Mutex<Option<String>>,
    /// Whether the user knows about a download, and so has to hear how it ends.
    is_download_awaited: AtomicBool,
    /// Whether something waits for the user to come back to the window.
    is_waiting: AtomicBool,
    /// Whether the user looks at a dialog about updates, or waits for one.
    is_busy: AtomicBool,
}

/// Who makes a dialog appear.
#[derive(Clone, Copy)]
enum Origin {
    /// The user may be typing, so Enter must not agree.
    App,
    User,
}

/// Gets ready to tell the user about updates.
pub(crate) fn start(app: &AppHandle) {
    app.manage(Announcements::default());
    // The last try to install an update may have failed, and there may be no
    // check that would tell the user.
    announce(app);
    let Some(window) = shell::window(app) else {
        return;
    };
    let app = app.clone();
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Focused(true)) {
            announce_waiting(&app);
        }
    });
}

/// Tells the user what a scheduled check found, once for each version.
///
/// Someone who never quits the app would not get an update otherwise. A dialog
/// waits until the user comes back to the window, because it would interrupt
/// what they do in it. It only doesn't wait if they expect it.
pub(crate) fn announce(app: &AppHandle) {
    match find_announcement(app) {
        Some((Announcement::Package, version)) => {
            if may_notify(app) && is_new(app, &version) {
                show_notification(app, &version);
            }
        }
        Some(_) => {
            app.state::<Announcements>()
                .is_waiting
                .store(true, Ordering::Relaxed);
            if is_download_awaited(app) && shell::has_focus(app) {
                announce_waiting(app);
            }
        }
        None => {}
    }
}

fn find_announcement(app: &AppHandle) -> Option<(Announcement, String)> {
    let status = updates::status(app);
    let failed_version = updates::failed_version(app);
    let announcement = status.announcement(
        installation::find(app),
        failed_version.as_deref(),
        is_download_awaited(app),
    )?;
    let version = status.version().map(ToOwned::to_owned).or(failed_version)?;
    Some((announcement, version))
}

/// Returns whether the user hears about a version for the first time.
fn is_new(app: &AppHandle, version: &str) -> bool {
    updates::change_history(app, |history| history.announce(version))
}

fn announce_waiting(app: &AppHandle) {
    let announcements = app.state::<Announcements>();
    if !announcements.is_waiting.load(Ordering::Relaxed)
        || announcements.is_busy.swap(true, Ordering::Relaxed)
    {
        return;
    }
    announcements.is_waiting.store(false, Ordering::Relaxed);
    let app = app.clone();
    async_runtime::spawn(async move {
        match find_announcement(&app) {
            // An update that is ready but not installed is still worth a
            // question when the app runs again.
            Some((Announcement::Ready, version)) => {
                if lock(&app.state::<Announcements>().ready).as_ref() != Some(&version) {
                    show_ready(&app, version, Origin::App).await;
                }
            }
            Some((Announcement::DownloadFailed { is_offline }, version)) => {
                explain_failed_download(&app, &version, is_offline, Origin::App).await;
            }
            Some((Announcement::Available, version)) if is_new(&app, &version) => {
                offer_version(&app, &version, Origin::App).await;
            }
            Some((Announcement::InstallFailed, version)) if is_new(&app, &version) => {
                explain_failed_install(&app, &version, Origin::App).await;
            }
            _ => {}
        }
        finish(&app);
    });
}

fn finish(app: &AppHandle) {
    app.state::<Announcements>()
        .is_busy
        .store(false, Ordering::Relaxed);
}

fn is_download_awaited(app: &AppHandle) -> bool {
    app.state::<Announcements>()
        .is_download_awaited
        .load(Ordering::Relaxed)
}

fn set_download_awaited(app: &AppHandle, is_awaited: bool) {
    app.state::<Announcements>()
        .is_download_awaited
        .store(is_awaited, Ordering::Relaxed);
}

/// Checks for updates because the user chose that in the menu, and shows the
/// result.
pub(crate) fn check_from_menu(app: &AppHandle) {
    let is_busy = &app.state::<Announcements>().is_busy;
    // A second click must not lead to a second dialog.
    if is_busy.swap(true, Ordering::Relaxed) {
        return;
    }
    let app = app.clone();
    async_runtime::spawn(async move {
        // A check would wait for the download.
        if !matches!(updates::status(&app), UpdateStatus::Downloading { .. }) {
            // The state has the result.
            let _ = updates::check(&app, Trigger::User).await;
        }
        show_result(&app).await;
        finish(&app);
        // The download may have ended before the user heard about it.
        if is_download_awaited(&app) {
            announce(&app);
        }
    });
}

async fn show_result(app: &AppHandle) {
    match updates::status(app) {
        UpdateStatus::Ready { version } => show_ready(app, version, Origin::User).await,
        UpdateStatus::UpToDate => {
            show_message(app, tr("Zulip is up to date."), your_version(app));
        }
        UpdateStatus::Failed { is_offline } => {
            let title = tr("Couldn't check for updates.");
            explain_failure(app, title, is_offline, Origin::User).await;
        }
        UpdateStatus::DownloadFailed {
            version,
            is_offline,
        } => {
            explain_failed_download(app, &version, is_offline, Origin::User).await;
        }
        UpdateStatus::Available { version } => {
            if installation::find(app) == Installation::PackageManager {
                explain_package(app, &version);
            } else if updates::failed_version(app).as_ref() == Some(&version) {
                explain_failed_install(app, &version, Origin::User).await;
            } else {
                offer_version(app, &version, Origin::User).await;
            }
        }
        UpdateStatus::Downloading { version } => {
            set_download_awaited(app, true);
            show_message(
                app,
                tr_with("Downloading Zulip {version}…", &[("version", &version)]),
                tr("You can go on using Zulip. It tells you when the new version is ready."),
            );
        }
        UpdateStatus::Unavailable | UpdateStatus::Idle | UpdateStatus::Checking => {}
    }
}

async fn show_ready(app: &AppHandle, version: String, origin: Origin) {
    set_download_awaited(app, false);
    *lock(&app.state::<Announcements>().ready) = Some(version.clone());
    if !installation::has_enough_space() {
        explain_full_disk(app);
        return;
    }
    let (text, refuse) = if installation::find(app) == Installation::WithPermission {
        let text = tr_with(
            "To install version {version}, your computer asks for permission.",
            &[("version", &version)],
        );
        (text, tr("Not now"))
    } else {
        let text = tr_with(
            "Version {version} installs when Zulip restarts.",
            &[("version", &version)],
        );
        (text, tr("Install later"))
    };
    let question = question(
        tr("A new version of Zulip is ready."),
        text,
        tr("Install and relaunch"),
        refuse,
    );
    if ask(app, question, origin).await {
        updates::restart(app);
    }
}

/// Offers a version that the app doesn't download by itself.
async fn offer_version(app: &AppHandle, version: &str, origin: Origin) {
    let title = tr_with("Zulip {version} is available.", &[("version", version)]);
    if installation::find(app) == Installation::Manual {
        offer_website(app, title, get_latest(), origin).await;
        return;
    }
    let question = question(title, your_version(app), tr("Download"), tr("Not now"));
    if ask(app, question, origin).await {
        let app = app.clone();
        // This can take long, and the user can check for updates in the
        // meantime.
        async_runtime::spawn(async move {
            set_download_awaited(&app, true);
            updates::download_for_user(&app).await;
            announce(&app);
        });
    }
}

async fn explain_failed_install(app: &AppHandle, version: &str, origin: Origin) {
    let title = tr_with("Couldn't install Zulip {version}.", &[("version", version)]);
    offer_website(app, title, get_latest(), origin).await;
}

/// Tells the user why the update that was downloaded can't be installed.
pub(crate) fn explain_full_disk(app: &AppHandle) {
    let status = updates::status(app);
    let version = status.version().unwrap_or_default();
    show_message(
        app,
        tr_with("Couldn't install Zulip {version}.", &[("version", version)]),
        tr("There isn't enough space on your disk. Make room, then try again."),
    );
}

async fn explain_failed_download(app: &AppHandle, version: &str, is_offline: bool, origin: Origin) {
    set_download_awaited(app, false);
    explain_failure(
        app,
        tr_with(
            "Couldn't download Zulip {version}.",
            &[("version", version)],
        ),
        is_offline,
        origin,
    )
    .await;
}

async fn explain_failure(app: &AppHandle, title: String, is_offline: bool, origin: Origin) {
    let text = if is_offline {
        tr("Check your internet connection, then try again.")
    } else {
        get_latest()
    };
    offer_website(app, title, text, origin).await;
}

async fn offer_website(app: &AppHandle, title: String, text: String, origin: Origin) {
    let question = question(title, text, tr("Download from website"), tr("Cancel"));
    if ask(app, question, origin).await {
        updates::open_download_page();
    }
}

fn explain_package(app: &AppHandle, version: &str) {
    show_message(
        app,
        tr_with("Zulip {version} is available.", &[("version", version)]),
        tr("Update it with your package manager."),
    );
}

fn get_latest() -> String {
    tr("You can download the latest version from the website.")
}

fn your_version(app: &AppHandle) -> String {
    let version = app.package_info().version.to_string();
    tr_with("You have version {version}.", &[("version", &version)])
}

const fn question(title: String, text: String, agree: String, refuse: String) -> Question {
    Question {
        title,
        text,
        agree,
        refuse,
        is_warning: false,
    }
}

/// Returns whether the user agreed.
async fn ask(app: &AppHandle, question: Question, origin: Origin) -> bool {
    let (sender, answer) = oneshot::channel();
    match origin {
        Origin::App => confirm::ask(app, question, move || {
            // The other end waits until this is sent.
            let _ = sender.send(());
        }),
        Origin::User => {
            let agree = MessageDialogResult::Custom(question.agree.clone());
            dialogs::message(app, question.title, question.text)
                .buttons(MessageDialogButtons::OkCancelCustom(
                    question.agree,
                    question.refuse,
                ))
                .show_with_result(move |result| {
                    if result == agree {
                        let _ = sender.send(());
                    }
                });
        }
    }
    // If the user refuses, the sender is dropped.
    answer.await.is_ok()
}

fn show_message(app: &AppHandle, title: String, text: String) {
    dialogs::message(app, title, text).show(|_| {});
}

fn show_notification(app: &AppHandle, version: &str) {
    let app = app.clone();
    let notification = Notification {
        title: tr("Zulip update"),
        body: tr_with(
            "Version {version} is available. Update it with your package manager.",
            &[("version", version)],
        ),
        topic: Topic::Update,
        picture: None,
    };
    async_runtime::spawn(async move {
        notifications::show(&app, notification, future::pending()).await;
    });
}

fn may_notify(app: &AppHandle) -> bool {
    app.state::<AppState>().settings().may_notify()
}
