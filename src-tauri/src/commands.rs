//! The commands for the app's own page.
//!
//! `build.rs` lists these, so that the page of an organization can't use them.

#![expect(
    clippy::needless_pass_by_value,
    reason = "Tauri passes every argument by value"
)]

use serde_json::{Map, Value};
use tauri::{AppHandle, LogicalPosition, State, ipc::Channel};
use zulip_desktop_core::{
    FindOrganizationError, OrganizationId, ServerClient, ServerInfo, Snapshot, StateError,
    Translation, View,
};

use crate::{
    app_state::{self, AppState},
    connections, custom_css, disconnect,
    downloads::{self, DownloadsFolder},
    i18n, menu, organization_menu,
    pages::{self, PageInsets, PageLayout},
    reset, restart, save_logs, shell,
    spelling::SpellingLanguages,
    unsaved,
    updates::{self, Trigger},
};

/// Sends the state to the page now, and whenever it changes.
#[tauri::command]
pub(crate) fn subscribe(app_state: State<'_, AppState>, channel: Channel<Snapshot>) {
    app_state.subscribe(channel);
}

#[tauri::command]
pub(crate) fn activate_organization(
    app: AppHandle,
    organization_id: OrganizationId,
) -> Result<(), StateError> {
    app_state::change(&app, |state| state.activate_organization(organization_id))?;
    // It can be the one that is already open.
    pages::focus(&app);
    Ok(())
}

/// Finds the organization at an address that the user typed.
#[tauri::command]
pub(crate) async fn find_organization(
    state: State<'_, AppState>,
    client: State<'_, ServerClient>,
    address: String,
) -> Result<ServerInfo, FindOrganizationError> {
    if state.read(zulip_desktop_core::State::has_unusable_enterprise_config) {
        return Err(FindOrganizationError::UnusableEnterpriseConfig);
    }
    zulip_desktop_core::find_organization(&client, &address).await
}

/// Adds the server of an organization once more, for another login. If the user
/// got there with an invitation for that, this opens the invitation.
#[tauri::command]
pub(crate) async fn add_account(
    app: AppHandle,
    organization_id: OrganizationId,
    address: String,
) -> Result<(), StateError> {
    let account_id = app_state::change(&app, |state| {
        let account_id = state.add_account(organization_id)?;
        state.invite_to(account_id, &address);
        Ok::<_, StateError>(account_id)
    })?;
    pages::open(&app, account_id);
    Ok(())
}

/// Adds an organization that `find_organization` found, and shows it. If the
/// user got there with an invitation, this opens the invitation, also in an
/// organization that is already there but only shows its login form.
#[tauri::command]
pub(crate) async fn add_organization(
    app: AppHandle,
    info: ServerInfo,
    address: String,
) -> Result<(), StateError> {
    if pages::open_invitation(&app, &address)? {
        return Ok(());
    }
    let organization_id = app_state::change(&app, |state| {
        let organization_id = state.add_organization(info)?;
        state.invite_to(organization_id, &address);
        Ok::<_, StateError>(organization_id)
    })?;
    pages::open(&app, organization_id);
    Ok(())
}

/// Lets a screen reader say a text.
#[tauri::command]
pub(crate) fn announce(app: AppHandle, text: String) {
    shell::announce(&app, &text);
}

/// Gives the keyboard to the shell. It can need keys while a page has them.
#[tauri::command]
pub(crate) fn focus_shell(app: AppHandle) {
    shell::focus(&app);
}

/// Gives the keyboard to the page that the user sees, if there is one.
#[tauri::command]
pub(crate) fn focus_page(app: AppHandle) {
    pages::focus(&app);
}

/// The user pressed a shortcut of the menu in the shell.
#[tauri::command]
pub(crate) fn follow_menu_keys(app: AppHandle) {
    menu::follow_pressed_keys(&app);
}

#[tauri::command]
pub(crate) fn show_menu_bar(app: AppHandle) -> tauri::Result<()> {
    menu::show_hidden_bar(&app)
}

#[tauri::command]
pub(crate) fn move_organization(
    app: AppHandle,
    organization_id: OrganizationId,
    step_count: isize,
) -> Result<(), StateError> {
    organization_menu::move_by(&app, organization_id, step_count)
}

/// Removes an organization, if the user confirms that.
#[tauri::command]
pub(crate) fn disconnect_organization(app: AppHandle, organization_id: OrganizationId) {
    disconnect::ask(&app, organization_id);
}

#[tauri::command]
pub(crate) fn reload_page(app: AppHandle, organization_id: OrganizationId) {
    pages::reload(&app, organization_id);
}

#[tauri::command]
pub(crate) fn go_back(app: AppHandle, organization_id: OrganizationId) {
    pages::go_back(&app, organization_id);
}

/// Asks the server of an organization again now, or without an ID, that of
/// every organization with a problem.
#[tauri::command]
pub(crate) fn retry_connection(app: AppHandle, organization_id: Option<OrganizationId>) {
    match organization_id {
        Some(organization_id) => pages::reload(&app, organization_id),
        None => connections::check_failed(&app),
    }
}

