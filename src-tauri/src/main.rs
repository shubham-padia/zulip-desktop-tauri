//! The Zulip desktop app.

// Without this, Windows opens a console beside the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod arguments;
mod shell;

use std::{env, error::Error};

use log::LevelFilter;
use tauri::plugin::TauriPlugin;
use tauri_plugin_log::RotationStrategy;

use crate::arguments::Arguments;

fn main() -> Result<(), Box<dyn Error>> {
    // `env::args` panics if an argument isn't valid Unicode.
    let arguments = env::args_os().map(|argument| argument.to_string_lossy().into_owned());
    let arguments = Arguments::parse(arguments)?;
    let is_hidden = arguments.is_hidden;
    let mut context = tauri::generate_context!();
    let config = context.config_mut();
    config.identifier = arguments.identifier(&config.identifier);

    let builder = tauri::Builder::default()
        // This has to come first, so that a second copy stops before it does
        // anything else.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Err(error) = shell::show(app) {
                log::error!("Could not show the window: {error}");
            }
        }))
        .plugin(log_plugin())
        .setup(move |app| {
            shell::open(app, !is_hidden)?;
            Ok(())
        });
    #[cfg(target_os = "macos")]
    let builder = builder.activate_ignoring_other_apps(!is_hidden);
    builder.run(context)?;
    Ok(())
}

fn log_plugin() -> TauriPlugin<tauri::Wry> {
    tauri_plugin_log::Builder::new()
        .level(LevelFilter::Info)
        .max_file_size(1_000_000)
        .rotation_strategy(RotationStrategy::KeepSome(3))
        .build()
}
