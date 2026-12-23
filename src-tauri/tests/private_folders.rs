//! Checks that other users of the computer can't open the app's folders.
#![cfg(unix)]

mod app;

use std::{fs, os::unix::fs::PermissionsExt, sync::mpsc, time::Duration};

use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn the_folders_of_the_app_are_private() {
    let (sender, requests) = mpsc::channel();
    let (listener, address) = app::listen().unwrap();
    app::serve(listener, move |path| {
        // The test stops listening when it has its result.
        let _ = sender.send(path.to_owned());
        (path == "/").then(String::new)
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let _app = App::start(data.command(&["--hidden"])).unwrap();
    while requests.recv_timeout(TIMEOUT).unwrap() != "/" {}

    // On macOS, the rest is in the system's own place for web views.
    for folder in &data.folders[..2] {
        let mode = fs::metadata(folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{}", folder.display());
    }
}
