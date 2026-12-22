//! Tells the user about updates outside of the app's own page.

use std::future;

use tauri::{AppHandle, Manager, async_runtime};
use zulip_desktop_core::Announcement;

use crate::{
    app_state::AppState,
    i18n::{tr, tr_with},
    installation,
    notifications::{self, Notification, Topic},
    updates,
};

/// Tells the user what a scheduled check found, once for each version.
pub(crate) fn announce(app: &AppHandle) {
    if let Some((Announcement::Package, version)) = find_announcement(app)
        && may_notify(app)
        && is_new(app, &version)
    {
        show_notification(app, &version);
    }
}

fn find_announcement(app: &AppHandle) -> Option<(Announcement, String)> {
    let status = updates::status(app);
    let failed_version = updates::failed_version(app);
    let announcement = status.announcement(installation::find(app), failed_version.as_deref())?;
    Some((announcement, status.version()?.to_owned()))
}

/// Returns whether the user hears about a version for the first time.
fn is_new(app: &AppHandle, version: &str) -> bool {
    updates::change_history(app, |history| history.announce(version))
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
    app.state::<AppState>()
        .read(|state| state.settings().settings.may_notify())
}
