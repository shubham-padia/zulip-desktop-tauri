//! Checks that the app starts when it can't write its logs, for example because
//! the folder belongs to someone else.

mod app;
mod empty_pages;

use std::{fs, time::Duration};

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn the_app_starts_without_a_log_file() {
    let (url, pages) = empty_pages::serve().unwrap();
    let data = Data::new(&url).unwrap();
    // A file where the app wants to make the folder for its logs.
    let logs = if cfg!(target_os = "macos") {
        data.folders[1].clone()
    } else {
        fs::create_dir_all(&data.folders[1]).unwrap();
        data.folders[1].join("logs")
    };
    fs::write(logs, "").unwrap();
    let _app = App::start(data.command(&["--hidden"])).unwrap();

    pages.recv_timeout(TIMEOUT).unwrap();
}
