//! Writes what the app does to a file, for the user to send if it has a problem.

use std::panic::{self, AssertUnwindSafe};

use log::{LevelFilter, Log, Metadata, Record};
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
            attach_logger(level, Box::new(LossyLogger(logger)))?;
            if let Some(error) = problem {
                log::error!("Could not open the log file: {error}");
            }
            Ok(())
        })
        .build()
}

/// Loses a message that it can't write.
///
/// The logger of the plugin then writes to the standard error output, and panics
/// if that fails too. On many Linux desktops, that is a file on the same disk, so
/// a full disk would end the app.
struct LossyLogger(Box<dyn Log>);

impl Log for LossyLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        self.0.enabled(metadata)
    }

    fn log(&self, record: &Record<'_>) {
        // There is nowhere left to report this.
        let _ = panic::catch_unwind(AssertUnwindSafe(|| self.0.log(record)));
    }

    fn flush(&self) {
        self.0.flush();
    }
}
