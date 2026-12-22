//! The text that the app itself copies.

use std::sync::Mutex;

use arboard::{Clipboard, Error};
use tauri::{AppHandle, Manager};

use crate::app_state::lock;

/// On Linux, a copied text is gone when this is dropped.
#[derive(Default)]
pub(crate) struct AppClipboard(Mutex<Option<Clipboard>>);

pub(crate) fn copy(app: &AppHandle, text: String) -> Result<(), Error> {
    let mut clipboard = Clipboard::new()?;
    clipboard.set_text(text)?;
    *lock(&app.state::<AppClipboard>().0) = Some(clipboard);
    Ok(())
}
