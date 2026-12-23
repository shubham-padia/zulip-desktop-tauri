//! Checks the color of the window before the shell has drawn anything.
//!
//! It looks at the middle of the screen, so nothing else may be there.

#![cfg(target_os = "linux")]

mod app;
mod empty_pages;

use std::{
    thread,
    time::{Duration, Instant},
};

use gtk::{gdk, gdk::prelude::WindowExtManual};

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);
// The color of the list of organizations, in the light theme.
const FRAME_COLOR: [u8; 3] = [42, 38, 74];

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn the_window_starts_with_the_color_of_the_list() {
    gtk::init().unwrap();
    let (url, _pages) = empty_pages::serve().unwrap();
    let data = Data::new(&url).unwrap();
    let _app = App::start(data.command(&[])).unwrap();

    let start = Instant::now();
    let first_color = loop {
        assert!(start.elapsed() < TIMEOUT, "the window doesn't appear");
        match color_of_screen().unwrap() {
            // There is no window, or it is still empty.
            [0, 0, 0] => thread::sleep(Duration::from_millis(5)),
            color => break color,
        }
    };
    assert_eq!(first_color, FRAME_COLOR);
}

/// Returns the color in the middle, where the window opens.
fn color_of_screen() -> Option<[u8; 3]> {
    let screen = gdk::Screen::default()?.root_window()?;
    let picture = screen.pixbuf(screen.width() / 2, screen.height() / 2, 1, 1)?;
    let pixels = picture.read_pixel_bytes();
    Some([pixels[0], pixels[1], pixels[2]])
}
