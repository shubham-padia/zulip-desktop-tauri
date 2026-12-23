//! A window that gets the mouse and the keyboard.

use std::{error::Error, thread, time::Duration};

use enigo::{Button, Coordinate, Direction, Enigo, Mouse};
use winsafe::{HWND, POINT, RECT, co};

use crate::{app::App, window};

/// How many windows can lie on top of each other.
const MOST_WINDOWS: usize = 10;

/// Gives the window of the app the keyboard, and returns its place.
///
/// Windows can leave another program in front, because no person started the
/// app.
///
/// This clicks on the title bar, which doesn't give the keyboard to the page.
pub(crate) fn bring(app: &App, user: &mut Enigo) -> Result<RECT, Box<dyn Error>> {
    let place = find(app)?.GetWindowRect()?;
    let middle = i32::midpoint(place.left, place.right);
    click(
        app,
        user,
        POINT {
            x: middle,
            y: place.top + 15,
        },
    )?;
    Ok(place)
}

/// Clicks on a place of the screen that belongs to the window of the app.
///
/// This minimizes the windows of other programs that cover the place. On
/// GitHub's computers, that can be a terminal.
pub(crate) fn click(app: &App, user: &mut Enigo, place: POINT) -> Result<(), Box<dyn Error>> {
    press(app, user, place, Button::Left)
}

/// Clicks with one of the buttons, as `click` does.
pub(crate) fn press(
    app: &App,
    user: &mut Enigo,
    place: POINT,
    button: Button,
) -> Result<(), Box<dyn Error>> {
    let window = find(app)?;
    for _ in 0..MOST_WINDOWS {
        let on_top = HWND::WindowFromPoint(place)
            .and_then(|part| part.GetAncestor(co::GA::ROOT))
            .ok_or("no window is there")?;
        if on_top.ptr() == window.ptr() {
            user.move_mouse(place.x, place.y, Coordinate::Abs)?;
            user.button(button, Direction::Click)?;
            return Ok(());
        }
        on_top.ShowWindow(co::SW::MINIMIZE);
        // Windows moves it away in steps.
        thread::sleep(Duration::from_millis(500));
    }
    Err("another window covers the app".into())
}

fn find(app: &App) -> Result<HWND, Box<dyn Error>> {
    Ok(window::find(app)?.ok_or("the app has no window")?)
}
