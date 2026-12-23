//! Checks that the keyboard reaches the page that the user sees.
//!
//! `WebView2` and Tauri decide together which web view has the focus, so this
//! starts the real app. Its window takes the focus.
//!
//! The shell gives the page its place, so it has to be a part of the app. Run
//! `pnpm build:ui`, and then this with `--features tauri/custom-protocol`.

#![cfg(windows)]

mod app;

use std::{
    sync::{Arc, OnceLock, mpsc},
    time::{Duration, Instant},
};

use enigo::{Direction, Enigo, Key, Keyboard};
use zulip_desktop_core::ServerUrl;

use crate::app::Data;

const TIMEOUT: Duration = Duration::from_secs(60);
/// Between two presses of the key.
const INTERVAL: Duration = Duration::from_secs(1);
/// The page gets the focus a few times while the app starts.
const MOST_FOCUS_EVENTS: usize = 20;

const PAGE: &str = r#"<!DOCTYPE html>
<script>
    addEventListener("focus", () => fetch("/focus"));
    addEventListener("keydown", ({key}) => fetch(`/key/${key}`));
</script>
"#;

/// The app shows no page of another server.
fn server_settings(address: &str) -> String {
    format!(
        r#"{{
            "result": "success",
            "authentication_methods": {{}},
            "realm_name": "Test",
            "realm_uri": "{address}",
            "zulip_version": "10.0",
            "zulip_feature_level": 400
        }}"#
    )
}

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn the_page_keeps_the_keyboard() {
    let (sender, events) = mpsc::channel();
    let own_address = Arc::new(OnceLock::new());
    let address_for_answers = own_address.clone();
    let address = app::serve(move |path| match path {
        "/" => Some(PAGE.to_owned()),
        "/focus" | "/key/F24" => {
            // The test stops listening when it has its result.
            let _ = sender.send(path.to_owned());
            Some(String::new())
        }
        "/api/v1/server_settings" => address_for_answers
            .get()
            .map(|address: &String| server_settings(address)),
        _ => None,
    })
    .unwrap();
    own_address.set(address.clone()).unwrap();
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let _app = data.start_app(&[]).unwrap();
    let mut keyboard = Enigo::new(&enigo::Settings::default()).unwrap();

    let start = Instant::now();
    let mut focus_events = 0;
    let mut has_key = false;
    while !has_key {
        assert!(
            start.elapsed() < TIMEOUT,
            "no key reached the page, which got the focus {focus_events} times"
        );
        // No program does anything with this key.
        keyboard.key(Key::F24, Direction::Click).unwrap();
        let next_press = Instant::now() + INTERVAL;
        while let Ok(event) =
            events.recv_timeout(next_press.saturating_duration_since(Instant::now()))
        {
            if event == "/focus" {
                focus_events += 1;
            } else {
                has_key = true;
            }
        }
    }
    assert!(
        focus_events < MOST_FOCUS_EVENTS,
        "the page got the focus {focus_events} times"
    );
}
