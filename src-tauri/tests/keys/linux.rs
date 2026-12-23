use std::{io, process::Command};

use super::Key;
use crate::app::App;

/// Gives the window of the app the keyboard.
pub(crate) fn give_to(app: &App) -> io::Result<()> {
    let process_id = app.process.id().to_string();
    xdotool(&[
        "search",
        "--sync",
        "--onlyvisible",
        "--pid",
        &process_id,
        "windowfocus",
    ])
}

pub(crate) fn press(key: Key) -> io::Result<()> {
    // With the names F9 and F6, xdotool also presses Alt on Ubuntu 26.04.
    let code = match key {
        Key::Unused => "75",
        Key::F6 => "72",
    };
    xdotool(&["key", code])
}

fn xdotool(arguments: &[&str]) -> io::Result<()> {
    let status = Command::new("xdotool").args(arguments).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("xdotool {arguments:?}: {status}")))
    }
}
