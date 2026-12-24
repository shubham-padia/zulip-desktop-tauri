//! Checks that the shortcuts of the menu work while the page of an organization
//! has the keyboard.
//!
//! The page gets each key first, so this starts the real app. Its window takes
//! the focus.
//!
//! The shell shows the page, so it has to be a part of the app. Run
//! `pnpm build:ui`, and then this with `--features tauri/custom-protocol`. It
//! needs xdotool, and a window manager that gives the window the keyboard.

#![cfg(target_os = "linux")]

mod app;
mod user_input;
mod xdotool;

use std::{
    fs, io,
    sync::mpsc::{self, Receiver},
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
/// Between two presses of a key. The app may still start.
const INTERVAL: Duration = Duration::from_secs(1);

/// With its name, xdotool also presses Alt on Ubuntu 26.04.
const F5: &str = "71";

const PAGE: &str = r#"<!DOCTYPE html>
<script>
    addEventListener("keydown", () => fetch("/key"));
</script>
"#;

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn the_shortcuts_of_the_menu_work_while_a_page_has_the_keyboard() {
    let (sender, requests) = mpsc::channel();
    let (listener, address) = app::listen().unwrap();
    app::serve(listener, move |path| {
        // The test stops listening when it has its result.
        let _ = sender.send(path.to_owned());
        match path {
            "/" => Some(PAGE.to_owned()),
            "/key" => Some(String::new()),
            _ => None,
        }
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let mut app = App::start(data.command(&[])).unwrap();
    let give_keyboard_to_page = || {
        let start = Instant::now();
        while start.elapsed() < TIMEOUT {
            requests.try_iter().for_each(drop);
            act(&app, &["key", "q"])?;
            if wait_for(&requests, "/key", INTERVAL) {
                return Ok(());
            }
        }
        Err(io::Error::other("the page has no keyboard"))
    };

    give_keyboard_to_page().unwrap();
    for (keys, title) in [
        ("ctrl+2", "Zulip - Second account"),
        ("ctrl+1", "Zulip - First account"),
        ("ctrl+Tab", "Zulip - Second account"),
        ("ctrl+shift+Tab", "Zulip - First account"),
        ("ctrl+comma", "Zulip - Settings"),
        ("ctrl+1", "Zulip - First account"),
        ("ctrl+shift+n", "Zulip - Add organization"),
        ("ctrl+1", "Zulip - First account"),
    ] {
        act(&app, &["key", keys]).unwrap();
        wait_until(keys, || Ok(window_title()? == title)).unwrap();
        if title.ends_with("account") {
            give_keyboard_to_page().unwrap();
        }
    }

    let saved = |file: &str| -> io::Result<Value> {
        match fs::read(data.folders[0].join(file)) {
            Ok(saved) => Ok(serde_json::from_slice(&saved)?),
            // The user hasn't changed anything yet.
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Value::Null),
            Err(error) => Err(error),
        }
    };
    let organizations = saved("organizations.json").unwrap();
    let first_id = organizations["organizations"][0]["organization_id"]
        .as_str()
        .unwrap();
    for (keys, zoom) in [("ctrl+equal", 1), ("ctrl+0", 0), ("ctrl+minus", -1)] {
        act(&app, &["key", keys]).unwrap();
        wait_until(keys, || {
            Ok(saved("zoom.json")?[first_id].as_i64().unwrap_or(0) == zoom)
        })
        .unwrap();
        give_keyboard_to_page().unwrap();
    }
    for (keys, name, value) in [
        ("ctrl+shift+m", "do_not_disturb", true),
        ("ctrl+shift+s", "show_sidebar", false),
    ] {
        act(&app, &["key", keys]).unwrap();
        wait_until(keys, || Ok(saved("settings.json")?[name] == value)).unwrap();
        give_keyboard_to_page().unwrap();
    }

    for keys in ["ctrl+r", "ctrl+shift+r", F5] {
        requests.try_iter().for_each(drop);
        act(&app, &["key", keys]).unwrap();
        assert!(wait_for(&requests, "/", TIMEOUT), "{keys}");
        give_keyboard_to_page().unwrap();
    }

    act(&app, &["key", "ctrl+q"]).unwrap();
    wait_until("ctrl+q", || {
        Ok(app
            .process
            .try_wait()?
            .is_some_and(|status| status.success()))
    })
    .unwrap();
}

/// Whether the server gets a request for `path` in time.
fn wait_for(requests: &Receiver<String>, path: &str, timeout: Duration) -> bool {
    let end = Instant::now() + timeout;
    while let Ok(request) = requests.recv_timeout(end.saturating_duration_since(Instant::now())) {
        if request == path {
            return true;
        }
    }
    false
}

/// The title of the window in front.
fn window_title() -> io::Result<String> {
    let title = xdotool::run(&["getactivewindow", "getwindowname"])?;
    Ok(title.trim().to_owned())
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
