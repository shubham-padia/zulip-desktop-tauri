//! Checks that the user's own CSS changes the pages of organizations.
//!
//! The app adds it with a script, which each web view runs in its own way. So
//! this starts the real app, which stays hidden.

mod app;

use std::{fs, sync::mpsc, time::Duration};

use serde_json::json;
use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);

/// Some editors put a mark at the start of a file. It is not a part of the CSS.
const CSS: &str = "\u{feff}p { width: 123px; }";

/// The page itself allows no other styles.
const PAGE: &str = r#"<!DOCTYPE html>
<meta http-equiv="Content-Security-Policy" content="style-src 'self'">
<p>Hello</p>
<script>
    const paragraph = document.querySelector("p");
    const timer = setInterval(() => {
        if (getComputedStyle(paragraph).width === "123px") {
            clearInterval(timer);
            fetch("/changed");
        }
    }, 100);
</script>
"#;

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn the_css_of_the_user_changes_every_page() {
    let (sender, requests) = mpsc::channel();
    let (listener, address) = app::listen().unwrap();
    app::serve(listener, move |path| {
        // The test stops listening when it has its result.
        let _ = sender.send(path.to_owned());
        (path == "/").then(|| PAGE.to_owned())
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let file = data.folders[0].join("custom.css");
    fs::write(&file, CSS).unwrap();
    fs::write(
        data.folders[0].join("settings.json"),
        json!({"custom_css_file": file}).to_string(),
    )
    .unwrap();
    let _app = App::start(data.command(&["--hidden"])).unwrap();

    let mut changed_count = 0;
    while changed_count < 2 {
        if requests.recv_timeout(TIMEOUT).unwrap() == "/changed" {
            changed_count += 1;
        }
    }
}
