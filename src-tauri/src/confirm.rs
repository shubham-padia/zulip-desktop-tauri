//! A question that the user must not agree to by accident.
//!
//! The dialogs of `tauri-plugin-dialog` don't fit. They give the same answer
//! for the second button and for closing the dialog, and Enter always presses
//! the first one. So either closing the dialog or Enter would agree.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(not(target_os = "linux"))]
mod other;

#[cfg(target_os = "linux")]
use linux as native;
#[cfg(not(target_os = "linux"))]
use other as native;
use tauri::AppHandle;
#[cfg(target_os = "linux")]
use tokio::sync::oneshot;

pub(crate) struct Question {
    pub(crate) title: String,
    pub(crate) text: String,
    /// The button that agrees. Every other answer is a no: the other button,
    /// Enter, Escape, and closing the dialog.
    pub(crate) agree: String,
    pub(crate) refuse: String,
    /// Whether agreeing can destroy something.
    pub(crate) is_warning: bool,
}

/// Shows the question above the window, and runs `on_agree` if the user agrees.
pub(crate) fn ask(app: &AppHandle, question: Question, on_agree: impl FnOnce() + Send + 'static) {
    let app_with_window = app.clone();
    let result = app.run_on_main_thread(move || {
        native::ask(&app_with_window, question, on_agree);
    });
    if let Err(error) = result {
        log::error!("Could not ask a question: {error}");
    }
}

/// Asks about something that a page would like, and returns whether the user
/// agrees. The text can have any length.
///
/// The page can make the user click where the button appears, for example in a
/// game. So agreeing is only possible after a moment.
#[cfg(target_os = "linux")]
pub(crate) async fn is_agreed(app: &AppHandle, question: Question) -> bool {
    let (sender, answer) = oneshot::channel();
    let app_with_window = app.clone();
    let result = app.run_on_main_thread(move || {
        linux::ask_for_page(&app_with_window, question, move || {
            // The other end waits until it has the answer.
            let _ = sender.send(());
        });
    });
    if let Err(error) = result {
        log::error!("Could not ask a question: {error}");
    }
    // Every other answer drops the sender.
    answer.await.is_ok()
}
