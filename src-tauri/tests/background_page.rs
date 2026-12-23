//! Checks that a page in the background doesn't take the keyboard, when it loads
//! or after it crashed.
//!
//! The shell gives the page its place, so it has to be a part of the app. Run
//! `pnpm build:ui`, and then this with `--features tauri/custom-protocol`. On
//! Linux, it needs xdotool.

#![cfg(any(target_os = "linux", windows))]

mod app;
#[cfg(windows)]
mod front;
mod keys;
mod web_app;
mod web_process;
#[cfg(windows)]
mod window;

use std::{
    error::Error,
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    time::{Duration, Instant},
};

use zulip_desktop_core::ServerUrl;

use crate::{
    app::{App, Data},
    keys::Key,
};

const TIMEOUT: Duration = Duration::from_secs(60);
/// How long a key can take to reach a page.
const LONGEST_WAIT: Duration = Duration::from_secs(3);
/// How often to press a key after a change.
const PRESSES: usize = 3;

/// It has a text field that asks for the keyboard, like the web app. A page that
/// is told so works all the time, to be found among the others.
const PAGE: &str = r#"<!DOCTYPE html>
<title>Zulip</title>
<textarea autofocus></textarea>
<script>
    fetch("/loaded");
    const report = (text) => fetch(`/${text}/${document.visibilityState}`);
    addEventListener("keydown", () => report("key"));
    const timer = setInterval(async () => {
        const order = await report("order");
        if ((await order.text()) === "work") {
            clearInterval(timer);
            new Worker(URL.createObjectURL(new Blob(["while (true);"])));
        }
    }, 500);
</script>
"#;

#[derive(Clone, Copy, Eq, PartialEq)]
enum HasKeyboard {
    /// The page that the user sees.
    Page,
    Other,
}

struct Server {
    address: String,
    events: Receiver<String>,
    /// Whether the next page in the background has to work all the time.
    wants_work: Arc<AtomicBool>,
}

impl Server {
    fn start() -> io::Result<Self> {
        let (sender, events) = mpsc::channel();
        let wants_work = Arc::new(AtomicBool::new(false));
        let gives_work = wants_work.clone();
        let (listener, address) = app::listen()?;
        let settings = web_app::server_settings(&address);
        app::serve(listener, move |path| match path {
            "/" => Some(PAGE.to_owned()),
            "/api/v1/server_settings" => Some(settings.clone()),
            "/order/hidden" if gives_work.swap(false, Ordering::Relaxed) => Some("work".to_owned()),
            "/loaded" | "/key/hidden" | "/key/visible" => {
                // The test stops listening when it has its result.
                let _ = sender.send(path.to_owned());
                Some(String::new())
            }
            _ => None,
        });
        Ok(Self {
            address,
            events,
            wants_work,
        })
    }

    /// Opens the app with its two accounts, and gives it the keyboard.
    fn open_app(&self) -> Result<(App, Data), Box<dyn Error>> {
        let data = Data::new(&ServerUrl::from_user_input(&self.address)?)?;
        let app = App::start(data.command(&[]))?;
        for _ in 0..2 {
            self.wait_for_load()?;
        }
        keys::give_to(&app)?;
        Ok((app, data))
    }

    fn wait_for_load(&self) -> Result<(), RecvTimeoutError> {
        while self.events.recv_timeout(TIMEOUT)? != "/loaded" {}
        Ok(())
    }

    /// Ends the process of the page in the background, which then loads again.
    fn crash_background_page(&self) -> Result<(), Box<dyn Error>> {
        self.wants_work.store(true, Ordering::Relaxed);
        web_process::end_busy()?;
        // `WebView2` shows a page with a button for that instead.
        if !cfg!(windows) {
            self.wait_for_load()?;
        }
        Ok(())
    }

    /// Presses a key until it reaches the page, or doesn't any more.
    fn press_until(&self, expected: HasKeyboard) -> Result<(), Box<dyn Error>> {
        let start = Instant::now();
        while start.elapsed() < TIMEOUT {
            keys::press(Key::Unused)?;
            let has_keyboard = if self.reaches_page()? {
                HasKeyboard::Page
            } else {
                HasKeyboard::Other
            };
            if has_keyboard == expected {
                return Ok(());
            }
        }
        Err("the keyboard did not get there".into())
    }

    /// Presses a key a few times, and returns how often it reached the page.
    fn press_keys(&self) -> Result<usize, Box<dyn Error>> {
        let mut count = 0;
        for _ in 0..PRESSES {
            keys::press(Key::Unused)?;
            count += usize::from(self.reaches_page()?);
        }
        Ok(count)
    }

    /// Whether the key that was just pressed reaches the page.
    fn reaches_page(&self) -> Result<bool, Box<dyn Error>> {
        let end = Instant::now() + LONGEST_WAIT;
        while let Ok(event) = self
            .events
            .recv_timeout(end.saturating_duration_since(Instant::now()))
        {
            match event.as_str() {
                "/key/visible" => return Ok(true),
                "/key/hidden" => return Err("a page in the background got a key".into()),
                _ => {}
            }
        }
        Ok(false)
    }
}

/// `WebView2` doesn't load a page again after a crash, so each place needs a new
/// start of the app.
#[test]
#[ignore = "it opens the app, and takes the focus and the mouse"]
fn a_page_in_the_background_leaves_the_keyboard_alone() {
    leaves_it_to_the_page().unwrap();
    leaves_it_to_the_list_of_organizations().unwrap();
    leaves_it_to_another_program().unwrap();
}

fn leaves_it_to_the_page() -> Result<(), Box<dyn Error>> {
    let server = Server::start()?;
    let (_app, _data) = server.open_app()?;
    server.press_until(HasKeyboard::Page)?;

    server.crash_background_page()?;

    assert_eq!(server.press_keys()?, PRESSES);
    Ok(())
}

fn leaves_it_to_the_list_of_organizations() -> Result<(), Box<dyn Error>> {
    let server = Server::start()?;
    let (_app, _data) = server.open_app()?;
    server.press_until(HasKeyboard::Page)?;
    keys::press(Key::F6)?;
    server.press_until(HasKeyboard::Other)?;

    server.crash_background_page()?;

    assert_eq!(server.press_keys()?, 0, "the page took the keyboard");
    // This only works in the list.
    keys::press(Key::F6)?;
    server.press_until(HasKeyboard::Page)
}

/// The other program is the app with other data.
fn leaves_it_to_another_program() -> Result<(), Box<dyn Error>> {
    let server = Server::start()?;
    let (_app, _data) = server.open_app()?;
    let other_server = Server::start()?;
    let (_other_app, _other_data) = other_server.open_app()?;
    other_server.press_until(HasKeyboard::Page)?;

    server.crash_background_page()?;

    assert_eq!(other_server.press_keys()?, PRESSES);
    Ok(())
}
