use std::error::Error;

use enigo::{Direction, Enigo, Keyboard};

use super::Key;
use crate::{app::App, front};

/// Gives the window of the app the keyboard.
pub(crate) fn give_to(app: &App) -> Result<(), Box<dyn Error>> {
    let mut user = Enigo::new(&enigo::Settings::default())?;
    front::bring(app, &mut user)?;
    Ok(())
}

pub(crate) fn press(key: Key) -> Result<(), Box<dyn Error>> {
    let key = match key {
        Key::Unused => enigo::Key::F24,
        Key::F6 => enigo::Key::F6,
    };
    let mut user = Enigo::new(&enigo::Settings::default())?;
    user.key(key, Direction::Click)?;
    Ok(())
}
