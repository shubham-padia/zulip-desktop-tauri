//! Explains why the app has to close, on Linux.
//!
//! `WebKitGTK` ends the whole app if it can't go on, for example if the sandbox
//! can't start the process of a page. It says why only in the error output, which
//! nobody sees who starts the app from a menu.

use std::{
    env,
    os::unix::process::CommandExt,
    process::{self, Command},
};

use gtk::{
    ButtonsType, DialogFlags, MessageDialog, MessageType, Window,
    glib::{self, LogField, LogLevel},
    prelude::{DialogExt, GtkWindowExt},
};

use crate::{i18n::tr_with, sandbox};

/// Has the error if the app was only started to explain it.
const VARIABLE: &str = "ZULIP_FATAL_ERROR";

/// Writes fatal errors to the log of the app, and explains them to the user.
///
/// The process ends right after such an error, and can't show anything anymore.
/// So the app takes its place, without the libraries that failed.
pub(crate) fn watch() {
    // A handler for messages would not get those of `WebKitGTK`.
    glib::log_set_writer_func(|level, fields| {
        let output = glib::log_writer_default(level, fields);
        // GLib ends the process after every error of this level.
        if level == LogLevel::Error {
            let message = fields
                .iter()
                .find(|field| field.key() == "MESSAGE")
                .and_then(LogField::value_str)
                .unwrap_or_default();
            start_to_explain(message);
        }
        output
    });
}

/// Only returns if it fails. Then the app ends as usual.
fn start_to_explain(message: &str) {
    log::error!("{}", log_text(message));
    if let Ok(path) = env::current_exe() {
        let error = Command::new(path).env(VARIABLE, message).exec();
        log::error!("Could not explain why: {error}");
    }
}

/// Names the dangerous way out, which the dialog doesn't.
fn log_text(error: &str) -> String {
    format!(
        "The app has to close: {error}. If this happens at each start, {}=1 lets it start, but \
         then nothing isolates the pages from the user's files.",
        sandbox::OFF_VARIABLE
    )
}

/// Shows the error and ends, if the app was started for that.
pub(crate) fn explain() {
    let Some(error) = env::var_os(VARIABLE) else {
        return;
    };
    // There can be no display anymore. The error output has the error already.
    if gtk::init().is_ok() {
        let dialog = MessageDialog::new(
            None::<&Window>,
            DialogFlags::empty(),
            MessageType::Error,
            ButtonsType::Close,
            &text(&error.to_string_lossy()),
        );
        dialog.set_title("Zulip");
        dialog.run();
    }
    process::exit(1);
}

fn text(error: &str) -> String {
    tr_with(
        "Zulip had to close, because a part of the system failed: {error}. If this happens at \
         each start, the system may not let Zulip isolate its pages from your files. To see more, \
         start zulip-desktop in a terminal.",
        &[("error", error)],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_user_sees_the_error() {
        assert!(text("failed to receive credentials").contains(": failed to receive credentials."));
    }

    #[test]
    fn only_the_log_names_the_way_without_a_sandbox() {
        assert!(log_text("no process").contains("no process. "));
        assert!(log_text("no process").contains("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1"));
        assert!(!text("no process").contains("WEBKIT_"));
    }
}
