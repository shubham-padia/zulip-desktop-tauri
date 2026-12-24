//! Checks that the window doesn't grow each time that the app starts.
//!
//! The window gets its size from the system, so this starts the real app. Run it
//! under Wayland, where GTK draws the title bar of the window.

#![cfg(target_os = "linux")]

mod app;
mod empty_pages;

use std::{
    fs, thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn the_window_keeps_its_size() {
    let (url, _pages) = empty_pages::serve().unwrap();
    let data = Data::new(&url).unwrap();
    let file = data.folders[0].join("window.json");
    let place = json!({
        "width": 700,
        "height": 500,
        "is_maximized": false,
        "is_full_screen": false,
    });
    fs::write(&file, place.to_string()).unwrap();
    let _app = App::start(data.command(&["--unfocused"])).unwrap();

    // The app adds the position when it saves the place of its window.
    let start = Instant::now();
    let saved = loop {
        assert!(start.elapsed() < TIMEOUT, "the place was not saved");
        let saved: Option<Value> = serde_json::from_slice(&fs::read(&file).unwrap()).ok();
        if let Some(saved) = saved.filter(|saved| saved.get("x").is_some()) {
            break saved;
        }
        thread::sleep(Duration::from_millis(100));
    };

    assert_eq!(
        (&saved["width"], &saved["height"]),
        (&json!(700), &json!(500))
    );
}
