//! Lets the user start again as if the app were new.

use std::{error::Error, thread, time::Duration};

use tauri::{AppHandle, Manager, async_runtime};
use zulip_desktop_core::{Reset, ResetError, State};

use crate::{
    app_state::AppState,
    confirm::{self, Question},
    dialogs,
    i18n::{tr, tr_with},
    restart, start_at_login,
};

/// The web views of the app that just ended can still use their files for a
/// moment, above all on Windows.
const PAUSE: Duration = Duration::from_millis(500);

/// Resets the app if the user agrees.
pub(crate) fn ask(app: &AppHandle) {
    let question = Question {
        title: tr("Reset the app?"),
        text: if app.state::<AppState>().read(State::is_managed) {
            tr(
                "This logs you out of every organization and removes all app settings from this \
                 computer. You can't undo it. Your administrator's organizations and \
                 settings will come back.",
            )
        } else {
            tr(
                "This logs you out of every organization and removes all app settings from this \
                 computer. You can't undo it.",
            )
        },
        agree: tr("Reset app"),
        refuse: tr("Cancel"),
        is_warning: true,
    };
    let app_to_reset = app.clone();
    confirm::ask(app, question, move || {
        if let Err(error) = request(&app_to_reset) {
            explain_failure(&app_to_reset, error.as_ref());
        }
    });
}

/// Without this, the user would believe that their data is gone.
pub(crate) fn explain_failure(app: &AppHandle, error: &(dyn Error + 'static)) {
    log::error!("Could not reset the app: {error}");
    let message = if let Some(ResetError::Incomplete(_)) = error.downcast_ref() {
        tr("Zulip was reset, but it could not delete some files on this computer.")
    } else {
        tr_with(
            "Could not reset the app: {error}.",
            &[("error", &error.to_string())],
        )
    };
    let app = app.clone();
    async_runtime::spawn(async move { dialogs::show_error(&app, &message).await });
}

fn request(app: &AppHandle) -> Result<(), Box<dyn Error>> {
    let organization_ids = app.state::<AppState>().read(|state| {
        let mut organization_ids = state.organizations().ids();
        // The data of these may still be there too.
        organization_ids.extend(state.removed_organization_ids());
        organization_ids
    });
    Reset::new(&app.path().app_config_dir()?).request(&organization_ids)?;
    // The system has this one, not the app.
    if let Err(error) = start_at_login::turn_off(app) {
        log::error!("Could not turn off starting at login: {error}");
    }
    restart::restart(app);
    Ok(())
}

/// Deletes everything if the user asked for that before the app started again.
pub(crate) fn finish(app: &AppHandle) -> Result<(), Box<dyn Error>> {
    let path = app.path();
    let config = path.app_config_dir()?;
    let folders = [
        config.clone(),
        path.app_data_dir()?,
        path.app_local_data_dir()?,
        path.app_cache_dir()?,
    ];
    // The app already writes to the log, which can also tell what was wrong.
    Reset::new(&config).finish(&folders, &path.app_log_dir()?, || thread::sleep(PAUSE))?;
    Ok(())
}
