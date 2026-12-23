//! Opens addresses, files and folders in the program that the system has for them.

use std::{ffi::OsStr, io};

#[cfg(not(target_os = "linux"))]
pub(crate) fn open(target: impl AsRef<OsStr>) -> io::Result<()> {
    open::that_detached(target)
}

/// The other program doesn't get the variable for the sandbox, because it can use
/// `WebKitGTK` too.
#[cfg(target_os = "linux")]
pub(crate) fn open(target: impl AsRef<OsStr>) -> io::Result<()> {
    use std::{
        os::unix::process::CommandExt,
        process::{Command, Stdio},
        thread,
    };

    use crate::sandbox;

    let start = |mut command: Command| {
        command
            .env_remove(sandbox::VARIABLE)
            // It goes on when the app ends.
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    };
    let mut result = Err(io::ErrorKind::NotFound.into());
    for command in open::commands(target) {
        result = start(command);
        if result.is_ok() {
            break;
        }
    }
    let mut process = result?;
    // Without this, it would stay in the list of processes after its end.
    thread::spawn(move || process.wait());
    Ok(())
}
