//! Checks that the page gets the keyboard when the user switches the
//! organization, and that it stays in its place.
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
    sync::{Arc, OnceLock, mpsc},
    time::{Duration, Instant},
};

use enigo::{Button, Coordinate, Direction, Enigo, Mouse};
use zulip_desktop_core::ServerUrl;

use crate::app::Data;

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
fn switching_gives_the_page_the_keyboard_and_does_not_move_it() {
    let (sender, events) = mpsc::channel();
    let (load_sender, loads) = mpsc::channel();
    let own_address = Arc::new(OnceLock::new());
    let address_for_answers = own_address.clone();
    let address = app::serve(move |path| match path {
        "/" => {
            // The test stops listening when it has its result.
            let _ = load_sender.send(());
            Some(PAGE.to_owned())
        }
        "/api/v1/server_settings" => address_for_answers
            .get()
            .map(|address: &String| web_app::server_settings(address)),
        _ if path == "/focus" || path.starts_with("/moved/") => {
            let _ = sender.send(path.to_owned());
            Some(String::new())
        }
        _ => None,
    })
    .unwrap();
    own_address.set(address.clone()).unwrap();
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let app = data.start_app(&[]).unwrap();
    loads.recv_timeout(TIMEOUT).unwrap();

    let mut mouse = Enigo::new(&enigo::Settings::default()).unwrap();
    let place = front::bring(&app, &mut mouse).unwrap();
    for _ in 0..ROUNDS {
        // The first organization is on the screen at the start.
        for (x, y) in ORGANIZATIONS.into_iter().rev() {
            mouse
                .move_mouse(place.left + x, place.top + y, Coordinate::Abs)
                .unwrap();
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
                mouse.button(Button::Left, Direction::Click).unwrap();
                if let Ok(event) = events.recv_timeout(INTERVAL) {
                    assert_eq!(event, "/focus", "the page got another size");
                    break;
                }
            }
        }
    }
}
