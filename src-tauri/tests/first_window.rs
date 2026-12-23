//! Checks that the first window is not larger than the free part of the
//! screen. This needs a small screen, such as the one of GitHub's computers.
#![cfg(windows)]

mod app;
mod empty_pages;
mod window;

use std::time::Duration;

use winsafe::{RECT, co};

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);
// Windows counts the shadow of a window as a part of it.
const SHADOW: i32 = 8;

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn the_first_window_is_not_behind_the_taskbar() {
    let (url, pages) = empty_pages::serve().unwrap();
    let data = Data::new(&url).unwrap();
    let app = App::start(data.command(&["--unfocused"])).unwrap();
    pages.recv_timeout(TIMEOUT).unwrap();

    let window = window::find(&app).unwrap().unwrap();
    let place = window.GetWindowRect().unwrap();
    let screen = window
        .MonitorFromWindow(co::MONITOR::DEFAULTTONEAREST)
        .GetMonitorInfo()
        .unwrap()
        .rcWork;
    assert!(
        place.left >= screen.left - SHADOW
            && place.top >= screen.top
            && place.right <= screen.right + SHADOW
            && place.bottom <= screen.bottom + SHADOW,
        "the window is at {}, and the free part of the screen at {}",
        edges(place),
        edges(screen),
    );
}

fn edges(area: RECT) -> String {
    format!(
        "{}, {}, {}, {}",
        area.left, area.top, area.right, area.bottom
    )
}
