//! Checks the color of the window before the shell has drawn anything, and that it
//! starts in the theme that the user chose.
//!
//! It looks at the middle of the screen, so nothing else may be there. The shell
//! has to be a part of the app. Run `pnpm build:ui`, and then this with
//! `--features tauri/custom-protocol`.

#![cfg(target_os = "linux")]

mod app;

use std::{
    fs, thread,
    time::{Duration, Instant},
};

use gtk::{gdk, gdk::prelude::WindowExtManual};
use serde_json::json;
use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn the_window_has_the_chosen_theme_from_the_start() {
    gtk::init().unwrap();
    // The window is empty, then it has the color of the list, then that of a page.
    let light = [[0, 0, 0], [42, 38, 74], [240, 240, 240]];
    let dark = [[0, 0, 0], [56, 50, 103], [28, 28, 28]];
    for (desktop, theme, expected_colors) in [
        ("Adwaita", "automatic", light),
        ("Adwaita", "dark", dark),
        ("Adwaita:dark", "light", light),
        ("Adwaita:dark", "dark", dark),
    ] {
        let (listener, address) = app::listen().unwrap();
        let [_, _, [red, green, blue]] = expected_colors;
        // The page keeps the color that the app shows before it has loaded.
        let page =
            format!(r#"<!DOCTYPE html><body style="background: rgb({red}, {green}, {blue})">"#);
        app::serve(listener, move |path| (path == "/").then(|| page.clone()));
        let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
        let settings = json!({"theme": theme}).to_string();
        fs::write(data.folders[0].join("settings.json"), settings).unwrap();
        let mut command = data.command(&[]);
        command.env("GTK_THEME", desktop);
        let _app = App::start(command).unwrap();

        let start = Instant::now();
        let mut colors = Vec::new();
        while colors.len() < expected_colors.len() {
            assert!(start.elapsed() < TIMEOUT, "{colors:?}");
            let color = color_of_screen().unwrap();
            if !colors.contains(&color) {
                colors.push(color);
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(colors, expected_colors, "{desktop}, {theme}");
    }
}

/// Returns the color in the middle, where the window opens.
fn color_of_screen() -> Option<[u8; 3]> {
    let screen = gdk::Screen::default()?.root_window()?;
    let picture = screen.pixbuf(screen.width() / 2, screen.height() / 2, 1, 1)?;
    let pixels = picture.read_pixel_bytes();
    Some([pixels[0], pixels[1], pixels[2]])
}
