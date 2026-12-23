//! Deletes what the web view of a removed organization has saved.

#[cfg(target_os = "linux")]
use std::{io::ErrorKind, path::PathBuf};
use std::{
    sync::{Arc, Once},
    time::Duration,
};

use tauri::{AppHandle, Manager, async_runtime};
use tokio::time;
use zulip_desktop_core::OrganizationId;

use crate::{
    app_state::{self, AppState},
    dialogs,
    i18n::tr,
};

/// Deletes what is left of organizations if the app stopped too early.
pub(crate) fn delete_removed_profiles(app: &AppHandle) {
    let organization_ids = app
        .state::<AppState>()
        .read(|state| state.removed_organization_ids().to_vec());
    let explanation = Arc::default();
    for organization_id in organization_ids {
        delete_profile(app, organization_id, Arc::clone(&explanation));
    }
}

/// Whether the user knows that something is left.
pub(super) struct Explanation(Once);

impl Default for Explanation {
    fn default() -> Self {
        Self(Once::new())
    }
}

/// One dialog is enough for all that have the same `explanation`.
pub(super) fn delete_profile(
    app: &AppHandle,
    organization_id: OrganizationId,
    explanation: Arc<Explanation>,
) {
    let app = app.clone();
    async_runtime::spawn(async move {
        // The system still uses the profile for a moment after the page closes.
        let mut result = Ok(());
        for _ in 0..10 {
            time::sleep(Duration::from_secs(1)).await;
            result = remove_profile(&app, organization_id).await;
            if result.is_ok() {
                app_state::change(&app, |state| state.browsing_data_deleted(organization_id));
                return;
            }
        }
        if let Err(error) = result {
            log::error!("Could not delete the profile of an organization: {error}");
            explanation.0.call_once(|| explain_undeleted_login(&app));
        }
    });
}

/// Without this, the user would believe that they are logged out. Someone else
/// can use the computer after them.
fn explain_undeleted_login(app: &AppHandle) {
    let title = tr("Zulip couldn't delete everything");
    let text = tr(
        "Some logins may still be on this computer. Zulip will try again the next time it starts.",
    );
    dialogs::report(app, title, text);
}

#[cfg(not(target_os = "linux"))]
async fn remove_profile(app: &AppHandle, organization_id: OrganizationId) -> tauri::Result<()> {
    app.remove_profile(*organization_id.as_bytes()).await
}

#[cfg(target_os = "linux")]
async fn remove_profile(app: &AppHandle, organization_id: OrganizationId) -> tauri::Result<()> {
    match tokio::fs::remove_dir_all(data_folder(app, organization_id)?).await {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

/// WebKitGTK has no profiles, only folders.
#[cfg(target_os = "linux")]
pub(super) fn data_folder(
    app: &AppHandle,
    organization_id: OrganizationId,
) -> tauri::Result<PathBuf> {
    Ok(app
        .path()
        .app_local_data_dir()?
        .join("organizations")
        .join(organization_id.to_string()))
}
