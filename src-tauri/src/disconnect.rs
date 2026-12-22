//! Asks before an organization is removed.

use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;
use zulip_desktop_core::{OrganizationId, isolate};

use crate::{
    app_state::AppState,
    confirm::{self, Question},
    i18n::{tr, tr_with},
    pages, shell, unsaved,
};

/// Asks the user whether to remove an organization, and does it if they agree.
pub(crate) fn ask(app: &AppHandle, organization_id: OrganizationId) {
    let organization = app.state::<AppState>().read(|state| {
        let organization = state.organizations().get(organization_id)?;
        Some((
            organization.name.clone(),
            state.is_preset(&organization.url),
        ))
    });
    match organization {
        Some((name, false)) => confirm(app, organization_id, &name),
        Some((name, true)) => refuse(app, &name),
        None => {}
    }
}

fn confirm(app: &AppHandle, organization_id: OrganizationId, name: &str) {
    let question = Question {
        title: tr_with("Disconnect {name}?", &[("name", &isolate(name))]),
        text: tr(
            "You'll be logged out on this computer, and any unsent drafts here will be lost. You \
             can add it again later.",
        ),
        agree: tr("Disconnect"),
    };
    let app_to_change = app.clone();
    confirm::ask(app, question, move || {
        disconnect(&app_to_change, organization_id);
    });
}

fn disconnect(app: &AppHandle, organization_id: OrganizationId) {
    let result = unsaved::attempt(app, move |app| pages::remove(app, organization_id));
    if let Err(error) = result {
        log::error!("Could not disconnect an organization: {error}");
    }
}

fn refuse(app: &AppHandle, name: &str) {
    let dialog = app
        .dialog()
        .message(tr(
            "Your administrator added it. Contact them to have it removed.",
        ))
        .title(tr_with(
            "{name} can't be disconnected.",
            &[("name", &isolate(name))],
        ));
    let dialog = match shell::window(app) {
        Some(window) => dialog.parent(&window),
        None => dialog,
    };
    dialog.show(|_| {});
}
