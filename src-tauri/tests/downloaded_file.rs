//! Checks that a click on the notification about a download selects the file in
//! the file manager. The test takes the place of the desktop and the file
//! manager.
//!
//! The shell says which page the user sees, so it has to be a part of the app.
//! Run `pnpm build:ui`, and then this with `--features tauri/custom-protocol`.
#![cfg(target_os = "linux")]
#![expect(
    clippy::used_underscore_binding,
    reason = "`interface` uses each parameter"
)]

mod app;
mod session_bus;
mod web_app;

use std::{collections::HashMap, fs, sync::mpsc, time::Duration};

use serde_json::json;
use tauri::Url;
use zbus::{interface, object_server::SignalEmitter, zvariant::OwnedValue};
use zulip_desktop_core::ServerUrl;

use crate::{
    app::{App, Data},
    session_bus::SessionBus,
};

const TIMEOUT: Duration = Duration::from_secs(60);
const FILE: &str = "/user_uploads/report.txt";
const PAGE: &str = r#"<!DOCTYPE html>
<body>
    <a href="/user_uploads/report.txt" download>Download</a>
</body>
<script>
    const timer = setInterval(() => {
        if (document.visibilityState === "visible") {
            clearInterval(timer);
            document.querySelector("a").click();
        }
    }, 100);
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
        _hints: HashMap<String, OwnedValue>,
        _expire_timeout: i32,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<u32> {
        const ID: u32 = 1;
        Self::action_invoked(&emitter, ID, "default").await?;
        Ok(ID)
    }

    #[zbus(signal)]
    async fn action_invoked(
        emitter: &SignalEmitter<'_>,
        id: u32,
        action_key: &str,
    ) -> zbus::Result<()>;
}

/// A file manager that reports what it has to select.
struct FileManager(mpsc::Sender<Vec<String>>);

#[interface(name = "org.freedesktop.FileManager1")]
impl FileManager {
    fn show_items(&self, items: Vec<String>, _startup_id: String) {
        // The test stops listening when it has its result.
        let _ = self.0.send(items);
    }
}

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn a_click_on_the_notification_selects_the_file() {
    let (sender, selected) = mpsc::channel();
    let bus = SessionBus::start().unwrap();
    let _desktop = bus
        .serve("/org/freedesktop/Notifications", Desktop)
        .unwrap();
    let _file_manager = bus
        .serve("/org/freedesktop/FileManager1", FileManager(sender))
        .unwrap();

    let (listener, address) = app::listen().unwrap();
    let settings = web_app::server_settings(&address);
    app::serve(listener, move |path| match path {
        "/" => Some(PAGE.to_owned()),
        "/api/v1/server_settings" => Some(settings.clone()),
        FILE => Some("Report".to_owned()),
        _ => None,
    });
    let folder = tempfile::tempdir().unwrap();
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    fs::write(
        data.folders[0].join("settings.json"),
        json!({"downloads_folder": folder.path()}).to_string(),
    )
    .unwrap();
    let mut command = data.command(&["--unfocused"]);
    bus.connect(&mut command);
    let _app = App::start(command).unwrap();

    let file = Url::from_file_path(folder.path().join("report.txt")).unwrap();
    assert_eq!(selected.recv_timeout(TIMEOUT), Ok(vec![file.to_string()]));
}
