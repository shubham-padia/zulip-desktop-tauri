//! Checks that the pages of organizations and the app talk to each other.
//!
//! The script that the app adds to a page, the web view of the system and the app
//! each have a part in this. So this starts the real app, which stays hidden.

mod app;

use std::{
    collections::BTreeSet,
    error::Error,
    fs,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);

/// Waits until the app says whether the user is at the computer.
const PAGE: &str = r#"<!DOCTYPE html>
<script>
    const timer = setInterval(() => {
        if (electron_bridge.get_idle_on_system !== undefined) {
            clearInterval(timer);
            fetch("/knows-activity");
        }
    }, 100);
</script>
"#;

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn pages_and_the_app_talk_to_each_other() {
    let user_count = AtomicUsize::new(0);
    let (sender, requests) = mpsc::channel();
    let (listener, address) = app::listen().unwrap();
    app::serve(listener, move |path| {
        // The test stops listening when it has its result.
        let _ = sender.send(path.to_owned());
        match path {
            "/" => Some(PAGE.to_owned()),
            // The script in each page asks who is logged in there.
            "/json/users/me" => {
                let number = user_count.fetch_add(1, Ordering::Relaxed);
                let name = format!("User {number}");
                Some(json!({"full_name": name, "email": "user@example.com"}).to_string())
            }
            _ => None,
        }
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let _app = App::start(data.command(&["--hidden"])).unwrap();

    for _ in 0..2 {
        while requests.recv_timeout(TIMEOUT).unwrap() != "/knows-activity" {}
    }
    // The app saves the user of each organization. Nobody can read the file at the
    // moment when Windows replaces it.
    let start = Instant::now();
    while !saved_users(&data).is_ok_and(|users| users.len() == 2) {
        assert!(start.elapsed() < TIMEOUT);
        thread::sleep(Duration::from_millis(100));
    }
}

fn saved_users(data: &Data) -> Result<BTreeSet<String>, Box<dyn Error>> {
    let saved: Value =
        serde_json::from_slice(&fs::read(data.folders[0].join("organizations.json"))?)?;
    let organizations = saved["organizations"].as_array().ok_or("no list")?;
    Ok(organizations
        .iter()
        .filter_map(|organization| organization["user"]["full_name"].as_str())
        .map(ToOwned::to_owned)
        .collect())
}

/// Servers show an old app another login page, or refuse it.
#[test]
#[ignore = "it opens the app, so it needs a display"]
fn a_page_says_that_it_is_in_a_new_desktop_app() {
    let (sender, requests) = mpsc::channel();
    let (listener, address) = app::listen().unwrap();
    app::serve(listener, move |path| {
        // The test stops listening when it has its result.
        let _ = sender.send(path.to_owned());
        (path == "/").then(|| "<script>fetch(`/${navigator.userAgent}`)</script>".to_owned())
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let _app = App::start(data.command(&["--hidden"])).unwrap();

    while !requests
        .recv_timeout(TIMEOUT)
        .unwrap()
        .starts_with("/ZulipElectron/5.")
    {}
}
