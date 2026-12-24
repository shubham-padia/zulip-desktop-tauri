//! Keeps the pages of organizations away from the user's files on Linux.
//!
//! `WebKitGTK` 4.1 only isolates its processes if the app asks for that. The
//! other systems always do it. Without it, a page that takes control of its
//! process can read and change everything that the user can.

use std::{
    env,
    ffi::OsStr,
    io,
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
};

use tauri::utils::{config::BundleType, platform::bundle_type};

/// `WebKitGTK` reads this when it starts, and wry has no option for it.
pub(crate) const VARIABLE: &str = "WEBKIT_FORCE_SANDBOX";
/// Every other value turns the sandbox off.
const ON: &str = "1";
/// The user can set this if no page opens with the sandbox. For `WebKitGTK`, it
/// counts more than the other variable.
pub(crate) const OFF_VARIABLE: &str = "WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS";
/// `WebKitGTK` starts these from here.
const PROGRAMS: [&str; 2] = ["/usr/bin/bwrap", "/usr/bin/xdg-dbus-proxy"];

/// Starts the app again with the sandbox, unless it is on already. Returns why if
/// the app has to go on without it.
///
/// Some systems don't let a program isolate another one. No page would open
/// there with the sandbox.
pub(crate) fn turn_on() -> io::Result<()> {
    if is_turned_off(env::var_os(OFF_VARIABLE).as_deref()) {
        return Err(io::Error::other(format!("{OFF_VARIABLE} is set")));
    }
    if is_on(env::var_os(VARIABLE).as_deref()) {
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
        .env(VARIABLE, ON)
        .exec())
}

/// Tells the log about the result of [`turn_on`], which comes before the log.
pub(crate) fn log_problem(result: &io::Result<()>) {
    if let Err(error) = result {
        log::warn!("The pages are not isolated from the user's files: {error}");
    }
}

fn is_on(value: Option<&OsStr>) -> bool {
    value.is_some_and(|value| value == ON)
}

fn is_turned_off(value: Option<&OsStr>) -> bool {
    value.is_some_and(|value| value != "0")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_value_turns_the_sandbox_on() {
        assert!(is_on(Some(OsStr::new("1"))));
        for value in ["", "0", "2", "yes"] {
            assert!(!is_on(Some(OsStr::new(value))), "{value:?}");
        }
        assert!(!is_on(None));
    }

    #[test]
    fn the_user_can_turn_the_sandbox_off() {
        for value in ["", "1", "yes"] {
            assert!(is_turned_off(Some(OsStr::new(value))), "{value:?}");
        }
        assert!(!is_turned_off(Some(OsStr::new("0"))));
        assert!(!is_turned_off(None));
    }
}
