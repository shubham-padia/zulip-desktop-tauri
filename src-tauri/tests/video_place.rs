//! Checks that a video in full screen doesn't change the place of the next window.
//!
//! The window gets its size from the system, so this starts the real app. Its
//! window takes the focus.
//!
//! The shell gives the page its place, so it has to be a part of the app. Run
//! `pnpm build:ui`, and then this with `--features tauri/custom-protocol`. It
//! needs xdotool, and a window manager that gives the window the keyboard.

#![cfg(target_os = "linux")]

mod app;
mod web_app;

use std::{
    fs, io,
    process::Command,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);
/// Between two presses of the key. The app may still start.
const INTERVAL: Duration = Duration::from_secs(1);

/// A page can only show a video in full screen after a key or a click.
const PAGE: &str = r#"<!DOCTYPE html>
<script>
    addEventListener("keydown", () => document.documentElement.requestFullscreen());
    addEventListener("resize", () => {
        if (innerHeight === screen.height && document.fullscreenElement !== null) {
            fetch("/video");
        }
    });
</script>
"#;

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn a_video_does_not_change_the_next_window() {
    let (sender, videos) = mpsc::channel();
    let (listener, address) = app::listen().unwrap();
    let settings = web_app::server_settings(&address);
    app::serve(listener, move |path| match path {
        "/" => Some(PAGE.to_owned()),
        "/api/v1/server_settings" => Some(settings.clone()),
        "/video" => {
            // The test stops listening when it has its result.
            let _ = sender.send(());
            Some(String::new())
        }
        _ => None,
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let mut app = App::start(data.command(&[])).unwrap();
    let place = data.folders[0].join("window.json");
    let start = Instant::now();
    while !place.exists() {
        assert!(start.elapsed() < TIMEOUT, "the place was not saved");
        thread::sleep(Duration::from_millis(100));
    }
    loop {
        assert!(start.elapsed() < TIMEOUT, "there was no video");
        press_key(&app).unwrap();
        if videos.recv_timeout(INTERVAL).is_ok() {
            break;
        }
    }
    let before = fs::read_to_string(&place).unwrap();

    // The app saves the place of its window when it quits.
    let process_id = app.process.id().to_string();
    let asked_to_end = Command::new("kill").arg(process_id).status();
    assert!(asked_to_end.unwrap().success());
    assert!(app.process.wait().unwrap().success());

    assert_eq!(fs::read_to_string(&place).unwrap(), before);
}

/// Does nothing if the window in front belongs to another program.
fn press_key(app: &App) -> io::Result<()> {
    let owner = xdotool(&["getactivewindow", "getwindowpid"])?;
    if owner.trim() == app.process.id().to_string() {
        xdotool(&["key", "q"])?;
    }
    Ok(())
}

fn xdotool(arguments: &[&str]) -> io::Result<String> {
    let output = Command::new("xdotool").args(arguments).output()?;
    String::from_utf8(output.stdout).map_err(io::Error::other)
}
