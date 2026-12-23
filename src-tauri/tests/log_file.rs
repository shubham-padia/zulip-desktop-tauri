//! Checks that the app starts when it can't write its logs, for example because
//! the folder belongs to someone else, or because the disk is full.

mod app;
mod empty_pages;

use std::{fs, io, time::Duration};

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn the_app_starts_without_a_log_file() {
    let (url, pages) = empty_pages::serve().unwrap();
    let data = Data::new(&url).unwrap();
    block_log_file(&data).unwrap();
    let _app = App::start(data.command(&["--hidden"])).unwrap();

    pages.recv_timeout(TIMEOUT).unwrap();
}

/// On many desktops, what an app prints goes to a file on the same disk.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "it opens the app, so it needs a display"]
fn the_app_starts_on_a_full_disk() {
    let (url, pages) = empty_pages::serve().unwrap();
    let data = Data::new(&url).unwrap();
    // So the app has something to log.
    block_log_file(&data).unwrap();
    let full_disk = || fs::File::create("/dev/full").unwrap();
    let mut command = data.command(&["--hidden"]);
    command.stdout(full_disk()).stderr(full_disk());
    let _app = App::start(command).unwrap();

    pages.recv_timeout(TIMEOUT).unwrap();
}

/// Puts a file where the app wants to make the folder for its logs.
fn block_log_file(data: &Data) -> io::Result<()> {
    let logs = if cfg!(target_os = "macos") {
        data.folders[1].clone()
    } else {
        fs::create_dir_all(&data.folders[1])?;
        data.folders[1].join("logs")
    };
    fs::write(logs, "")
}
