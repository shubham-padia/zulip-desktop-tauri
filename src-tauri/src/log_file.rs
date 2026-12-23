//! Writes what the app does to a file, for the user to send if it has a problem.

use log::LevelFilter;
use tauri::{
    Wry,
    plugin::{self, TauriPlugin},
};
use tauri_plugin_log::{RotationStrategy, Target, TargetKind, attach_logger};

/// The app can start without a log file, for example if it may not write to the
/// folder. The plugin alone would stop it.
pub(crate) fn plugin() -> TauriPlugin<Wry> {
    let builder = || {
        tauri_plugin_log::Builder::new()
            .level(LevelFilter::Info)
            .max_file_size(1_000_000)
            .rotation_strategy(RotationStrategy::KeepSome(3))
    };
    plugin::Builder::new("log-file")
        .setup(move |app, _| {
            let (result, problem) = match builder().split(app) {
                Ok(logger) => (logger, None),
                Err(error) => {
                    let only_stdout = [Target::new(TargetKind::Stdout)];
                    (builder().targets(only_stdout).split(app)?, Some(error))
                }
            };
            let (_, level, logger) = result;
            attach_logger(level, logger)?;
            if let Some(error) = problem {
                log::error!("Could not open the log file: {error}");
            }
            Ok(())
        })
        .build()
}
