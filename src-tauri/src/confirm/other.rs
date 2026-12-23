use rfd::{AsyncMessageDialog, MessageButtons, MessageDialogResult, MessageLevel};
use tauri::{AppHandle, async_runtime};

use super::Question;
use crate::shell;

pub(super) fn ask(app: &AppHandle, question: Question, on_agree: impl FnOnce() + Send + 'static) {
    let Question {
        title,
        text,
        agree,
        refuse,
        is_warning,
    } = question;
    let dialog = AsyncMessageDialog::new()
        .set_level(if !is_warning {
            MessageLevel::Info
        } else if cfg!(target_os = "macos") {
            // macOS shows its warning sign only at this level.
            MessageLevel::Error
        } else {
            MessageLevel::Warning
        })
        .set_title(title)
        .set_description(text)
        // On Windows, the first button is the default one. macOS would make it
        // the default one too, but not if its text is "Cancel".
        .set_buttons(MessageButtons::OkCancelCustom(refuse, agree.clone()));
    let dialog = match shell::window(app) {
        Some(window) => dialog.set_parent(&window),
        None => dialog,
    };
    let answer = dialog.show();
    async_runtime::spawn(async move {
        if agrees(&answer.await, &agree) {
            on_agree();
        }
    });
}

/// Escape and closing the dialog give `Cancel`. Only a button gives its text.
fn agrees(answer: &MessageDialogResult, agree: &str) -> bool {
    matches!(answer, MessageDialogResult::Custom(button) if button == agree)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_button_agrees() {
        assert!(agrees(
            &MessageDialogResult::Custom("Disconnect".to_owned()),
            "Disconnect"
        ));
        for answer in [
            MessageDialogResult::Custom("Cancel".to_owned()),
            MessageDialogResult::Cancel,
            MessageDialogResult::No,
            MessageDialogResult::Ok,
            MessageDialogResult::Yes,
        ] {
            assert!(!agrees(&answer, "Disconnect"), "{answer:?}");
        }
    }
}
