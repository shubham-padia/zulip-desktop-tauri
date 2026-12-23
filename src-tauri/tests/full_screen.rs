//! Checks what the user can do after the full screen of macOS.
//!
//! macOS and Tauri change the window together, so this starts the real app. Its
//! window takes the focus.
//!
//! The shell gives the page its place, so it has to be a part of the app. Run
//! `pnpm build:ui`, and then this with `--features tauri/custom-protocol`.

#![cfg(target_os = "macos")]

mod app;
mod web_app;

use std::{
    num::TryFromIntError,
    sync::{
        Arc, OnceLock,
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use enigo::{Direction, Enigo, InputResult, Key, Keyboard};
use objc2_app_kit::NSRunningApplication;
use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);
/// Between two presses of a key.
const INTERVAL: Duration = Duration::from_secs(1);

/// macOS shows a picture of the window while it changes, so the page is hidden
/// until the change ends.
const PAGE: &str = r#"<!DOCTYPE html>
<title>Zulip</title>
<script>
    const place = () => (innerHeight === screen.height ? "full_screen" : "window");
    addEventListener("keydown", ({key}) => fetch(`/key/${key}/${place()}`));
    document.addEventListener("visibilitychange", () => fetch(`/${document.visibilityState}`));
</script>
"#;

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn typing_and_closing_work_after_the_full_screen() {
    let (sender, events) = mpsc::channel();
    let own_address = Arc::new(OnceLock::new());
    let address_for_answers = own_address.clone();
    let address = app::serve(move |path| match path {
        "/" => Some(PAGE.to_owned()),
        "/api/v1/server_settings" => address_for_answers
            .get()
            .map(|address: &String| web_app::server_settings(address)),
        "/hidden" | "/visible" | "/key/q/full_screen" | "/key/q/window" => {
            // The test stops listening when it has its result.
            let _ = sender.send(path.to_owned());
            Some(String::new())
        }
        _ => None,
    })
    .unwrap();
    own_address.set(address.clone()).unwrap();
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let app = App::start(data.command(&[])).unwrap();
    let mut user = Enigo::new(&enigo::Settings::default()).unwrap();

    type_until(&mut user, &events, "/key/q/window");
    toggle_full_screen(&mut user).unwrap();
    wait_for_change(&events).unwrap();
    type_until(&mut user, &events, "/key/q/full_screen");
    toggle_full_screen(&mut user).unwrap();
    wait_for_change(&events).unwrap();
    type_until(&mut user, &events, "/key/q/window");

    toggle_full_screen(&mut user).unwrap();
    wait_for_change(&events).unwrap();
    type_until(&mut user, &events, "/key/q/full_screen");
    close(&mut user).unwrap();
    let start = Instant::now();
    while !is_hidden(&app).unwrap() {
        assert!(start.elapsed() < TIMEOUT, "the window stayed");
        thread::sleep(Duration::from_millis(100));
    }
    // This shows the window again.
    let _second_start = App::start(data.command(&[])).unwrap();
    type_until(&mut user, &events, "/key/q/window");
}

fn close(user: &mut Enigo) -> InputResult<()> {
    user.key(Key::Meta, Direction::Press)?;
    user.key(Key::Unicode('w'), Direction::Click)?;
    user.key(Key::Meta, Direction::Release)
}

fn is_hidden(app: &App) -> Result<bool, TryFromIntError> {
    let id = app.process.id().try_into()?;
    let app = NSRunningApplication::runningApplicationWithProcessIdentifier(id);
    Ok(app.is_some_and(|app| app.isHidden()))
}

fn toggle_full_screen(user: &mut Enigo) -> InputResult<()> {
    user.key(Key::Control, Direction::Press)?;
    user.key(Key::Meta, Direction::Press)?;
    user.key(Key::Unicode('f'), Direction::Click)?;
    user.key(Key::Meta, Direction::Release)?;
    user.key(Key::Control, Direction::Release)
}

/// Fails if the page is not hidden and then shown again.
fn wait_for_change(events: &Receiver<String>) -> Result<(), RecvTimeoutError> {
    while events.recv_timeout(TIMEOUT)? != "/hidden" {}
    while events.recv_timeout(TIMEOUT)? != "/visible" {}
    Ok(())
}

/// Types until a key reaches the page in the right place.
fn type_until(user: &mut Enigo, events: &Receiver<String>, expected: &str) {
    let start = Instant::now();
    loop {
        assert!(start.elapsed() < TIMEOUT, "the page never got {expected}");
        assert!(user.key(Key::Unicode('q'), Direction::Click).is_ok());
        let next_press = Instant::now() + INTERVAL;
        while let Ok(event) =
            events.recv_timeout(next_press.saturating_duration_since(Instant::now()))
        {
            if event == expected {
                return;
            }
        }
    }
}
