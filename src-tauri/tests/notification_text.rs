//! Checks what the desktop gets from the app for the notifications of a page.
#![cfg(target_os = "linux")]
#![expect(
    clippy::used_underscore_binding,
    reason = "`interface` uses each parameter"
)]

mod app;
mod session_bus;

use std::{
    collections::HashMap,
    error::Error,
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};

use zbus::{interface, zvariant::OwnedValue};
use zulip_desktop_core::ServerUrl;

use crate::{
    app::{App, Data},
    session_bus::SessionBus,
};

const TIMEOUT: Duration = Duration::from_secs(60);
const NOTIFICATION_ID: u32 = 7;

/// A desktop that reads the text as HTML.
struct Desktop {
    /// Gets the title and the text of each notification.
    texts: Sender<(String, String)>,
    /// Gets each notification that the app closes.
    closed_ids: Sender<u32>,
}

#[interface(name = "org.freedesktop.Notifications")]
impl Desktop {
    #[expect(clippy::unused_self, reason = "the macro needs it")]
    fn get_capabilities(&self) -> Vec<String> {
        vec!["body-markup".to_owned()]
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
        NOTIFICATION_ID
    }

    fn close_notification(&self, id: u32) {
        let _ = self.closed_ids.send(id);
    }
}

/// Starts the app with a page that runs `script`, and passes what the desktop
/// gets to `check`.
fn check_notification(
    script: &str,
    check: impl FnOnce(&Receiver<(String, String)>, &Receiver<u32>),
) -> Result<(), Box<dyn Error>> {
    let (text_sender, texts) = mpsc::channel();
    let (id_sender, closed_ids) = mpsc::channel();
    let bus = SessionBus::start()?;
    let _desktop = bus.serve(
        "/org/freedesktop/Notifications",
        Desktop {
            texts: text_sender,
            closed_ids: id_sender,
        },
    )?;
    let (listener, address) = app::listen()?;
    let page = format!("<!DOCTYPE html><script>{script}</script>");
    app::serve(listener, move |path| (path == "/").then(|| page.clone()));
    let data = Data::new(&ServerUrl::from_user_input(&address)?)?;
    let mut command = data.command(&["--hidden"]);
    bus.connect(&mut command);
    let _app = App::start(command)?;
    check(&texts, &closed_ids);
    Ok(())
}

/// D-Bus closes the connection of an app that sends a zero character.
#[test]
#[ignore = "it opens the app, so it needs a display"]
fn a_page_cannot_send_a_zero_character_or_markup() {
    check_notification(
        r#"electron_bridge.new_notification("Ti\0tle", {body: "<b>Te\0xt"}, () => true);"#,
        |texts, _| {
            let expected = ("Title".to_owned(), "&lt;b&gt;Text".to_owned());
            assert_eq!(texts.recv_timeout(TIMEOUT).unwrap(), expected);
        },
    )
    .unwrap();
}

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn a_page_can_close_its_notification() {
    check_notification(
        r#"electron_bridge.new_notification("Title", {body: "Text"}, () => true).close();"#,
        |_, closed_ids| {
            assert_eq!(closed_ids.recv_timeout(TIMEOUT).unwrap(), NOTIFICATION_ID);
        },
    )
    .unwrap();
}
