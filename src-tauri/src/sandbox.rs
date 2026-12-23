//! Keeps the pages of organizations away from the user's files on Linux.
//!
//! `WebKitGTK` 4.1 only isolates its processes if the app asks for that. The
//! other systems always do it. Without it, a page that takes control of its
//! process can read and change everything that the user can.

use std::{
    env, io,
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
};

use tauri::utils::{config::BundleType, platform::bundle_type};

/// `WebKitGTK` reads this when it starts, and wry has no option for it.
pub(crate) const VARIABLE: &str = "WEBKIT_FORCE_SANDBOX";
/// `WebKitGTK` starts these from here.
const PROGRAMS: [&str; 2] = ["/usr/bin/bwrap", "/usr/bin/xdg-dbus-proxy"];

/// Starts the app again with the sandbox, unless it is on already. Returns why if
/// the app has to go on without it.
///
/// Some systems don't let a program isolate another one. No page would open
/// there with the sandbox.
pub(crate) fn turn_on() -> io::Result<()> {
    if env::var_os(VARIABLE).is_some() {
        return Ok(());
    }
    // The AppImage has its own copy of WebKitGTK, in a folder that the sandbox
    // doesn't show to it.
    if bundle_type() == Some(BundleType::AppImage) {
        return Err(io::Error::other("the AppImage can't use the sandbox"));
    }
    if !is_possible() {
        return Err(io::Error::other("the system doesn't allow the sandbox"));
    }
    // This only returns if it fails.
    Err(Command::new(env::current_exe()?)
        .args(env::args_os().skip(1))
        .env(VARIABLE, "1")
        .exec())
}

/// Tells the log about the result of [`turn_on`], which comes before the log.
pub(crate) fn log_problem(result: &io::Result<()>) {
    if let Err(error) = result {
        log::warn!("The pages are not isolated from the user's files: {error}");
    }
}

/// Tries what `WebKitGTK` does for each page.
fn is_possible() -> bool {
    PROGRAMS.iter().all(|program| Path::new(program).exists())
        && Command::new(PROGRAMS[0])
            .args(["--unshare-all", "--ro-bind", "/", "/"])
            .args(["--proc", "/proc", "--dev", "/dev", "/bin/true"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
}
