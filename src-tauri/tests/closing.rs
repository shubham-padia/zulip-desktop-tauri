//! Checks what happens when the user closes the window. The app goes on, so that
//! they still hear of new messages, unless they chose something else.
//!
//! This takes the focus. It needs xdotool, and a window manager that gives the
//! window the keyboard.

#![cfg(target_os = "linux")]

mod app;
mod empty_pages;
mod user_input;
mod xdotool;

use std::{
    fs, io, thread,
    time::{Duration, Instant},
};

use serde_json::json;

use crate::{
    app::{App, Data},
    user_input::act,
};

const TIMEOUT: Duration = Duration::from_secs(60);

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn closing_the_window_hides_it_or_quits_the_app() {
    let (url, _pages) = empty_pages::serve().unwrap();
    let data = Data::new(&url).unwrap();
    let mut app = App::start(data.command(&[])).unwrap();
    close_window(&app).unwrap();

    // The app still runs, so this only shows its window again.
    let mut second = App::start(data.command(&[])).unwrap();
    assert!(second.process.wait().unwrap().success());
    wait_until("the window did not come back", || has_window(&app)).unwrap();
    assert!(app.process.try_wait().unwrap().is_none());
    drop(app);

    let settings = json!({"quit_on_close": true}).to_string();
    fs::write(data.folders[0].join("settings.json"), settings).unwrap();
    let mut app = App::start(data.command(&[])).unwrap();
    close_window(&app).unwrap();
    wait_until("the app did not quit", || {
        Ok(app
            .process
            .try_wait()?
            .is_some_and(|status| status.success()))
    })
    .unwrap();
}

fn close_window(app: &App) -> io::Result<()> {
    wait_until("no window opened", || has_window(app))?;
    wait_until("the window stayed", || {
        act(app, &["key", "ctrl+w"])?;
        Ok(!has_window(app)?)
    })
}

fn has_window(app: &App) -> io::Result<bool> {
    let process_id = app.process.id().to_string();
    let windows = xdotool::run(&["search", "--onlyvisible", "--pid", &process_id])?;
    Ok(!windows.is_empty())
}

fn wait_until(problem: &str, mut condition: impl FnMut() -> io::Result<bool>) -> io::Result<()> {
    let start = Instant::now();
    while !condition()? {
        if start.elapsed() > TIMEOUT {
            return Err(io::Error::other(problem.to_owned()));
        }
        thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}
