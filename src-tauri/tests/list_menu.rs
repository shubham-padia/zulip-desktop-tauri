//! Checks that the list of organizations keeps the keyboard after its menu, if
//! a key opened that.
//!
//! On Linux, a menu is a window of its own, so this starts the real app. Its
//! window takes the focus.
//!
//! The list is in the shell, so that has to be a part of the app. Run
//! `pnpm build:ui`, and then this with `--features tauri/custom-protocol`. It
//! needs xdotool, and a window manager that gives the window the keyboard.

#![cfg(target_os = "linux")]

mod app;
mod user_input;
mod web_app;
mod xdotool;

use std::{
    fs, io,
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;
use zulip_desktop_core::ServerUrl;

use crate::{
    app::{App, Data},
    user_input::act,
};

const TIMEOUT: Duration = Duration::from_secs(60);
/// Between two presses of a key. The page or the shell may still start.
const INTERVAL: Duration = Duration::from_secs(1);

/// xdotool presses Alt too for the names of these keys, at least on Ubuntu 26.04.
/// So these are their codes.
const F6: &str = "72";
const SHIFT_F10: &str = "shift+76";

const PAGE: &str = r#"<!DOCTYPE html>
<script>
    addEventListener("keydown", () => fetch("/key"));
    // Only the menu of the list may open.
    addEventListener("contextmenu", (event) => event.preventDefault());
</script>
"#;

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn the_list_keeps_the_keyboard_after_a_menu_that_a_key_opened() {
    let (sender, keys) = mpsc::channel();
    let (listener, address) = app::listen().unwrap();
    let settings = web_app::server_settings(&address);
    app::serve(listener, move |path| match path {
        "/" => Some(PAGE.to_owned()),
        "/api/v1/server_settings" => Some(settings.clone()),
        "/key" => {
            // The test stops listening when it has its result.
            let _ = sender.send(());
            Some(String::new())
        }
        _ => None,
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let app = App::start(data.command(&[])).unwrap();
    let saved = data.folders[0].join("organizations.json");
    let start = Instant::now();
    loop {
        assert!(start.elapsed() < TIMEOUT, "the page has no keyboard");
        act(&app, &["key", "q"]).unwrap();
        if keys.recv_timeout(INTERVAL).is_ok() {
            break;
        }
    }
    let first = first_organization(&saved).unwrap();

    wait_until("the menu did not open", || {
        act(&app, &["key", F6])?;
        thread::sleep(INTERVAL);
        act(&app, &["key", SHIFT_F10])?;
        thread::sleep(INTERVAL);
        Ok(windows(&app)? > 1)
    })
    .unwrap();
    xdotool::run(&["key", "Escape"]).unwrap();
    wait_until("the menu did not close", || Ok(windows(&app)? == 1)).unwrap();
    thread::sleep(INTERVAL);
    // This moves the organization that has the keyboard.
    act(&app, &["key", "alt+Down"]).unwrap();

    wait_until("the list has no keyboard", || {
        Ok(first_organization(&saved)? != first)
    })
    .unwrap();

    // The organization that is open is the second one now. The page gets the
    // keyboard although nothing else changes.
    while keys.try_recv().is_ok() {}
    act(&app, &["key", "ctrl+2"]).unwrap();
    wait_until("the page has no keyboard after its shortcut", || {
        act(&app, &["key", "q"])?;
        Ok(keys.recv_timeout(INTERVAL).is_ok())
    })
    .unwrap();
}

fn first_organization(saved: &Path) -> io::Result<Value> {
    let saved: Value = serde_json::from_slice(&fs::read(saved)?)?;
    Ok(saved["organizations"][0]["organization_id"].clone())
}

/// The number of visible windows of the app. A menu is one too.
fn windows(app: &App) -> io::Result<usize> {
    let process_id = app.process.id().to_string();
    let output = xdotool::run(&["search", "--onlyvisible", "--pid", &process_id])?;
    Ok(output.lines().count())
}

fn wait_until(problem: &str, mut condition: impl FnMut() -> io::Result<bool>) -> io::Result<()> {
    let start = Instant::now();
    while !condition()? {
        if start.elapsed() > TIMEOUT {
            return Err(io::Error::other(problem.to_owned()));
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}
