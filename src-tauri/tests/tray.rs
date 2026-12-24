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
    fs,
    sync::{
        Arc, Barrier,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::json;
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

/// The app on a desktop of the test's own, with two accounts.
struct RunningApp {
    app: App,
    icon: Proxy<'static>,
    desktop: Connection,
    /// The numbers that the app gives the dock.
    counts: Receiver<i64>,
    /// Both pages get their messages when the test waits here too.
    new_messages: Arc<Barrier>,
    _bus: SessionBus,
    _data: Data,
}

impl RunningApp {
    fn start(settings: &serde_json::Value) -> Result<Self, Box<dyn Error>> {
        let (listener, address) = app::listen()?;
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
        let bus = SessionBus::start()?;
        let tray = Tray {
            connections: sender,
        };
        let desktop = bus.serve("/StatusNotifierWatcher", tray)?;
        let counts = listen_to_dock(&desktop)?;
        let data = Data::new(&ServerUrl::from_user_input(&address)?)?;
        fs::write(data.folders[0].join("settings.json"), settings.to_string())?;
        let mut command = data.command(&["--hidden"]);
        bus.connect(&mut command);
        let app = App::start(command)?;
        let connection = connections.recv_timeout(TIMEOUT)?;
        // The icon doesn't say in the usual way that a property has changed.
        let icon = Builder::new(&desktop)
            .destination(connection)?
            .path("/StatusNotifierItem")?
            .interface("org.kde.StatusNotifierItem")?
            .cache_properties(CacheProperties::No)
            .build()?;
        Ok(Self {
            app,
            icon,
            desktop,
            counts,
            new_messages,
            _bus: bus,
            _data: data,
        })
    }
}

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn the_tray_icon_counts_the_messages_and_opens_the_window() {
    let mut running = RunningApp::start(&json!({})).unwrap();
    let icon = running.icon.clone();
    wait_until(|| tooltip(&icon).unwrap() == "No unread messages");
    let picture = || icon.get_property::<Picture>("IconPixmap").unwrap();
    let picture_without_messages = picture();

    running.new_messages.wait();
    wait_until(|| tooltip(&icon).unwrap() == "42 unread messages");
    wait_until(|| picture() != picture_without_messages);
    while running.counts.recv_timeout(TIMEOUT).unwrap() != 42 {}

    assert!(!has_window(&running.app));
    icon.call::<_, _, ()>("Activate", &(0, 0)).unwrap();
    wait_until(|| has_window(&running.app));

    click(&running.desktop, &icon, "Quit").unwrap();
    wait_until(|| {
        let status = running.app.process.try_wait().unwrap();
        status.is_some_and(|status| status.success())
    });
}

/// The tray icon has a setting of its own.
#[test]
#[ignore = "it opens the app, so it needs a display"]
fn the_dock_gets_no_number_if_the_user_turned_it_off() {
    let settings = json!({"show_unread_badge": false});
    let mut running = RunningApp::start(&settings).unwrap();

    running.new_messages.wait();
    wait_until(|| tooltip(&running.icon).unwrap() == "42 unread messages");
    running.app.process.kill().unwrap();
    running.app.process.wait().unwrap();

    let counts: Vec<i64> = running.counts.try_iter().collect();
    assert_eq!(counts, [0]);
}

/// Returns the numbers that the app gives the dock from now on.
fn listen_to_dock(desktop: &Connection) -> zbus::Result<Receiver<i64>> {
    let signals = MessageIterator::for_match_rule(
        "type='signal',interface='com.canonical.Unity.LauncherEntry',member='Update'",
        desktop,
        None,
    )?;
    let (sender, counts) = mpsc::channel();
    thread::spawn(move || {
        for signal in signals.flatten() {
            // The test stops listening when it has its result.
            let _ = shown_count(&signal).map(|count| sender.send(count));
        }
    });
    Ok(counts)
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
