//! Checks that the app starts again if the user opens it while it quits. Its
//! pages have saved their drafts by then, and can't be used anymore.

#![cfg(target_os = "linux")]

mod app;

use std::{process::Command, sync::mpsc, time::Duration};

use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);

/// The copy that the app starts by itself is no child of the test.
struct NextCopy<'a>(&'a Data);

impl Drop for NextCopy<'_> {
    fn drop(&mut self) {
        let _ = Command::new("pkill")
            .args(["--full", "--", &format!("--profile={}", self.0.profile)])
            .status();
    }
}

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn the_app_starts_again_if_the_user_opens_it_while_it_quits() {
    let (sender, pages) = mpsc::channel();
    let (listener, address) = app::listen().unwrap();
    app::serve(listener, move |path| {
        (path == "/").then(|| {
            // The test stops listening when it has its result.
            let _ = sender.send(());
            String::new()
        })
    });
    let wait_for_both_accounts = || {
        for _ in 0..2 {
            pages.recv_timeout(TIMEOUT).unwrap();
        }
    };
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let _next_copy = NextCopy(&data);
    let app = App::start(data.command(&["--hidden"])).unwrap();
    wait_for_both_accounts();

    // As when the user closes the last window, this takes a second.
    let asked_to_quit = Command::new("kill")
        .arg(app.process.id().to_string())
        .status();
    assert!(asked_to_quit.unwrap().success());
    let _second_copy = App::start(data.command(&[])).unwrap();

    wait_for_both_accounts();
}
