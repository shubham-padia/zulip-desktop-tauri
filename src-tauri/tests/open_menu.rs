//! Checks that the app quits when the system asks for it while the menu of an
//! organization is open. Nothing else runs on the main thread then.
//!
//! The shell opens the menu, so it has to be a part of the app. Run
//! `pnpm build:ui`, and then this with `--features tauri/custom-protocol`. It
//! needs xdotool.

#![cfg(target_os = "linux")]

mod app;

use std::{
    io,
    process::Command,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);
/// The app gives itself ten seconds.
const MOST_QUIT_TIME: Duration = Duration::from_secs(15);
/// Where the first organization is in the window, at a scale of 100 %.
const ORGANIZATION: [&str; 2] = ["30", "53"];

#[test]
#[ignore = "it opens the app, and takes the mouse"]
fn the_app_quits_while_the_menu_of_an_organization_is_open() {
    let (sender, pages) = mpsc::channel();
    let (listener, address) = app::listen().unwrap();
    app::serve(listener, move |path| {
        (path == "/").then(|| {
            // The test stops listening when it has its result.
            let _ = sender.send(());
            String::new()
        })
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let mut app = App::start(data.command(&["--unfocused"])).unwrap();
    for _ in 0..2 {
        pages.recv_timeout(TIMEOUT).unwrap();
    }
    open_menu(&app).unwrap();

    let process_id = app.process.id().to_string();
    let asked_to_end = Command::new("kill").arg(process_id).status();
    assert!(asked_to_end.unwrap().success());

    let mut status = None;
    wait_until(MOST_QUIT_TIME, || {
        status = app.process.try_wait()?;
        Ok(status.is_some())
    })
    .unwrap();
    // It fails if it ends because it didn't respond.
    assert!(status.is_some_and(|status| status.success()));
}

/// Clicks until the menu is there, because the shell may still start.
fn open_menu(app: &App) -> io::Result<()> {
    let windows = windows(app)?;
    let [window] = &windows[..] else {
        return Err(io::Error::other(format!("not one window: {windows:?}")));
    };
    let [x, y] = ORGANIZATION;
    let is_open = wait_until(TIMEOUT, || {
        xdotool(&["mousemove", "--window", window, x, y, "click", "3"])?;
        thread::sleep(Duration::from_secs(1));
        Ok(self::windows(app)?.len() > 1)
    })?;
    if is_open {
        Ok(())
    } else {
        Err(io::Error::other("the menu did not open"))
    }
}

/// The visible windows of the app. A menu is one too.
fn windows(app: &App) -> io::Result<Vec<String>> {
    let process_id = app.process.id().to_string();
    let output = xdotool(&["search", "--onlyvisible", "--pid", &process_id])?;
    Ok(output.lines().map(str::to_owned).collect())
}

fn xdotool(arguments: &[&str]) -> io::Result<String> {
    let output = Command::new("xdotool").args(arguments).output()?;
    String::from_utf8(output.stdout).map_err(io::Error::other)
}

/// Returns whether the condition came true in time.
fn wait_until(
    timeout: Duration,
    mut condition: impl FnMut() -> io::Result<bool>,
) -> io::Result<bool> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if condition()? {
            return Ok(true);
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok(false)
}
