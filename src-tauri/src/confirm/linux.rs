use std::{cell::Cell, time::Duration};

use gtk::{
    ButtonsType, DialogFlags, MessageDialog, MessageType, PolicyType, ResponseType, ScrolledWindow,
    TextView, WrapMode, glib, prelude::*,
};
use tauri::AppHandle;

use super::Question;
use crate::shell;

/// How long the user has to see a question of a page before they can agree.
const TIME_TO_READ: Duration = Duration::from_secs(1);
/// In pixels, so that the buttons are on every screen.
const LONGEST_TEXT: i32 = 240;
const TEXT_WIDTH: i32 = 480;
const INDENT: i32 = 24;

pub(super) fn ask(app: &AppHandle, question: Question, on_agree: impl FnOnce() + Send + 'static) {
    let (dialog, text) = create(app, question);
    dialog.set_secondary_text(Some(&text));
    show(&dialog, on_agree);
}

pub(super) fn ask_for_page(app: &AppHandle, question: Question, on_agree: impl FnOnce() + 'static) {
    let (dialog, text) = create(app, question);
    dialog.content_area().add(&scrolling_text(&text));
    dialog.set_response_sensitive(ResponseType::Accept, false);
    show(&dialog, on_agree);
    if let Some(button) = dialog.widget_for_response(ResponseType::Cancel) {
        button.grab_focus();
    }
    let dialog = dialog.downgrade();
    glib::timeout_add_local_once(TIME_TO_READ, move || {
        if let Some(dialog) = dialog.upgrade() {
            dialog.set_response_sensitive(ResponseType::Accept, true);
        }
    });
}

/// Returns the dialog without its text, which isn't always in the same place.
fn create(app: &AppHandle, question: Question) -> (MessageDialog, String) {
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
    dialog.add_button(&refuse, ResponseType::Cancel);
    dialog.add_button(&agree, ResponseType::Accept);
    dialog.set_default_response(ResponseType::Cancel);
    (dialog, text)
}

fn show(dialog: &MessageDialog, on_agree: impl FnOnce() + 'static) {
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

fn scrolling_text(text: &str) -> ScrolledWindow {
    let view = TextView::new();
    view.set_editable(false);
    view.set_cursor_visible(false);
    view.set_accepts_tab(false);
    // A line that continues must not look like a new one.
    view.set_wrap_mode(WrapMode::Char);
    view.set_left_margin(INDENT);
    view.set_indent(-INDENT);
    if let Some(buffer) = view.buffer() {
        buffer.set_text(text);
    }
    let area = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .width_request(TEXT_WIDTH)
        .max_content_height(LONGEST_TEXT)
        .propagate_natural_height(true)
        // The user must see that there is more.
        .overlay_scrolling(false)
        .build();
    area.add(&view);
    area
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
