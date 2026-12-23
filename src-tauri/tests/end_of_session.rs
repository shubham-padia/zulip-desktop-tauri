//! Checks that the app keeps drafts when the user logs out of Windows or shuts it
//! down.
//!
//! This depends on how `WebView2` works while the app ends, so it starts the real
//! app. The app stays hidden.

#![cfg(windows)]

mod app;

use std::{
    io,
    process::{Command, ExitStatus},
    sync::mpsc,
    time::Duration,
};

use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);

/// Like the web app, which saves what the user types only from time to time, and
/// when its page goes away. Each page tells the server which draft it found, and
/// saves the next one.
const PAGE: &str = r#"<!DOCTYPE html>
<script>
    const draft = Number(localStorage.getItem("draft"));
    addEventListener("beforeunload", () => localStorage.setItem("draft", draft + 1));
    fetch(`/draft/${draft}`);
</script>
"#;

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn the_end_of_the_session_keeps_drafts() {
    let (sender, drafts) = mpsc::channel();
    let (listener, address) = app::listen().unwrap();
    app::serve(listener, move |path| {
        match path.split('/').collect::<Vec<_>>()[..] {
            ["", ""] => Some(PAGE.to_owned()),
            ["", "draft", draft] => {
                // The test stops listening when it has its result.
                let _ = sender.send(draft.to_owned());
                Some(String::new())
            }
            _ => None,
        }
    });
    // Each account has its own draft.
    let assert_drafts = |expected: &str| {
        for _ in 0..2 {
            assert_eq!(drafts.recv_timeout(TIMEOUT).unwrap(), expected);
        }
    };
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let mut app = App::start(data.command(&["--hidden"])).unwrap();
    assert_drafts("0");

    // The web app no longer works after it was told to save, so its page has to
    // load again if the session goes on.
    assert!(send_end_of_session(&app, &["-Cancel"]).unwrap().success());
    assert_drafts("1");

    assert!(send_end_of_session(&app, &[]).unwrap().success());
    app.process.wait().unwrap();

    let _app = App::start(data.command(&["--hidden"])).unwrap();
    assert_drafts("2");
}

fn send_end_of_session(app: &App, options: &[&str]) -> io::Result<ExitStatus> {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/end_windows_session.ps1");
    Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", script])
        .arg(app.process.id().to_string())
        .args(options)
        .status()
}
