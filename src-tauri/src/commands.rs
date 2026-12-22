//! The commands for the app's own page.
//!
//! `build.rs` lists these, so that the page of an organization can't use them.

#![expect(
    clippy::needless_pass_by_value,
    reason = "Tauri passes every argument by value"
)]

use serde_json::Value;
use tauri::{State, ipc::Channel};
use zulip_desktop_core::{OrganizationId, Snapshot, StateError};

use crate::app_state::AppState;

/// Sends the state to the page now, and whenever it changes.
#[tauri::command]
pub(crate) fn subscribe(app_state: State<'_, AppState>, channel: Channel<Snapshot>) {
    app_state.subscribe(channel);
}

#[tauri::command]
pub(crate) fn activate_organization(
    app_state: State<'_, AppState>,
    organization_id: OrganizationId,
) -> Result<(), StateError> {
    app_state.change(|state| state.activate_organization(organization_id))
}

#[tauri::command]
pub(crate) fn change_setting(
    app_state: State<'_, AppState>,
    name: &str,
    value: Value,
) -> Result<(), StateError> {
    app_state.change(|state| state.change_setting(name, value))
}
