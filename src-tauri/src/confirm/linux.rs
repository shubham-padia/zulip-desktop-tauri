use std::cell::Cell;

use gtk::{ButtonsType, DialogFlags, MessageDialog, MessageType, ResponseType, prelude::*};
use tauri::AppHandle;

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
    let window = shell::window(app).and_then(|window| window.gtk_window().ok());
    let dialog = MessageDialog::new(
        window.as_ref(),
        DialogFlags::MODAL,
        if is_warning {
            MessageType::Warning
        } else {
            MessageType::Info
        },
        ButtonsType::None,
        &title,
    );
    dialog.set_secondary_text(Some(&text));
    dialog.add_button(&refuse, ResponseType::Cancel);
    dialog.add_button(&agree, ResponseType::Accept);
    dialog.set_default_response(ResponseType::Cancel);
    let on_agree = Cell::new(Some(on_agree));
    dialog.connect_response(move |dialog, answer| {
        dialog.close();
        if agrees(answer)
            && let Some(on_agree) = on_agree.take()
        {
            on_agree();
        }
    });
    dialog.show_all();
}

/// Escape and closing the dialog give `DeleteEvent`.
fn agrees(answer: ResponseType) -> bool {
    answer == ResponseType::Accept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_button_agrees() {
        assert!(agrees(ResponseType::Accept));
        for answer in [
            ResponseType::Cancel,
            ResponseType::DeleteEvent,
            ResponseType::Close,
            ResponseType::None,
            ResponseType::Ok,
            ResponseType::Yes,
        ] {
            assert!(!agrees(answer), "{answer:?}");
        }
    }
}
