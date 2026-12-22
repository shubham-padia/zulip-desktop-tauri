//! Changes that the user made and that could not be saved.

use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Manager};
use zulip_desktop_core::StateError;

use crate::app_state::{self, lock};

type Change = Arc<dyn Fn(&AppHandle) -> Result<(), StateError> + Send + Sync>;

/// The last change that could not be saved, to try it again.
#[derive(Default)]
pub(crate) struct UnsavedChange(Mutex<Option<Change>>);

/// Makes a change that the user asked for. If it can't be saved, the shell says
/// so and lets the user try again.
pub(crate) fn attempt(
    app: &AppHandle,
    change: impl Fn(&AppHandle) -> Result<(), StateError> + Send + Sync + 'static,
) -> Result<(), StateError> {
    run(app, Arc::new(change))
}

/// Makes the last change that could not be saved again.
pub(crate) fn retry(app: &AppHandle) -> Result<(), StateError> {
    let change = lock(&app.state::<UnsavedChange>().0).take();
    let result = change.map_or(Ok(()), |change| run(app, change));
    // After any other error, trying again would not help. The organization can
    // be gone, for example.
    if !matches!(result, Err(StateError::NotSaved(_))) {
        app_state::change(app, |state| state.show_save_error(None));
    }
    result
}

pub(crate) fn dismiss(app: &AppHandle) {
    lock(&app.state::<UnsavedChange>().0).take();
    app_state::change(app, |state| state.show_save_error(None));
}

fn run(app: &AppHandle, change: Change) -> Result<(), StateError> {
    let result = change(app);
    if let Err(StateError::NotSaved(error)) = &result {
        *lock(&app.state::<UnsavedChange>().0) = Some(change);
        app_state::change(app, |state| state.show_save_error(Some(error.clone())));
    }
    result
}
