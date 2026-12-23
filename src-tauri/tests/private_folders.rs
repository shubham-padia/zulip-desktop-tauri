//! Checks that other users of the computer can't open the app's folders.
#![cfg(unix)]

mod app;
mod empty_pages;

use std::{fs, os::unix::fs::PermissionsExt, time::Duration};

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn the_folders_of_the_app_are_private() {
    let (url, pages) = empty_pages::serve().unwrap();
    let data = Data::new(&url).unwrap();
    let _app = App::start(data.command(&["--hidden"])).unwrap();
    pages.recv_timeout(TIMEOUT).unwrap();

    // On macOS, the rest is in the system's own place for web views.
    for folder in &data.folders[..2] {
        let mode = fs::metadata(folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{}", folder.display());
    }
}
