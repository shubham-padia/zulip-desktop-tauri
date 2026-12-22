//! The Zulip desktop app.

// Without this, Windows opens a console beside the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod arguments;
mod shell;

use std::{env, error::Error};

use crate::arguments::Arguments;

fn main() -> Result<(), Box<dyn Error>> {
    // `env::args` panics if an argument isn't valid Unicode.
    let arguments = env::args_os().map(|argument| argument.to_string_lossy().into_owned());
    let arguments = Arguments::parse(arguments)?;
    let is_hidden = arguments.is_hidden;
    let mut context = tauri::generate_context!();
    let config = context.config_mut();
    config.identifier = arguments.identifier(&config.identifier);

    let builder = tauri::Builder::default().setup(move |app| {
        shell::open(app, !is_hidden)?;
        Ok(())
    });
    #[cfg(target_os = "macos")]
    let builder = builder.activate_ignoring_other_apps(!is_hidden);
    builder.run(context)?;
    Ok(())
}
