//! Checks that the keyboard reaches the page that the user sees, and that the
//! shortcuts of the menu work there.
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
    error::Error,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use arboard::Clipboard;
use enigo::{Direction, Enigo, InputResult, Key, Keyboard};
use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);
/// Between two presses of the key.
const INTERVAL: Duration = Duration::from_secs(1);
/// How long a person can hold a key down.
const LONG_PRESS: Duration = Duration::from_millis(150);
/// The page gets the focus a few times while the app starts.
const MOST_FOCUS_EVENTS: usize = 20;

const PAGE: &str = r#"<!DOCTYPE html>
<input>
<input autofocus>
<script>
    document.querySelector("input").addEventListener("focus", () => fetch("/first_field"));
    addEventListener("focus", () => fetch("/focus"));
    addEventListener("keydown", ({key}) => fetch(`/key/${key}`));
    // After going back, the web view would take the answer from its cache.
    addEventListener("pageshow", () => fetch("/shown", {cache: "no-store"}));
    // Some organizations log in through another site.
    addEventListener("keydown", ({key}) => {
        if (key === "F23") {
            location.href = "LOGIN_SITE";
        }
    });
    // Like the web app while the user writes a message, but only once.
    let is_formatted = false;
    document.addEventListener("keydown", (event) => {
        if (event.ctrlKey && event.key === "C" && !is_formatted) {
            event.preventDefault();
            is_formatted = true;
            void fetch("/formatted");
        }
    });
</script>
"#;

const LOGIN_PAGE: &str = r#"<!DOCTYPE html>
<input autofocus>
<script>
    addEventListener("pageshow", () => fetch("/shown"));
</script>
"#;

#[test]
#[ignore = "it opens the app, and takes the focus and the mouse"]
fn the_page_keeps_the_keyboard_except_for_shortcuts() {
    let (sender, events) = mpsc::channel();
    let (load_sender, loads) = mpsc::channel();
    let (shown_sender, shown) = mpsc::channel();
    let (listener, address) = app::listen().unwrap();
    let settings = web_app::server_settings(&address);
    let (login_sender, logins) = mpsc::channel();
    let (login_listener, login_site) = app::listen().unwrap();
    app::serve(login_listener, move |path| match path {
        "/" => Some(LOGIN_PAGE.to_owned()),
        "/shown" => {
            // The test stops listening when it has its result.
            let _ = login_sender.send(());
            Some(String::new())
        }
        _ => None,
    });
    let page = PAGE.replace("LOGIN_SITE", &login_site);
    app::serve(listener, move |path| match path {
        "/" => {
            // The test stops listening when it has its result.
            let _ = load_sender.send(());
            Some(page.clone())
        }
        "/shown" => {
            let _ = shown_sender.send(());
            Some(String::new())
        }
        "/focus" | "/key/F24" | "/first_field" | "/formatted" => {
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

    press_ctrl_shift_c(&mut user).unwrap();
    while events.recv_timeout(TIMEOUT).unwrap() != "/formatted" {}
    // The page has no use for it anymore, so the menu gets it.
    let mut clipboard = Clipboard::new().unwrap();
    copy_address(&mut user, &mut clipboard, &address).unwrap();

    // There are two organizations, so the second time leads back.
    for _ in 0..2 {
        user.key(Key::Control, Direction::Press).unwrap();
        user.key(Key::Tab, Direction::Press).unwrap();
        thread::sleep(LONG_PRESS);
        user.key(Key::Tab, Direction::Release).unwrap();
        user.key(Key::Control, Direction::Release).unwrap();
        while let Ok(event) = events.recv_timeout(INTERVAL) {
            assert_ne!(event, "/first_field", "the cursor moved to another field");
        }
    }

    // The page of another site can't give the key back, so the menu takes it.
    user.key(Key::F23, Direction::Click).unwrap();
    logins.recv_timeout(TIMEOUT).unwrap();
    copy_address(&mut user, &mut clipboard, &address).unwrap();

    // The web app is back, and can give the key back again.
    while shown.try_recv().is_ok() {}
    user.key(Key::Alt, Direction::Press).unwrap();
    user.key(Key::LeftArrow, Direction::Click).unwrap();
    user.key(Key::Alt, Direction::Release).unwrap();
    shown.recv_timeout(TIMEOUT).unwrap();
    copy_address(&mut user, &mut clipboard, &address).unwrap();

    user.key(Key::Control, Direction::Press).unwrap();
    user.key(Key::W, Direction::Click).unwrap();
    user.key(Key::Control, Direction::Release).unwrap();
    let start = Instant::now();
    while window::find(&app).unwrap().is_some() {
        assert!(
            start.elapsed() < TIMEOUT,
            "the shortcut did not close the window"
        );
        thread::sleep(Duration::from_millis(100));
    }
}

fn copy_address(
    user: &mut Enigo,
    clipboard: &mut Clipboard,
    address: &str,
) -> Result<(), Box<dyn Error>> {
    clipboard.set_text("something else")?;
    let start = Instant::now();
    // Another program can use the clipboard at the same time.
    while !clipboard.get_text().is_ok_and(|text| text == address) {
        assert!(
            start.elapsed() < TIMEOUT,
            "the menu did not copy the address"
        );
        // A page that has just loaded may not have the keyboard yet.
        press_ctrl_shift_c(user)?;
        thread::sleep(INTERVAL);
    }
    Ok(())
}

fn press_ctrl_shift_c(user: &mut Enigo) -> InputResult<()> {
    for (key, direction) in [
        (Key::Control, Direction::Press),
        (Key::Shift, Direction::Press),
        (Key::C, Direction::Click),
        (Key::Shift, Direction::Release),
        (Key::Control, Direction::Release),
    ] {
        user.key(key, direction)?;
    }
    Ok(())
}
