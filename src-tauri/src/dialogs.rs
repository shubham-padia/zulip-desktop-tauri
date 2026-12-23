//! Dialogs of the system, above the window of the app.

use std::{error::Error, path::PathBuf};

use serde_json::Value;
use tauri::{AppHandle, Wry, plugin::Plugin};
use tauri_plugin_dialog::{
    DialogExt, FileDialogBuilder, FilePath, MessageDialogBuilder, MessageDialogKind,
};
use tokio::sync::oneshot;

use crate::shell;

/// The dialog plugin, for the app's own code only.
///
/// By itself, it also replaces `alert` and `confirm` in each page with functions
/// that a server's page may not use. That `confirm` returns a promise, which a
/// page takes for a yes.
pub(crate) struct Dialogs<P>(P);

pub(crate) fn plugin() -> Dialogs<impl Plugin<Wry>> {
    Dialogs(tauri_plugin_dialog::init())
}

impl<P: Plugin<Wry>> Plugin<Wry> for Dialogs<P> {
    fn name(&self) -> &'static str {
        self.0.name()
    }

    fn initialize(&mut self, app: &AppHandle, config: Value) -> Result<(), Box<dyn Error>> {
        self.0.initialize(app, config)
    }
}

pub(crate) fn message(app: &AppHandle, title: String, text: String) -> MessageDialogBuilder<Wry> {
    above_window(app, app.dialog().message(text).title(title))
}

/// Tells the user about a problem that they can't answer to.
pub(crate) fn report(app: &AppHandle, title: String, text: String) {
    message(app, title, text)
        .kind(MessageDialogKind::Error)
        .show(|_| {});
}

/// Shows an error while there is no app yet that could show it.
#[cfg(not(target_os = "linux"))]
pub(crate) fn show_without_app(text: &str) {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Zulip")
        .set_description(text)
        .show();
}

/// GTK can't show a dialog so early. `main` returns the error, which then goes
/// to the log of the system.
#[cfg(target_os = "linux")]
pub(crate) const fn show_without_app(_text: &str) {}

/// Shows an error, and waits until the user has seen it.
///
/// This is not a notification, because the user can have turned those off.
pub(crate) async fn show_error(app: &AppHandle, text: &str) {
    let dialog = app.dialog().message(text).kind(MessageDialogKind::Error);
    let (sender, closed) = oneshot::channel();
    above_window(app, dialog).show(move |_| {
        // The other end waits until this is sent.
        let _ = sender.send(());
    });
    // If this fails, the dialog is gone too.
    let _ = closed.await;
}

fn above_window(app: &AppHandle, dialog: MessageDialogBuilder<Wry>) -> MessageDialogBuilder<Wry> {
    match shell::window(app) {
        Some(window) => dialog.parent(&window),
        None => dialog,
    }
}

/// How `choose_path` asks the user.
pub(crate) type PathQuestion = fn(FileDialogBuilder<Wry>, Box<dyn FnOnce(Option<FilePath>) + Send>);

/// Asks the user for a file or a folder. `configure` describes the dialog, and
/// `show` is one of the functions that show it. Returns `None` if the user
/// cancels.
pub(crate) async fn choose_path(
    app: &AppHandle,
    configure: impl FnOnce(FileDialogBuilder<Wry>) -> FileDialogBuilder<Wry>,
    show: PathQuestion,
) -> Option<PathBuf> {
    let mut dialog = configure(app.dialog().file());
    if let Some(window) = shell::window(app) {
        dialog = dialog.set_parent(&window);
    }
    let (sender, answer) = oneshot::channel();
    show(
        dialog,
        Box::new(move |answer| {
            // The other end waits until it has the answer.
            let _ = sender.send(answer);
        }),
    );
    answer.await.ok()??.into_path().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plugin_changes_nothing_in_a_page() {
        assert!(plugin().initialization_script_2().is_none());
    }
}
