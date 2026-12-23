//! The mouse, the keyboard and the windows of X11.

use std::{io, process::Command};

/// Returns what the program writes. That is empty if it finds nothing.
pub(crate) fn run(arguments: &[&str]) -> io::Result<String> {
    let output = Command::new("xdotool").args(arguments).output()?;
    String::from_utf8(output.stdout).map_err(io::Error::other)
}
