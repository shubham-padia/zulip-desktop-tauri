//! Checks that only the page that the user sees can open the print dialog. It
//! would cover the open organization, and take the keyboard from it.
//!
//! The dialog belongs to the system, so this starts the real app. Its window takes
//! the focus.
//!
//! The shell shows only one page, so it has to be a part of the app. Run
//! `pnpm build:ui`, and then this with `--features tauri/custom-protocol`. It
//! needs a window manager that gives the window the keyboard.

#![cfg(target_os = "linux")]

mod app;
mod web_app;

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);

/// The page that isn't open prints once the other one has the keyboard, because
/// no page can print before that. Both are hidden while the app starts.
const PAGE: &str = r#"<!DOCTYPE html>
<iframe></iframe>
<script>
    const ask = async (question) => await (await fetch(question)).text();
    // A timer would become slow in a hidden page.
    addEventListener("load", async () => {
        for (;;) {
            if (document.visibilityState === "visible") {
                await ask(document.hasFocus() ? "/shown/focus" : "/shown/no-focus");
            } else if ((await ask("/may-print")) === "yes") {
                window.print();
                // The app doesn't replace this one.
                frames[0].print();
                await ask("/printed");
            }
        }
    });
</script>
"#;

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn only_the_open_organization_can_print() {
    let (sender, events) = mpsc::channel();
    let (listener, address) = app::listen().unwrap();
    let settings = web_app::server_settings(&address);
    let has_focus = AtomicBool::new(false);
    app::serve(listener, move |path| match path {
        "/" => Some(PAGE.to_owned()),
        "/api/v1/server_settings" => Some(settings.clone()),
        "/may-print" => {
            let answer = if has_focus.load(Ordering::Relaxed) {
                "yes"
            } else {
                "no"
            };
            Some(answer.to_owned())
        }
        "/shown/focus" | "/shown/no-focus" | "/printed" => {
            has_focus.fetch_or(path == "/shown/focus", Ordering::Relaxed);
            // The test stops listening when it has its result.
            let _ = sender.send(path.to_owned());
            Some(String::new())
        }
        _ => None,
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let _app = App::start(data.command(&[])).unwrap();

    while events.recv_timeout(TIMEOUT).unwrap() != "/shown/focus" {}
    let mut print_count = 0;
    while print_count < 20 {
        match events.recv_timeout(TIMEOUT).unwrap().as_str() {
            "/printed" => print_count += 1,
            event => assert_eq!(event, "/shown/focus", "the dialog opened"),
        }
    }
}
