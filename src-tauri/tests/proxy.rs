//! Checks that the pages and the app use the proxy that the user chose.
//!
//! The web view of each system gets the proxy in its own way, so this starts the
//! real app, which stays hidden.

mod app;

use std::{
    collections::HashSet,
    fs,
    sync::mpsc,
    time::{Duration, Instant},
};

use serde_json::json;
use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);
/// No computer has this name, so only a proxy can answer.
const SERVER: &str = "http://zulip.invalid";
/// What the proxy hears from the page. On macOS, the web view first asks for a
/// tunnel to the server, also without https, and this proxy has none.
const PAGE_REQUEST: &str = if cfg!(target_os = "macos") {
    "zulip.invalid:80"
} else {
    "http://zulip.invalid/from-page"
};

const PAGE: &str = r#"<!DOCTYPE html>
<script>fetch("/from-page");</script>
"#;

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn every_request_goes_through_the_proxy() {
    let (sender, requests) = mpsc::channel();
    let (listener, address) = app::listen().unwrap();
    // A proxy gets whole addresses, not only paths.
    app::serve(listener, move |address| {
        // The test stops listening when it has its result.
        let _ = sender.send(address.to_owned());
        (address == format!("{SERVER}/")).then(|| PAGE.to_owned())
    });
    let data = Data::new(&ServerUrl::from_user_input(SERVER).unwrap()).unwrap();
    let settings = json!({"proxy_mode": "manual", "proxy_rules": address});
    fs::write(data.folders[0].join("settings.json"), settings.to_string()).unwrap();
    let _app = App::start(data.command(&["--hidden"])).unwrap();

    let mut missing = HashSet::from([
        PAGE_REQUEST.to_owned(),
        format!("{SERVER}/api/v1/server_settings"),
    ]);
    let start = Instant::now();
    while !missing.is_empty() {
        assert!(start.elapsed() < TIMEOUT, "no request for {missing:?}");
        if let Ok(request) = requests.recv_timeout(Duration::from_secs(1)) {
            missing.remove(&request);
        }
    }
}