#[tauri::command]
pub(crate) fn open_organization_menu(
    app: AppHandle,
    organization_id: OrganizationId,
    is_from_mouse: bool,
    device_pixel_ratio: f64,
    position: Option<(f64, f64)>,
) {
    let position = position.map(|(x, y)| {
        let text_scale = shell::text_scale(&app, device_pixel_ratio);
        LogicalPosition::new(x * text_scale, y * text_scale)
    });
    if let Err(error) = organization_menu::open(&app, organization_id, is_from_mouse, position) {
        log::error!("Could not open the menu of an organization: {error}");
    }
}

/// Shows the settings of an organization, which are in its web app.
#[tauri::command]
pub(crate) fn open_organization_settings(
    app: AppHandle,
    organization_id: OrganizationId,
) -> Result<(), StateError> {
    app_state::change(&app, |state| state.activate_organization(organization_id))?;
    if let Err(error) = pages::open_web_app_settings(&app, organization_id) {
        log::error!("Could not open the settings of an organization: {error}");
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn show_view(app: AppHandle, view: View) {
    app_state::change(&app, |state| state.show_view(view));
}

#[tauri::command]
pub(crate) fn change_setting(app: AppHandle, name: String, value: Value) -> Result<(), StateError> {
    unsaved::attempt(&app, move |app| {
        app_state::change(app, |state| state.change_setting(&name, value.clone()))?;
        updates::setting_changed(app, &name);
        Ok(())
    })
}

/// Changes all of these settings, or none of them.
#[tauri::command]
pub(crate) fn change_settings(
    app: AppHandle,
    values: Map<String, Value>,
) -> Result<(), StateError> {
    unsaved::attempt(&app, move |app| {
        app_state::change(app, |state| state.change_settings(&values))?;
        for name in values.keys() {
            updates::setting_changed(app, name);
        }
        Ok(())
    })
}

#[tauri::command]
pub(crate) fn retry_unsaved_change(app: AppHandle) -> Result<(), StateError> {
    unsaved::retry(&app)
}

#[tauri::command]
pub(crate) fn dismiss_unsaved_change(app: AppHandle) {
    unsaved::dismiss(&app);
}

/// Asks the user for the folder that downloads go to, and saves the answer.
#[tauri::command]
pub(crate) async fn choose_downloads_folder(app: AppHandle) -> Result<(), StateError> {
    downloads::choose_folder(&app).await
}

/// The folder that downloads go to. This can change without a change to the
/// settings, for example when the user connects a disk.
#[tauri::command]
pub(crate) async fn find_downloads_folder(app: AppHandle) -> Option<DownloadsFolder> {
    downloads::find_folder(&app)
}

/// Asks the user for a CSS file for the organizations, and saves the answer.
#[tauri::command]
pub(crate) async fn choose_custom_css_file(app: AppHandle) -> Result<(), StateError> {
    custom_css::choose_file(&app).await
}

/// Whether the user's CSS file can't be read. This can change without a change
/// to the settings.
#[tauri::command]
pub(crate) async fn is_custom_css_file_missing(app: AppHandle) -> bool {
    custom_css::is_missing(&app)
}

/// Saves a file with the logs for the user, who can send it to us. Returns
/// whether that worked.
#[tauri::command]
pub(crate) async fn save_logs(app: AppHandle) -> bool {
    save_logs::save(&app).await.is_ok()
}

/// Shows the file that `save_logs` saved last.
#[tauri::command]
pub(crate) fn show_saved_logs(app: AppHandle) {
    save_logs::show(&app);
}

/// Asks the user, and then deletes everything that the app saved.
#[tauri::command]
pub(crate) fn reset_app(app: AppHandle) {
    reset::ask(&app);
}

/// The text of the page, in the language of the user. This changes only with
/// the setting for the language.
#[tauri::command]
pub(crate) fn get_translation(app: AppHandle) -> Translation {
    i18n::translation(&app)
}

/// The languages for the setting.
#[tauri::command]
pub(crate) fn list_languages() -> Vec<&'static str> {
    Translation::locales()
}

#[tauri::command]
pub(crate) fn list_spelling_languages(app: AppHandle) -> SpellingLanguages {
    SpellingLanguages::new(&app)
}

/// Some settings take effect only when the app starts.
#[tauri::command]
pub(crate) fn restart(app: AppHandle) {
    restart::restart(&app);
}

/// Places the page of the active organization in the window, or hides it.
#[tauri::command]
pub(crate) fn place_page(
    app: AppHandle,
    layout: State<'_, PageLayout>,
    insets: Option<PageInsets>,
    device_pixel_ratio: f64,
) {
    let text_scale = shell::text_scale(&app, device_pixel_ratio);
    layout.set(insets.map(|insets| insets.scaled(text_scale)));
    pages::lay_out(&app);
}

#[tauri::command]
pub(crate) async fn check_for_updates(app: AppHandle) {
    // The state has the result.
    let _ = updates::check(&app, Trigger::User).await;
}

/// Downloads the update that was found, when the user decides about that.
#[tauri::command]
pub(crate) async fn download_update(app: AppHandle) {
    updates::download_for_user(&app).await;
}

#[tauri::command]
pub(crate) fn restart_to_update(app: AppHandle) {
    updates::restart(&app);
}
