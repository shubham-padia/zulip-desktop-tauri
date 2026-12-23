//! Checks that the app gives up on notifications if the desktop never answers,
//! and that a page can only ask for so many. Otherwise a page could use up the
//! files that the app may open.
//!
//! The test takes the place of the desktop, so it needs a session bus of its own.
#![cfg(target_os = "linux")]
#![expect(
    clippy::used_underscore_binding,
    reason = "`interface` uses each parameter"
)]

mod app;

use std::{
    collections::{HashMap, HashSet},
    future,
    sync::mpsc::{self, Sender},
    time::Duration,
};

use zbus::{blocking::connection, interface, message::Header, zvariant::OwnedValue};
use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);
/// The app shows two pages.
const NOTIFICATIONS: usize = 2 * 100;
/// Each page can show 60 in ten seconds. They all come at once.
const MOST_SHOWN: usize = 2 * 60;

const PAGE: &str = r#"<!DOCTYPE html>
<script>
    for (let i = 0; i < 100; i++) {
        electron_bridge.new_notification("Hello", {}, (type) => {
            fetch(`/${type}`);
            return true;
        });
    }
</script>
"#;

struct Desktop {
    /// Gets the name of the connection that asks for a notification.
    connections: Sender<Option<String>>,
}

#[interface(name = "org.freedesktop.Notifications")]
impl Desktop {
    #[expect(clippy::unused_self, reason = "the macro needs it")]
    fn get_capabilities(&self) -> Vec<String> {
        Vec::new()
    }

    #[expect(clippy::too_many_arguments, reason = "the specification has them")]
    async fn notify(
        &self,
        _app_name: String,
        _replaces_id: u32,
        _app_icon: String,
        _summary: String,
        _body: String,
        _actions: Vec<String>,
        _hints: HashMap<String, OwnedValue>,
        _expire_timeout: i32,
        #[zbus(header)] header: Header<'_>,
    ) -> u32 {
        let connection = header.sender().map(ToString::to_string);
        // The test stops listening when it has its result.
        let _ = self.connections.send(connection);
        future::pending().await
    }
}

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn notifications_end_without_an_answer() {
    let (sender, connections) = mpsc::channel();
    let _desktop = connection::Builder::session()
        .unwrap()
        .name("org.freedesktop.Notifications")
        .unwrap()
        .serve_at(
            "/org/freedesktop/Notifications",
            Desktop {
                connections: sender,
            },
        )
        .unwrap()
        .build()
        .unwrap();
    let (sender, requests) = mpsc::channel();
    let (listener, address) = app::listen().unwrap();
    app::serve(listener, move |path| {
        let _ = sender.send(path.to_owned());
        (path == "/").then(|| PAGE.to_owned())
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let _app = App::start(data.command(&["--hidden"])).unwrap();

    let mut closed = 0;
    while closed < NOTIFICATIONS {
        if requests.recv_timeout(TIMEOUT).unwrap() == "/close" {
            closed += 1;
        }
    }
    let connections: Vec<_> = connections.try_iter().collect();
    assert_eq!(connections.len(), MOST_SHOWN);
    let connections: HashSet<_> = connections.into_iter().collect();
    assert_eq!(connections.len(), 1);
}
