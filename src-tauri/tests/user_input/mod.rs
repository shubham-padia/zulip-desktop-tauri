//! What the user does with the keyboard and the mouse, under X11.

use std::{io, process::Command};

use crate::app::App;

/// Gives xdotool these commands. Does nothing if the window in front belongs to
/// another program.
pub(crate) fn act(app: &App, commands: &[&str]) -> io::Result<()> {
    let owner = xdotool(&["getactivewindow", "getwindowpid"])?;
    if owner.trim() == app.process.id().to_string() {
        xdotool(commands)?;
    }
    Ok(())
}

pub(crate) fn xdotool(arguments: &[&str]) -> io::Result<String> {
    let output = Command::new("xdotool").args(arguments).output()?;
    String::from_utf8(output.stdout).map_err(io::Error::other)
}
