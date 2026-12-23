//! Checks that other programs get the picture that the user copies, and not its
//! address.
//!
//! The menu and the clipboard belong to the system, so this starts the real app.
//! Its window takes the focus.
//!
//! The shell gives the page its place, so it has to be a part of the app. Run
//! `pnpm build:ui`, and then this with `--features tauri/custom-protocol`. It
//! needs xdotool, and a window manager that gives the window the keyboard.

#![cfg(target_os = "linux")]

mod app;
mod user_input;
mod web_app;
mod xdotool;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use gtk::{Clipboard, gdk, glib};
use zulip_desktop_core::ServerUrl;

use crate::{
    app::{App, Data},
    user_input::act,
};

const TIMEOUT: Duration = Duration::from_secs(60);
/// Between two tries. The app may still start.
const INTERVAL: Duration = Duration::from_secs(2);

const PAGE: &str = r#"<!DOCTYPE html>
<img
    style="position: fixed; inset: 0; width: 100%; height: 100%"
    src="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=="
/>
"#;

/// Opens the menu of the picture in the middle of the window.
const OPEN_MENU: [&str; 11] = [
    "key",
    "Escape",
    "getactivewindow",
    "mousemove",
    "--window",
    "%1",
    "--polar",
    "0",
    "0",
    "click",
    "3",
];
/// Chooses "Copy Image", the third item. The menu opens at the pointer.
const COPY_PICTURE: [&str; 5] = ["mousemove_relative", "40", "66", "click", "1"];

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn other_programs_get_a_copied_picture() {
    gtk::init().unwrap();
    let kinds = copied_kinds();
    let (listener, address) = app::listen().unwrap();
    let settings = web_app::server_settings(&address);
    app::serve(listener, move |path| match path {
        "/" => Some(PAGE.to_owned()),
        "/api/v1/server_settings" => Some(settings.clone()),
        _ => None,
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let app = App::start(data.command(&[])).unwrap();
    let is_time = Rc::new(Cell::new(false));
    // This also ends the wait for the next event.
    glib::timeout_add_local(INTERVAL, {
        let is_time = is_time.clone();
        move || {
            is_time.set(true);
            glib::ControlFlow::Continue
        }
    });

    let start = Instant::now();
    while *kinds.borrow() != ["image/png", "text/html"] {
        assert!(start.elapsed() < TIMEOUT, "copied: {:?}", kinds.borrow());
        if is_time.take() {
            // The menu that the last try has opened.
            act(&app, &COPY_PICTURE).unwrap();
            act(&app, &OPEN_MENU).unwrap();
        }
        gtk::main_iteration();
    }
}

/// The kinds of data that were copied last, without the ones of GTK.
fn copied_kinds() -> Rc<RefCell<Vec<String>>> {
    let last = Rc::new(RefCell::new(Vec::new()));
    Clipboard::get(&gdk::SELECTION_CLIPBOARD).connect_owner_change({
        let last = last.clone();
        move |clipboard, _| {
            let last = last.clone();
            clipboard.request_contents(&gdk::Atom::intern("TARGETS"), move |_, kinds| {
                let kinds = kinds.targets().unwrap_or_default();
                *last.borrow_mut() = kinds
                    .into_iter()
                    .map(|kind| kind.name().to_string())
                    .filter(|name| name.contains('/'))
                    .collect();
            });
        }
    });
    last
}
