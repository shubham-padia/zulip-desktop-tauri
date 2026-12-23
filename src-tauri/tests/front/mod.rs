//! A window that gets the mouse and the keyboard.

use std::error::Error;

use enigo::{Button, Coordinate, Direction, Enigo, Mouse};
use winsafe::{HwndPlace, POINT, RECT, SIZE, co};

use crate::{app::App, window};

/// Puts the window of the app in front, and returns its place.
///
/// Windows can leave another program in front, because no person started the
/// app. That program can also cover the window.
///
/// This clicks on the title bar, which doesn't give the keyboard to the page.
pub(crate) fn bring(app: &App, user: &mut Enigo) -> Result<RECT, Box<dyn Error>> {
    let window = window::find(app)?.ok_or("the app has no window")?;
    // Unlike the focus, any program can ask for this.
    window.SetWindowPos(
        HwndPlace::Place(co::HWND_PLACE::TOPMOST),
        POINT::default(),
        SIZE::default(),
        co::SWP::NOMOVE | co::SWP::NOSIZE | co::SWP::NOACTIVATE,
    )?;
    let place = window.GetWindowRect()?;
    let middle = i32::midpoint(place.left, place.right);
    user.move_mouse(middle, place.top + 15, Coordinate::Abs)?;
    user.button(Button::Left, Direction::Click)?;
    Ok(place)
}
