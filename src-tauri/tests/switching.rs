//! Checks that the page gets the keyboard when the user switches the
//! organization, closes its menu or opens the minimized window, and that it stays
//! in its place.
//!
//! This clicks on the organizations in turn, so it takes the mouse. It starts
//! while the pages load, when Tauri lost track of the focus the most.
//!
//! The shell gives the page its place, so it has to be a part of the app. Run
//! `pnpm build:ui`, and then this with `--features tauri/custom-protocol`.

#![cfg(windows)]

mod app;
mod front;
mod web_app;
mod window;

use std::{
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

use enigo::{Button, Direction, Enigo, InputResult, Key, Keyboard};
use winsafe::{POINT, co};
use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);
/// Between two clicks.
const INTERVAL: Duration = Duration::from_secs(2);
/// Where the organizations are in the window, at a scale of 100 %.
const ORGANIZATIONS: [(i32, i32); 2] = [(49, 100), (49, 163)];
const ROUNDS: usize = 5;

const PAGE: &str = r#"<!DOCTYPE html>
<title>Zulip</title>
<script>
    let height;
    addEventListener("focus", () => fetch("/focus"));
    addEventListener("blur", () => fetch("/keyboard/lost"));
    addEventListener("keydown", ({key}) => fetch(`/keyboard/${key}`));
    addEventListener("resize", () => {
        height ??= innerHeight;
        if (innerHeight !== height) {
            fetch(`/moved/from/${height}/to/${innerHeight}`);
        }
    });
</script>
"#;

#[test]
#[ignore = "it opens the app, and takes the focus and the mouse"]
fn the_page_gets_the_keyboard_back_and_does_not_move() {
    let (sender, events) = mpsc::channel();
    let (keyboard_sender, keyboard_events) = mpsc::channel();
    let (load_sender, loads) = mpsc::channel();
    let (listener, address) = app::listen().unwrap();
    let settings = web_app::server_settings(&address);
    app::serve(listener, move |path| match path {
        "/" => {
            // The test stops listening when it has its result.
            let _ = load_sender.send(());
            Some(PAGE.to_owned())
        }
        "/keyboard/lost" | "/keyboard/F24" => {
            let _ = keyboard_sender.send(path.to_owned());
            Some(String::new())
        }
        "/api/v1/server_settings" => Some(settings.clone()),
        _ if path == "/focus" || path.starts_with("/moved/") => {
            let _ = sender.send(path.to_owned());
            Some(String::new())
        }
        _ => None,
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let app = App::start(data.command(&[])).unwrap();
    loads.recv_timeout(TIMEOUT).unwrap();

    let mut user = Enigo::new(&enigo::Settings::default()).unwrap();
    let place = front::bring(&app, &mut user).unwrap();
    for _ in 0..ROUNDS {
        // The first organization is on the screen at the start.
        for (x, y) in ORGANIZATIONS.into_iter().rev() {
            let organization = POINT {
                x: place.left + x,
                y: place.top + y,
            };
            // Earlier events are from before this click.
            for event in events.try_iter() {
                assert_eq!(event, "/focus", "the page got another size");
            }
            // The app can miss a click while it starts.
            let start = Instant::now();
            loop {
                assert!(
                    start.elapsed() < TIMEOUT,
                    "the page did not get the keyboard"
                );
                front::click(&app, &mut user, organization).unwrap();
                if let Ok(event) = events.recv_timeout(INTERVAL) {
                    assert_eq!(event, "/focus", "the page got another size");
                    break;
                }
            }
        }
    }

    let organization = POINT {
        x: place.left + ORGANIZATIONS[0].0,
        y: place.top + ORGANIZATIONS[0].1,
    };
    // The last switch can still send some of these.
    while keyboard_events.recv_timeout(INTERVAL).is_ok() {}
    front::press(&app, &mut user, organization, Button::Right).unwrap();
    assert_eq!(
        keyboard_events.recv_timeout(TIMEOUT).unwrap(),
        "/keyboard/lost"
    );
    // The menu can open after the first press of a key.
    wait_for_keyboard(&mut user, &keyboard_events, &[Key::Escape]).unwrap();

    let window = window::find(&app).unwrap().unwrap();
    window.ShowWindow(co::SW::MINIMIZE);
    while keyboard_events.recv_timeout(TIMEOUT).unwrap() != "/keyboard/lost" {}
    // Like the taskbar, this doesn't wait until the window is open before it
    // brings it to the front.
    window.ShowWindowAsync(co::SW::RESTORE).unwrap();
    window.SetForegroundWindow();
    wait_for_keyboard(&mut user, &keyboard_events, &[]).unwrap();
}

/// Presses `keys` and then another key, until the page gets that one.
fn wait_for_keyboard(user: &mut Enigo, events: &Receiver<String>, keys: &[Key]) -> InputResult<()> {
    let start = Instant::now();
    loop {
        assert!(
            start.elapsed() < TIMEOUT,
            "the page did not get the keyboard back"
        );
        for key in keys {
            user.key(*key, Direction::Click)?;
        }
        // No program does anything with this key.
        user.key(Key::F24, Direction::Click)?;
        if events
            .recv_timeout(INTERVAL)
            .is_ok_and(|event| event == "/keyboard/F24")
        {
            return Ok(());
        }
    }
}
