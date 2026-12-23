//! Tells the user what went wrong when the app started.

use std::{error::Error, path::Path};

use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
use zulip_desktop_core::State;

use crate::{
    app_state::AppState,
    dialogs,
    i18n::{tr, tr_with},
};

/// Explains what the app could not read, although it can go on.
pub(crate) fn explain(app: &AppHandle) {
    if app
        .state::<AppState>()
        .read(State::has_unusable_enterprise_config)
    {
        explain_enterprise_config(app);
    }
    explain_incomplete_import(app);
    explain_missing_organizations(app);
    explain_damaged_settings(app);
    explain_restored_settings(app);
}

/// Only an administrator can repair the file, so the user has to ask for that.
fn explain_enterprise_config(app: &AppHandle) {
    let title = tr("Error loading global_config");
    let text = tr(
        "We encountered an error while reading global_config.json, please make sure the file \
         contains valid JSON and valid values. Zulip won't connect to any server until this is \
         fixed.",
    );
    dialogs::report(app, title, text);
}

fn explain_incomplete_import(app: &AppHandle) {
    let Some(folder) = shown_folder(app, State::unimported_organizations_folder) else {
        return;
    };
    let title = tr("Some of your organizations are missing");
    let text = tr_with(
        "Zulip couldn't import everything from its previous version. You can add the missing \
         organizations again. The old list is still in {directory}.",
        &[("directory", &folder)],
    );
    dialogs::report(app, title, text);
}

fn explain_missing_organizations(app: &AppHandle) {
    let Some(folder) = shown_folder(app, State::damaged_organizations_folder) else {
        return;
    };
    let title = tr("Some of your organizations are missing");
    let text = tr_with(
        "The list of your organizations is damaged. You may have to add your previous \
         organizations again. The damaged list is still in {directory}.",
        &[("directory", &folder)],
    );
    dialogs::report(app, title, text);
}

/// Without this, the app could go around the user's proxy, and they would not
/// know.
fn explain_damaged_settings(app: &AppHandle) {
    let Some(folder) = shown_folder(app, State::damaged_settings_folder) else {
        return;
    };
    let title = tr("Some of your settings are lost");
    let text = tr_with(
        "Your settings are damaged, so Zulip uses the default for those that it can't read. \
         Check them, above all the proxy. The damaged settings are still in {directory}.",
        &[("directory", &folder)],
    );
    dialogs::report(app, title, text);
}

fn explain_restored_settings(app: &AppHandle) {
    let Some(folder) = shown_folder(app, State::restored_settings_folder) else {
        return;
    };
    let title = tr("Check your settings");
    let text = tr_with(
        "Your settings are damaged, so Zulip uses the last ones that it saved. Check them, above \
         all the proxy. The damaged settings are still in {directory}.",
        &[("directory", &folder)],
    );
    dialogs::report(app, title, text);
}

fn shown_folder(app: &AppHandle, folder: impl FnOnce(&State) -> Option<&Path>) -> Option<String> {
    app.state::<AppState>()
        .read(|state| folder(state).map(|folder| folder.display().to_string()))
}

/// Tells the user why the app can't start. Going on could replace files that
/// can still be repaired.
pub(crate) fn stop(app: &AppHandle, error: &dyn Error) {
    log::error!("{error}");
    let app_to_exit = app.clone();
    app.dialog()
        .message(failure_text(error))
        .kind(MessageDialogKind::Error)
        .show(move |_| app_to_exit.exit(1));
}

pub(crate) fn failure_text(error: &dyn Error) -> String {
    tr_with(
        "Zulip can't start: {error}.",
        &[("error", &error.to_string())],
    )
}
