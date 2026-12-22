//! Tells the pages of organizations whether to play the sounds that announce
//! new messages.

use std::sync::Mutex;

use tauri::{AppHandle, Manager};

use crate::{
    app_state::{AppState, lock},
    bridge::{PageConnections, PageMessage},
};

/// Whether the sounds are muted, as the pages know it.
#[derive(Default)]
pub(crate) struct Sounds(Mutex<Option<bool>>);

/// What a page has to know when it opens.
pub(crate) fn message(app: &AppHandle) -> PageMessage {
    PageMessage::Sounds {
        are_muted: are_muted(app),
    }
}

/// Follows the settings in every page.
///
/// On the main thread, the pages hear about the last change last. Another thread
/// would have to wait for it here, because sending asks the web views.
pub(crate) fn update(app: &AppHandle) {
    let update = {
        let app = app.clone();
        move || {
            let are_muted = are_muted(&app);
            let previous = lock(&app.state::<Sounds>().0).replace(are_muted);
            if previous != Some(are_muted) {
                app.state::<PageConnections>()
                    .send_to_all(&app, PageMessage::Sounds { are_muted });
            }
        }
    };
    if let Err(error) = app.run_on_main_thread(update) {
        log::error!("Could not update the sounds: {error}");
    }
}

fn are_muted(app: &AppHandle) -> bool {
    app.state::<AppState>()
        .read(|state| state.settings().settings.is_muted())
}
