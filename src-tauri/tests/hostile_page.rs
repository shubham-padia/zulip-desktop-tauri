//! Checks what a page may not do to the rest of the app.
//!
//! This depends on the system's web view, so it starts the real app. The app
//! stays hidden.

mod app;

use std::{sync::mpsc, time::Duration};

use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);

const PAGE: &str = r#"<!DOCTYPE html>
<script>
    const is_linux = navigator.userAgent.includes("Linux");
    setInterval(() => {
        window.close();
        // The page would stop here while a dialog is open. On Windows, that opens
        // inside the page, so nobody sees it.
        if (!navigator.userAgent.includes("Windows")) {
            window.print();
        }
        // The other systems would show all of these on the screen.
        for (let i = 0; is_linux && i < 20; i++) {
            electron_bridge.new_notification("Hello", {}, () => true);
        }
        fetch("/still-here");
    }, 100);
</script>
"#;

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn a_page_cannot_stop_the_app() {
    let (sender, requests) = mpsc::channel();
    let (listener, address) = app::listen().unwrap();
    app::serve(listener, move |path| {
        // The test stops listening when it has its result.
        let _ = sender.send(path.to_owned());
        (path == "/").then(|| PAGE.to_owned())
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let _app = App::start(data.command(&["--hidden"])).unwrap();

    // Each of the two pages could ask a few times before it closes, and for a
    // while before the app has too many files open.
    let mut count = 0;
    while count < 100 {
        if requests.recv_timeout(TIMEOUT).unwrap() == "/still-here" {
            count += 1;
        }
    }
}
