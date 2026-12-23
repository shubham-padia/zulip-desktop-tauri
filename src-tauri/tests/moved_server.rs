//! Checks that the app follows a server to its new address.
//!
//! The core decides whether it may. This starts the real app, which has to load
//! the page from there. The app stays hidden.

mod app;
mod web_app;

use std::{fs, sync::mpsc, time::Duration};

use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn the_page_opens_at_the_new_address() {
    let (old_listener, old_address) = app::listen().unwrap();
    let (new_listener, new_address) = app::listen().unwrap();
    let settings = web_app::server_settings(&new_address);
    let (sender, requests) = mpsc::channel();
    for (listener, is_new) in [(old_listener, false), (new_listener, true)] {
        let settings = settings.clone();
        let sender = sender.clone();
        app::serve(listener, move |path| match path {
            "/" => {
                // The test stops listening when it has its result.
                let _ = sender.send(is_new);
                Some(String::new())
            }
            "/api/v1/server_settings" => Some(settings.clone()),
            _ => None,
        });
    }
    let data = Data::new(&ServerUrl::from_user_input(&old_address).unwrap()).unwrap();
    let _app = App::start(data.command(&["--hidden"])).unwrap();

    // Both accounts move.
    let mut page_count = 0;
    while page_count < 2 {
        if requests.recv_timeout(TIMEOUT).unwrap() {
            page_count += 1;
        }
    }
    let saved = fs::read_to_string(data.folders[0].join("organizations.json")).unwrap();
    assert_eq!(
        saved.matches(&format!(r#""url": "{new_address}""#)).count(),
        2,
        "{saved}"
    );
}
