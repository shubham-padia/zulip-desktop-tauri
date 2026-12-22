//! The Zulip desktop app.

// Without this, Windows opens a console beside the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod shell;

use std::env;

/// Starts the app without showing its window. This is for starting at login,
/// and for tests that must not interrupt whoever uses the computer.
const HIDDEN_ARGUMENT: &str = "--hidden";

fn main() -> tauri::Result<()> {
    let is_hidden = env::args().any(|argument| argument == HIDDEN_ARGUMENT);

    let builder = tauri::Builder::default().setup(move |app| {
        shell::open(app, !is_hidden)?;
        Ok(())
    });
    #[cfg(target_os = "macos")]
    let builder = builder.activate_ignoring_other_apps(!is_hidden);
    builder.run(tauri::generate_context!())
}
