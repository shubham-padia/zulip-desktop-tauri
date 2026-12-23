//! Checks that going back leads from an invitation to the login page, even if the
//! invitation is the first page.
//!
//! The web view knows which pages there were, so this starts the real app. The
//! shortcut needs the keyboard. The shell shows the page, so it has to be a part
//! of the app. Run `pnpm build:ui`, and then this with
//! `--features tauri/custom-protocol`. It needs xdotool.

#![cfg(target_os = "linux")]

mod app;
mod web_app;

use std::{
    io,
    process::Command,
    sync::mpsc,
    time::{Duration, Instant},
};

use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);
const INVITATION: &str = "/join/abcdefghijklmnopqrstuvwx/";

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn going_back_from_an_invitation_opens_the_login_page() {
    let (listener, address) = app::listen().unwrap();
    let settings = web_app::server_settings(&address);
    let open_invitation = format!("<script>location.replace('{INVITATION}')</script>");
    let (sender, requests) = mpsc::channel();
    app::serve(listener, move |path| {
        // The test stops listening when it has its result.
        let _ = sender.send(path.to_owned());
        match path {
            "/" => Some(open_invitation.clone()),
            "/api/v1/server_settings" => Some(settings.clone()),
            INVITATION | "/login/" => Some(String::new()),
            _ => None,
        }
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let app = App::start(data.command(&[])).unwrap();
    while requests.recv_timeout(TIMEOUT).unwrap() != INVITATION {}
    let process_id = app.process.id().to_string();
    let give_keyboard = ["search", "--sync", "--onlyvisible", "--pid", &process_id];
    xdotool(&[&give_keyboard[..], &["windowfocus"]].concat()).unwrap();

    // The page may still load at the first key.
    let start = Instant::now();
    let mut has_login_page = false;
    while !has_login_page {
        assert!(start.elapsed() < TIMEOUT, "the login page did not open");
        xdotool(&["key", "alt+Left"]).unwrap();
        while let Ok(path) = requests.recv_timeout(Duration::from_secs(1)) {
            has_login_page |= path == "/login/";
        }
    }
}

fn xdotool(arguments: &[&str]) -> io::Result<()> {
    let status = Command::new("xdotool").args(arguments).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("xdotool {arguments:?}: {status}")))
    }
}
