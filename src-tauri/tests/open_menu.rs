//! Checks that the menu of an organization opens at the mouse pointer, and that
//! the app quits when the system asks for it while the menu is open. Nothing else
//! runs on the main thread then.
//!
//! The shell opens the menu, so it has to be a part of the app. Run
//! `pnpm build:ui`, and then this with `--features tauri/custom-protocol`. It
//! needs xdotool.

#![cfg(target_os = "linux")]

mod app;
mod xdotool;

use std::{
    io,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data, Page};

const TIMEOUT: Duration = Duration::from_secs(60);
/// The app gives itself ten seconds.
const MOST_QUIT_TIME: Duration = Duration::from_secs(15);
/// How long the menu is open before the app has to quit. The app tries to reach
/// the server again in this time.
const OPEN_TIME: Duration = Duration::from_secs(15);
/// Where the first organization is in the window, at a scale of 100 %.
const ORGANIZATION: [&str; 2] = ["30", "53"];

#[test]
#[ignore = "it opens the app, and takes the mouse"]
fn the_app_quits_while_the_menu_of_an_organization_is_open() {
    let (listener, address) = app::listen().unwrap();
    app::serve(listener, |_| Some(hang_up()));
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let mut app = App::start(data.command(&["--unfocused"])).unwrap();
    let has_window = wait_until(TIMEOUT, || Ok(windows(&app)?.len() == 1)).unwrap();
    assert!(has_window, "the app shows no window");
    open_menu(&app).unwrap();
    thread::sleep(OPEN_TIME);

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

/// What a server sends that has a problem.
const fn hang_up() -> Page {
    Page {
        body: Vec::new(),
        length: 1,
        encoding: None,
        redirect: None,
    }
}

/// Clicks until the menu is there, because the shell may still start.
fn open_menu(app: &App) -> io::Result<()> {
    let windows = windows(app)?;
    let [window] = &windows[..] else {
        return Err(io::Error::other(format!("not one window: {windows:?}")));
    };
    let [x, y] = ORGANIZATION;
    let is_open = wait_until(TIMEOUT, || {
        xdotool::run(&["mousemove", "--window", window, x, y, "click", "3"])?;
        thread::sleep(Duration::from_secs(1));
        let pointer = place(&xdotool::run(&["getmouselocation", "--shell"])?);
        for window in self::windows(app)? {
            // The other new window is the name of the organization.
            if place(&xdotool::run(&["getwindowgeometry", "--shell", &window])?) == pointer {
                return Ok(true);
            }
        }
        Ok(false)
    })?;
    if is_open {
        Ok(())
    } else {
        Err(io::Error::other("no menu opened at the mouse pointer"))
    }
}

/// The lines with the place in what xdotool says.
fn place(output: &str) -> Vec<String> {
    output
        .lines()
        .filter(|line| line.starts_with("X=") || line.starts_with("Y="))
        .map(str::to_owned)
        .collect()
}

/// The visible windows of the app. A menu is one too.
fn windows(app: &App) -> io::Result<Vec<String>> {
    let process_id = app.process.id().to_string();
    let output = xdotool::run(&["search", "--onlyvisible", "--pid", &process_id])?;
    Ok(output.lines().map(str::to_owned).collect())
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
