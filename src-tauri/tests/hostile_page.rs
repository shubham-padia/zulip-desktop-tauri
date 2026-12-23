//! Checks what a page may not do to the rest of the app.
//!
//! This depends on the system's web view, so it starts the real app. The app
//! stays hidden.

mod app;

use std::{sync::mpsc, time::Duration};

use zulip_desktop_core::ServerUrl;

use crate::app::Data;

const TIMEOUT: Duration = Duration::from_secs(60);

const PAGE: &str = r#"<!DOCTYPE html>
<script>
    setInterval(() => {
        window.close();
        fetch("/still-here");
    }, 100);
</script>
"#;

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn a_page_cannot_close_itself() {
    let (sender, requests) = mpsc::channel();
    let address = app::serve(move |path| {
        // The test stops listening when it has its result.
        let _ = sender.send(path.to_owned());
        (path == "/").then(|| PAGE.to_owned())
    })
    .unwrap();
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let _app = data.start_app(&["--hidden"]).unwrap();

    // Each of the two pages could ask a few times before it closes.
    let mut count = 0;
    while count < 40 {
        if requests.recv_timeout(TIMEOUT).unwrap() == "/still-here" {
            count += 1;
        }
    }
}
