//! Checks that the user can load a page again that doesn't respond anymore, and
//! that the app doesn't take another page for one.
//!
//! `WebKitGTK` tells the app about such a page once the user does something in it,
//! so this starts the real app. The shell shows the page, so it has to be a part
//! of the app. Run `pnpm build:ui`, and then this with
//! `--features tauri/custom-protocol` and `--test-threads=1`. It needs xdotool.

#![cfg(target_os = "linux")]

mod app;
mod web_app;

use std::{
    error::Error,
    io,
    process::Command,
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);
/// `WebKitGTK` waits 3 seconds for a page to handle a key.
const LONGER_THAN_WEBKIT_WAITS: Duration = Duration::from_secs(6);
/// The page does something once, and then tells the server about each key.
const PAGE: &str = r#"<!DOCTYPE html>
<script>
    fetch("/loaded");
    const act = () => { ACTION };
    let has_acted = false;
    addEventListener("keydown", async () => {
        if (has_acted) {
            fetch("/key");
            return;
        }
        has_acted = true;
        await fetch("/acts");
        act();
    });
</script>
"#;

struct OpenPage {
    /// What the pages asked the server for.
    requests: Receiver<String>,
    _app: App,
    _data: Data,
}

impl OpenPage {
    /// Opens the app, and presses a key in a page that then does something.
    fn with_action(action: &str) -> Result<Self, Box<dyn Error>> {
        let page = PAGE.replace("ACTION", action);
        let (listener, address) = app::listen()?;
        let settings = web_app::server_settings(&address);
        let (sender, requests) = mpsc::channel();
        app::serve(listener, move |path| {
            // The test stops listening when it has its result.
            let _ = sender.send(path.to_owned());
            match path {
                "/" => Some(page.clone()),
                "/api/v1/server_settings" => Some(settings.clone()),
                "/loaded" | "/acts" | "/key" => Some(String::new()),
                _ => None,
            }
        });
        let data = Data::new(&ServerUrl::from_user_input(&address)?)?;
        let app = App::start(data.command(&[]))?;
        // One for each account. Later, this would look like a page that loads again.
        for _ in 0..2 {
            while requests.recv_timeout(TIMEOUT)? != "/loaded" {}
        }
        let process_id = app.process.id().to_string();
        let give_keyboard = ["search", "--sync", "--onlyvisible", "--pid", &process_id];
        xdotool(&[&give_keyboard[..], &["windowfocus"]].concat())?;

        let page = Self {
            requests,
            _app: app,
            _data: data,
        };
        page.press_until(&["a"], "/acts")?;
        // WebKitGTK waits for the page to handle this one.
        thread::sleep(Duration::from_millis(500));
        xdotool(&["key", "a"])?;
        Ok(page)
    }

    /// Presses keys again and again, until a page asks for a path.
    fn press_until(&self, keys: &[&str], path: &str) -> io::Result<()> {
        let start = Instant::now();
        while start.elapsed() < TIMEOUT {
            xdotool(&[&["key"], keys].concat())?;
            while let Ok(request) = self.requests.recv_timeout(Duration::from_secs(1)) {
                if request == path {
                    return Ok(());
                }
            }
        }
        Err(io::Error::other(format!("no page asked for {path}")))
    }

    /// Answers a question of the page after a while. Another page in its place
    /// would not get the keys.
    fn answer_late(&self) -> io::Result<()> {
        thread::sleep(LONGER_THAN_WEBKIT_WAITS);
        xdotool(&["key", "Escape"])?;
        self.press_until(&["a"], "/key")
    }
}

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn a_page_that_hangs_can_load_again() {
    let page = OpenPage::with_action("for (;;);").unwrap();
    page.press_until(&["a", "ctrl+r"], "/loaded").unwrap();
}

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn a_page_that_hangs_for_a_while_comes_back() {
    let page = OpenPage::with_action(
        "const end = performance.now() + 8000;
        while (performance.now() < end);",
    )
    .unwrap();
    page.press_until(&["a"], "/key").unwrap();
}

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn a_page_can_wait_for_an_answer() {
    let page = OpenPage::with_action(r#"confirm("Are you sure?");"#).unwrap();
    page.answer_late().unwrap();
}

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn a_page_can_ask_before_the_user_leaves_it() {
    let page = OpenPage::with_action(
        r#"addEventListener("beforeunload", (event) => event.preventDefault());
        location = "/other";"#,
    )
    .unwrap();
    page.answer_late().unwrap();
}

fn xdotool(arguments: &[&str]) -> io::Result<()> {
    let status = Command::new("xdotool").args(arguments).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("xdotool {arguments:?}: {status}")))
    }
}
