//! Checks that no text from a page can stop the notifications of the app.
#![cfg(target_os = "linux")]
#![expect(
    clippy::used_underscore_binding,
    reason = "`interface` uses each parameter"
)]

mod app;
mod session_bus;

use std::{
    collections::HashMap,
    sync::mpsc::{self, Sender},
    time::Duration,
};

use zbus::{interface, zvariant::OwnedValue};
use zulip_desktop_core::ServerUrl;

use crate::{
    app::{App, Data},
    session_bus::SessionBus,
};

const TIMEOUT: Duration = Duration::from_secs(60);

/// D-Bus closes the connection of an app that sends a zero character.
const PAGE: &str = r#"<!DOCTYPE html>
<script>
    electron_bridge.new_notification("Ti\0tle", {body: "Te\0xt"}, () => true);
</script>
"#;

struct Desktop {
    /// Gets the title and the text of each notification.
    texts: Sender<(String, String)>,
}

#[interface(name = "org.freedesktop.Notifications")]
impl Desktop {
    #[expect(clippy::unused_self, reason = "the macro needs it")]
    fn get_capabilities(&self) -> Vec<String> {
        Vec::new()
    }

    #[expect(clippy::too_many_arguments, reason = "the specification has them")]
    fn notify(
        &self,
        _app_name: String,
        _replaces_id: u32,
        _app_icon: String,
        summary: String,
        body: String,
        _actions: Vec<String>,
        _hints: HashMap<String, OwnedValue>,
        _expire_timeout: i32,
    ) -> u32 {
        // The test stops listening when it has its result.
        let _ = self.texts.send((summary, body));
        1
    }
}

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn a_zero_character_is_left_out() {
    let (sender, texts) = mpsc::channel();
    let bus = SessionBus::start().unwrap();
    let _desktop = bus.show_notifications(Desktop { texts: sender }).unwrap();
    let (listener, address) = app::listen().unwrap();
    app::serve(listener, |path| (path == "/").then(|| PAGE.to_owned()));
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let mut command = data.command(&["--hidden"]);
    bus.connect(&mut command);
    let _app = App::start(command).unwrap();

    let expected = ("Title".to_owned(), "Text".to_owned());
    assert_eq!(texts.recv_timeout(TIMEOUT).unwrap(), expected);
}
