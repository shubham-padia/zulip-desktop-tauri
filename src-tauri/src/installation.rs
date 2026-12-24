//! Finds out how this copy of the app can be replaced.

#[cfg(windows)]
use std::env;
use std::path::Path;

#[cfg(unix)]
use rustix::{
    fs::{Access, access},
    io::Errno,
};
#[cfg(target_os = "linux")]
use tauri::Manager;
use tauri::{
    AppHandle, Config,
    utils::{config::BundleType, platform},
};
#[cfg(windows)]
use winsafe::GetDiskFreeSpaceEx;
use zulip_desktop_core::Installation;

use crate::updates;

/// Several times what the app and the temporary files of the installer need.
#[cfg(windows)]
const LEAST_FREE_SPACE: u64 = 200 * 1024 * 1024;

/// Whether the system's package manager installs new versions of the app.
///
/// A copy that a developer built doesn't come from a package manager either.
pub(crate) fn is_left_to_package_manager(config: &Config) -> bool {
    updates::is_configured(config) && !can_replace_itself()
}

fn can_replace_itself() -> bool {
    matches!(
        platform::bundle_type(),
        Some(BundleType::App | BundleType::AppImage | BundleType::Msi | BundleType::Nsis)
    )
}

/// The answer can change while the app runs, because the user can move it.
pub(crate) fn find(app: &AppHandle) -> Installation {
    if can_replace_itself() {
        find_own(app)
    } else {
        Installation::PackageManager
    }
}

/// The app is a folder, which the update takes the place of.
#[cfg(target_os = "macos")]
fn find_own(_app: &AppHandle) -> Installation {
    let program = std::env::current_exe().unwrap_or_default();
    let bundle = program
        .ancestors()
        .find(|path| path.extension().is_some_and(|extension| extension == "app"));
    match bundle {
        Some(bundle) => check_folders(&[bundle.parent().unwrap_or(bundle), bundle]),
        None => Installation::Manual,
    }
}

/// The app is one file, which the update takes the place of. Nothing asks for a
/// password if that is not allowed.
#[cfg(target_os = "linux")]
fn find_own(app: &AppHandle) -> Installation {
    let app_image = app.env().appimage.unwrap_or_default();
    match Path::new(&app_image)
        .parent()
        .map(|folder| check_folders(&[folder]))
    {
        Some(Installation::Automatic) => Installation::Automatic,
        _ => Installation::Manual,
    }
}

/// The `.exe` installs the app for one user, and the `.msi` for all of them.
#[cfg(windows)]
fn find_own(_app: &AppHandle) -> Installation {
    if matches!(platform::bundle_type(), Some(BundleType::Msi)) {
        Installation::WithPermission
    } else {
        Installation::Automatic
    }
}

/// Whether an update can be installed without a risk for the app.
///
/// The installer for Windows writes over the old program. If the disk is full by
/// then, the app doesn't start anymore.
#[cfg(windows)]
pub(crate) fn has_enough_space() -> bool {
    let program = env::current_exe().unwrap_or_default();
    [program.parent(), Some(&env::temp_dir())]
        .into_iter()
        .flatten()
        // The installer can still find out what this can't.
        .all(|folder| free_space(folder).is_none_or(|space| space >= LEAST_FREE_SPACE))
}

/// The updater only replaces the app when the new one is complete.
#[cfg(unix)]
pub(crate) const fn has_enough_space() -> bool {
    true
}

#[cfg(windows)]
fn free_space(folder: &Path) -> Option<u64> {
    let mut space = 0;
    GetDiskFreeSpaceEx(Some(folder.to_str()?), Some(&mut space), None, None).ok()?;
    Some(space)
}

#[cfg(unix)]
fn check_folders(folders: &[&Path]) -> Installation {
    let errors = folders
        .iter()
        .filter_map(|folder| access(*folder, Access::WRITE_OK).err());
    errors.fold(Installation::Automatic, |installation, error| {
        // A password doesn't help with other errors. For example, nobody can
        // write to a disk image, or to the copy that macOS makes of an app that
        // the user hasn't moved out of the folder for downloads.
        if error == Errno::ACCESS && installation != Installation::Manual {
            Installation::WithPermission
        } else {
            Installation::Manual
        }
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_folder_of_the_user_can_be_changed() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(check_folders(&[folder.path()]), Installation::Automatic);
        let missing = folder.path().join("missing");
        assert_eq!(
            check_folders(&[folder.path(), &missing]),
            Installation::Manual
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_administrator_can_change_the_folders_of_the_system() {
        assert_eq!(
            check_folders(&[Path::new("/Library")]),
            Installation::WithPermission
        );
        // Except for those that come with macOS.
        for folders in [
            ["/System/Applications", "/Library"],
            ["/Library", "/System/Applications"],
        ] {
            assert_eq!(check_folders(&folders.map(Path::new)), Installation::Manual);
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn only_a_folder_that_exists_has_free_space() {
        let folder = tempfile::tempdir().unwrap();
        assert!(free_space(folder.path()).unwrap() > 0);
        assert_eq!(free_space(&folder.path().join("missing")), None);
    }
}
