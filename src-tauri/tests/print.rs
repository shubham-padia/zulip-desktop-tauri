//! Checks that the web app can print while it waits for new messages, and that it
//! learns when the user cancels.
//!
//! The dialog belongs to the system, so this starts the real app. Its window takes
//! the focus.
//!
//! The shell gives the page its place, so it has to be a part of the app. Run
//! `pnpm build:ui`, and then this with `--features tauri/custom-protocol`. It
//! needs xdotool, and a window manager that gives the window the keyboard.

#![cfg(target_os = "linux")]

mod app;
mod web_app;
mod xdotool;

use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);
/// Between two tries. The dialog may still open.
const INTERVAL: Duration = Duration::from_secs(1);

/// Prints once it has the keyboard. Before that, no page can print.
const PAGE: &str = r#"<!DOCTYPE html>
<script>
    void fetch("/new-messages");
    addEventListener("afterprint", () => void fetch("/closed"));
    const timer = setInterval(() => {
        if (document.hasFocus()) {
            clearInterval(timer);
            window.print();
        }
    }, 500);
</script>
"#;

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn a_page_with_an_open_request_can_print() {
    let (listener, address) = app::listen().unwrap();
    let settings = web_app::server_settings(&address);
    let (sender, closed) = mpsc::channel();
    app::serve(listener, move |path| match path {
        "/" => Some(PAGE.to_owned()),
        "/api/v1/server_settings" => Some(settings.clone()),
        "/new-messages" => {
            thread::sleep(2 * TIMEOUT);
            None
        }
        "/closed" => {
            // The test stops listening after the first time.
            let _ = sender.send(());
            Some(String::new())
        }
        _ => None,
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let _app = App::start(data.command(&[])).unwrap();

    let start = Instant::now();
    while closed.recv_timeout(INTERVAL).is_err() {
        assert!(
            start.elapsed() < TIMEOUT,
            "the dialog did not open and close"
        );
        let dialogs = xdotool::run(&["search", "--onlyvisible", "--name", "^Print$"]).unwrap();
        if let Some(dialog) = dialogs.lines().next() {
            xdotool::run(&["windowfocus", "--sync", dialog, "key", "Escape"]).unwrap();
        }
    }
}
