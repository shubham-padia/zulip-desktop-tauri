//! Checks that the web app gets the shortcut that formats code while the user
//! writes, and the menu gets the same keys otherwise.
//!
//! The menu and the web view share the keyboard, so this starts the real app. Its
//! window takes the focus.
//!
//! The shell gives the page its place, so it has to be a part of the app. Run
//! `pnpm build:ui`, and then this with `--features tauri/custom-protocol`. It
//! needs xdotool, and a window manager that gives the window the keyboard.

#![cfg(target_os = "linux")]

mod app;
mod user_input;
mod web_app;
mod xdotool;

use std::{
    io,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use gtk::{Clipboard, gdk};
use zulip_desktop_core::ServerUrl;

use crate::{
    app::{App, Data},
    user_input::act,
};

const TIMEOUT: Duration = Duration::from_secs(60);
/// Between two tries. The app may still start.
const INTERVAL: Duration = Duration::from_secs(1);

/// Uses the shortcut once, in the text field.
const PAGE: &str = r#"<!DOCTYPE html>
<textarea></textarea>
<script>
    const text_field = document.querySelector("textarea");
    text_field.focus();
    text_field.addEventListener("keydown", (event) => {
        if (event.ctrlKey && event.shiftKey && event.key === "C") {
            event.preventDefault();
            text_field.blur();
            void fetch("/formatted");
        }
    });
</script>
"#;

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn a_text_gets_the_shortcut_for_code_before_the_menu() {
    gtk::init().unwrap();
    let (listener, address) = app::listen().unwrap();
    let settings = web_app::server_settings(&address);
    let (sender, formatted) = mpsc::channel();
    app::serve(listener, move |path| match path {
        "/" => Some(PAGE.to_owned()),
        "/api/v1/server_settings" => Some(settings.clone()),
        "/formatted" => {
            // The test stops listening after the first time.
            let _ = sender.send(());
            Some(String::new())
        }
        _ => None,
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let app = App::start(data.command(&[])).unwrap();

    press_until(&app, "the text", || {
        formatted.recv_timeout(INTERVAL).is_ok()
    })
    .unwrap();
    let clipboard = Clipboard::get(&gdk::SELECTION_CLIPBOARD);
    clipboard.set_text("something else");
    press_until(&app, "the menu", || {
        clipboard
            .wait_for_text()
            .is_some_and(|text| text == address)
    })
    .unwrap();
}

fn press_until(app: &App, receiver: &str, mut is_received: impl FnMut() -> bool) -> io::Result<()> {
    let start = Instant::now();
    loop {
        act(app, &["key", "ctrl+shift+c"])?;
        if is_received() {
            return Ok(());
        }
        assert!(start.elapsed() < TIMEOUT, "{receiver} got no shortcut");
        thread::sleep(INTERVAL);
    }
}
