//! What the user does with the keyboard and the mouse, under X11.

use std::io;

use crate::{app::App, xdotool};

/// Gives xdotool these commands. Does nothing if the window in front belongs to
/// another program.
pub(crate) fn act(app: &App, commands: &[&str]) -> io::Result<()> {
    let owner = xdotool::run(&["getactivewindow", "getwindowpid"])?;
    if owner.trim() == app.process.id().to_string() {
        xdotool::run(commands)?;
    }
    Ok(())
}
