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

use zbus::{blocking::Connection, interface, zvariant::OwnedValue};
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

/// The app and its desktop. They end in this order.
struct Session {
    _app: App,
    _data: Data,
    desktop: Connection,
    bus: SessionBus,
    texts: Receiver<(String, String)>,
    closed_ids: Receiver<u32>,
}

impl Session {
    /// Starts the app with a page that runs `script`.
    fn start(script: &str) -> Result<Self, Box<dyn Error>> {
        let bus = SessionBus::start()?;
        let (desktop, texts, closed_ids) = start_desktop(&bus)?;
        let (listener, address) = app::listen()?;
        let page = format!("<!DOCTYPE html><script>{script}</script>");
        app::serve(listener, move |path| (path == "/").then(|| page.clone()));
        let data = Data::new(&ServerUrl::from_user_input(&address)?)?;
        let mut command = data.command(&["--hidden"]);
        bus.connect(&mut command);
        Ok(Self {
            _app: App::start(command)?,
            _data: data,
            desktop,
            bus,
            texts,
            closed_ids,
        })
    }

    fn restart_desktop(&mut self) -> zbus::Result<()> {
        self.desktop.clone().close()?;
        (self.desktop, self.texts, self.closed_ids) = start_desktop(&self.bus)?;
        Ok(())
    }
}

type RunningDesktop = (Connection, Receiver<(String, String)>, Receiver<u32>);

fn start_desktop(bus: &SessionBus) -> zbus::Result<RunningDesktop> {
    let (text_sender, texts) = mpsc::channel();
    let (id_sender, closed_ids) = mpsc::channel();
    let connection = bus.serve(
        "/org/freedesktop/Notifications",
        Desktop {
            texts: text_sender,
            closed_ids: id_sender,
        },
    )?;
    Ok((connection, texts, closed_ids))
}

/// D-Bus closes the connection of an app that sends a zero character.
#[test]
#[ignore = "it opens the app, so it needs a display"]
fn a_page_cannot_send_a_zero_character_or_markup() {
    let session = Session::start(
        r#"electron_bridge.new_notification("Ti\0tle", {body: "<b>Te\0xt"}, () => true);"#,
    )
    .unwrap();

    let expected = ("Title".to_owned(), "&lt;b&gt;Text".to_owned());
    assert_eq!(session.texts.recv_timeout(TIMEOUT).unwrap(), expected);
}

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn a_page_can_close_its_notification() {
    let session = Session::start(
        r#"electron_bridge.new_notification("Title", {body: "Text"}, () => true).close();"#,
    )
    .unwrap();

    let closed_id = session.closed_ids.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(closed_id, NOTIFICATION_ID);
}

/// The desktop gives the same numbers again after that.
#[test]
#[ignore = "it opens the app, so it needs a display"]
fn a_notification_ends_with_the_desktop_that_showed_it() {
    let mut session = Session::start(
        r#"
        electron_bridge.new_notification("First", {}, (type) => {
            // The next desktop may not be there yet.
            setInterval(() => {
                electron_bridge.new_notification(type, {}, () => true);
            }, 200);
            return true;
        });
        "#,
    )
    .unwrap();
    session.texts.recv_timeout(TIMEOUT).unwrap();

    session.restart_desktop().unwrap();

    // Both accounts of the app have a page.
    let mut title = String::new();
    while title != "close" {
        (title, _) = session.texts.recv_timeout(TIMEOUT).unwrap();
    }
}
