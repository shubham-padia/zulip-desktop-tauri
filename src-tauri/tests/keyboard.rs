//! Checks that the keyboard reaches the page that the user sees.
//!
//! `WebView2` and Tauri decide together which web view has the focus, so this
//! starts the real app. Its window takes the focus.
//!
//! The shell gives the page its place, so it has to be a part of the app. Run
//! `pnpm build:ui`, and then this with `--features tauri/custom-protocol`.

#![cfg(windows)]

mod app;
mod front;
mod web_app;
mod window;

use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use enigo::{Direction, Enigo, Key, Keyboard};
use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);
/// Between two presses of the key.
const INTERVAL: Duration = Duration::from_secs(1);
/// How long a person holds a key down.
const PRESS_TIME: Duration = Duration::from_millis(100);
/// The page gets the focus a few times while the app starts.
const MOST_FOCUS_EVENTS: usize = 20;

const PAGE: &str = r#"<!DOCTYPE html>
<script>
    addEventListener("focus", () => fetch("/focus"));
    addEventListener("blur", () => fetch("/blur"));
    addEventListener("keydown", ({key}) => fetch(`/key/${key}`));
</script>
"#;

#[test]
#[ignore = "it opens the app, and takes the focus and the mouse"]
fn the_page_keeps_the_keyboard() {
    let (sender, events) = mpsc::channel();
    let (load_sender, loads) = mpsc::channel();
    let (listener, address) = app::listen().unwrap();
    let settings = web_app::server_settings(&address);
    app::serve(listener, move |path| match path {
        "/" => {
            // The test stops listening when it has its result.
            let _ = load_sender.send(());
            Some(PAGE.to_owned())
        }
        "/focus" | "/blur" | "/key/F24" => {
            let _ = sender.send(path.to_owned());
            Some(String::new())
        }
        "/api/v1/server_settings" => Some(settings.clone()),
        _ => None,
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let app = App::start(data.command(&[])).unwrap();
    loads.recv_timeout(TIMEOUT).unwrap();
    let mut user = Enigo::new(&enigo::Settings::default()).unwrap();
    front::bring(&app, &mut user).unwrap();

    let start = Instant::now();
    let mut focus_events = 0;
    let mut has_key = false;
    while !has_key {
        assert!(
            start.elapsed() < TIMEOUT,
            "no key reached the page, which got the focus {focus_events} times"
        );
        // No program does anything with this key.
        user.key(Key::F24, Direction::Click).unwrap();
        let next_press = Instant::now() + INTERVAL;
        while let Ok(event) =
            events.recv_timeout(next_press.saturating_duration_since(Instant::now()))
        {
            match event.as_str() {
                "/focus" => focus_events += 1,
                "/key/F24" => has_key = true,
                _ => {}
            }
        }
    }
    assert!(
        focus_events < MOST_FOCUS_EVENTS,
        "the page got the focus {focus_events} times"
    );

    // The settings take the keyboard, and give it back.
    let mut press_until = |event: &str, keys: &[&[Key]]| {
        // These are from before.
        while events.try_recv().is_ok() {}
        let start = Instant::now();
        loop {
            assert!(start.elapsed() < TIMEOUT, "there was no {event}");
            for shortcut in keys {
                for key in *shortcut {
                    user.key(*key, Direction::Press).unwrap();
                }
                // The app looks at the keys after the page has seen them.
                thread::sleep(PRESS_TIME);
                for key in shortcut.iter().rev() {
                    user.key(*key, Direction::Release).unwrap();
                }
            }
            let next_press = Instant::now() + INTERVAL;
            while let Ok(next) =
                events.recv_timeout(next_press.saturating_duration_since(Instant::now()))
            {
                if next == event {
                    return;
                }
            }
        }
    };
    press_until("/blur", &[&[Key::Control, Key::OEMComma]]);
    press_until("/key/F24", &[&[Key::Escape], &[Key::F24]]);
}
