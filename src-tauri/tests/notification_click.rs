//! Checks that a click on a notification brings the window to the front under
//! Wayland. The test takes the place of the desktop, and gives the app a token
//! with the click. Wayland only lets an app with such a token come to the front.
//!
//! Run this with a session bus and a Wayland screen of its own.
#![cfg(target_os = "linux")]
#![expect(
    clippy::used_underscore_binding,
    reason = "`interface` uses each parameter"
)]

mod app;

use std::{
    collections::HashMap,
    io::{BufRead, BufReader},
    process::Stdio,
    sync::mpsc,
    thread,
    time::Duration,
};

use zbus::{
    blocking::connection,
    interface,
    object_server::SignalEmitter,
    zvariant::{OwnedValue, Value},
};
use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);
const TOKEN: &str = "token-of-the-click";
const NOTIFICATION_ID: u32 = 1;

const PAGE: &str = r#"<!DOCTYPE html>
<script>
    electron_bridge.new_notification("Title", {body: "Text"}, () => true);
</script>
"#;

/// A desktop whose user clicks each notification at once.
struct Desktop;

#[interface(name = "org.freedesktop.Notifications")]
impl Desktop {
    #[expect(clippy::unused_self, reason = "the macro needs it")]
    fn get_capabilities(&self) -> Vec<String> {
        vec!["actions".to_owned()]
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
        hints: HashMap<String, OwnedValue>,
        _expire_timeout: i32,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<u32> {
        // The desktop finds the app with the name of its desktop file.
        assert_eq!(*hints["desktop-entry"], Value::from("Zulip Tauri"));
        Self::activation_token(&emitter, NOTIFICATION_ID, TOKEN).await?;
        Self::action_invoked(&emitter, NOTIFICATION_ID, "default").await?;
        Ok(NOTIFICATION_ID)
    }

    #[zbus(signal)]
    async fn activation_token(
        emitter: &SignalEmitter<'_>,
        id: u32,
        activation_token: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(
        emitter: &SignalEmitter<'_>,
        id: u32,
        action_key: &str,
    ) -> zbus::Result<()>;
}

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn the_window_comes_to_the_front() {
    let _desktop = connection::Builder::session()
        .unwrap()
        .name("org.freedesktop.Notifications")
        .unwrap()
        .serve_at("/org/freedesktop/Notifications", Desktop)
        .unwrap()
        .build()
        .unwrap();
    let (listener, address) = app::listen().unwrap();
    app::serve(listener, |path| (path == "/").then(|| PAGE.to_owned()));
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    // This writes everything that the app asks from the screen.
    let mut command = data.command(&["--unfocused"]);
    command
        .env("WAYLAND_DEBUG", "client")
        .stderr(Stdio::piped());
    let mut app = App::start(command).unwrap();
    let requests = BufReader::new(app.process.stderr.take().unwrap()).lines();

    let (sender, activated) = mpsc::channel();
    thread::spawn(move || {
        let is_activation = |line: &String| line.contains("activate") && line.contains(TOKEN);
        if requests
            .map_while(Result::ok)
            .any(|line| is_activation(&line))
        {
            // The test may have given up.
            let _ = sender.send(());
        }
    });
    activated.recv_timeout(TIMEOUT).unwrap();
}
