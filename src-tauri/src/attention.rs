//! Asks the user to look at the app when a message arrives.

use tauri::{AppHandle, Manager, UserAttentionType};

use crate::{app_state::AppState, shell};

/// Flashes the button in the taskbar of Windows, unless the user is in the app.
///
/// The other systems have nothing like it that the user can turn off here.
pub(crate) fn ask(app: &AppHandle) {
    let is_wanted = app
        .state::<AppState>()
        .read(|state| state.settings().settings.may_flash_taskbar());
    if !cfg!(windows) || !is_wanted {
        return;
    }
    // This does nothing while the window has the focus.
    if let Some(window) = shell::window(app)
        && let Err(error) = window.request_user_attention(Some(UserAttentionType::Informational))
    {
        log::error!("Could not flash the button in the taskbar: {error}");
    }
}
