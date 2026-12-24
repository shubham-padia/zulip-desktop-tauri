//! Checks that the desktop shows how many messages are unread, and that the user
//! can use the tray icon. The test takes the place of the desktop. It needs
//! xdotool.
#![cfg(target_os = "linux")]
#![expect(
    clippy::used_underscore_binding,
    reason = "`interface` uses each parameter"
)]

mod app;
mod session_bus;
mod xdotool;

use std::{
    collections::HashMap,
    error::Error,
    sync::{
        Arc, Barrier,
        mpsc::{self, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use zbus::{
    Message,
    blocking::{Connection, MessageIterator, Proxy, proxy::Builder},
    interface,
    message::Header,
    proxy::CacheProperties,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};
use zulip_desktop_core::ServerUrl;

use crate::{
    app::{App, Data},
    session_bus::SessionBus,
};

const TIMEOUT: Duration = Duration::from_secs(60);

/// Each of the two accounts gets its messages later.
const PAGE: &str = r#"<!DOCTYPE html>
<script>
    fetch("/new-messages").then(() => electron_bridge.send_event("total_unread_count", 21));
</script>
"#;

/// The part of a desktop that shows tray icons.
struct Tray {
    /// Gets the name of the connection that has a new icon.
    connections: Sender<String>,
}

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl Tray {
    #[expect(clippy::needless_pass_by_value, reason = "the macro needs it")]
    fn register_status_notifier_item(&self, _service: String, #[zbus(header)] header: Header<'_>) {
        if let Some(sender) = header.sender() {
            // The test stops listening when it has its result.
            let _ = self.connections.send(sender.to_string());
        }
    }

    #[expect(clippy::unused_self, reason = "the macro needs it")]
    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }
}

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn the_tray_icon_counts_the_messages_and_opens_the_window() {
    let (listener, address) = app::listen().unwrap();
    let new_messages = Arc::new(Barrier::new(3));
    let waiting_pages = new_messages.clone();
    app::serve(listener, move |path| match path {
        "/" => Some(PAGE.to_owned()),
        "/new-messages" => {
            waiting_pages.wait();
            Some(String::new())
        }
        _ => None,
    });
    let (sender, connections) = mpsc::channel();
    let bus = SessionBus::start().unwrap();
    let tray = Tray {
        connections: sender,
    };
    let desktop = bus.serve("/StatusNotifierWatcher", tray).unwrap();
    let dock = MessageIterator::for_match_rule(
        "type='signal',interface='com.canonical.Unity.LauncherEntry',member='Update'",
        &desktop,
        None,
    )
    .unwrap();
    let (sender, counts) = mpsc::channel();
    thread::spawn(move || {
        for signal in dock.flatten() {
            // The test stops listening when it has its result.
            let _ = sender.send(shown_count(&signal).unwrap());
        }
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let mut command = data.command(&["--hidden"]);
    bus.connect(&mut command);
    let mut app = App::start(command).unwrap();
    let connection = connections.recv_timeout(TIMEOUT).unwrap();
    // The icon doesn't say in the usual way that a property has changed.
    let icon: Proxy<'_> = Builder::new(&desktop)
        .destination(connection)
        .unwrap()
        .path("/StatusNotifierItem")
        .unwrap()
        .interface("org.kde.StatusNotifierItem")
        .unwrap()
        .cache_properties(CacheProperties::No)
        .build()
        .unwrap();
    wait_until(|| tooltip(&icon).unwrap() == "No unread messages");
    let picture = || icon.get_property::<Picture>("IconPixmap").unwrap();
    let picture_without_messages = picture();

    new_messages.wait();
    wait_until(|| tooltip(&icon).unwrap() == "42 unread messages");
    wait_until(|| picture() != picture_without_messages);
    while counts.recv_timeout(TIMEOUT).unwrap() != 42 {}

    assert!(!has_window(&app));
    icon.call::<_, _, ()>("Activate", &(0, 0)).unwrap();
    wait_until(|| has_window(&app));

    click(&desktop, &icon, "Quit").unwrap();
    wait_until(|| {
        let status = app.process.try_wait().unwrap();
        status.is_some_and(|status| status.success())
    });
}

/// The width, the height and the colors of each size.
type Picture = Vec<(i32, i32, Vec<u8>)>;

fn tooltip(icon: &Proxy<'_>) -> zbus::Result<String> {
    let (_, _, _, text): (String, Picture, String, String) = icon.get_property("ToolTip")?;
    Ok(text)
}

/// The number that the app gives the dock.
fn shown_count(signal: &Message) -> Result<i64, Box<dyn Error>> {
    let body = signal.body();
    let (_, properties): (String, HashMap<String, OwnedValue>) = body.deserialize()?;
    Ok(i64::try_from(&properties["count"])?)
}

fn has_window(app: &App) -> bool {
    let process_id = app.process.id().to_string();
    xdotool::run(&["search", "--onlyvisible", "--pid", &process_id])
        .is_ok_and(|windows| !windows.is_empty())
}

/// Clicks on an item in the menu of the tray icon.
fn click(desktop: &Connection, icon: &Proxy<'_>, label: &str) -> Result<(), Box<dyn Error>> {
    type Item = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

    let path: OwnedObjectPath = icon.get_property("Menu")?;
    let menu = Proxy::new(
        desktop,
        icon.destination().to_owned(),
        path,
        "com.canonical.dbusmenu",
    )?;
    let every_property: &[&str] = &[];
    let (_, (_, _, items)): (u32, Item) = menu.call("GetLayout", &(0, -1, every_property))?;
    for item in items {
        let (id, properties, _) = Item::try_from(item)?;
        if properties
            .get("label")
            .is_some_and(|text| **text == Value::from(label))
        {
            menu.call::<_, _, ()>("Event", &(id, "clicked", Value::from(0), 0_u32))?;
            return Ok(());
        }
    }
    Err(format!("the menu has no {label}").into())
}

#[track_caller]
fn wait_until(mut condition: impl FnMut() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < TIMEOUT);
        thread::sleep(Duration::from_millis(50));
    }
}
