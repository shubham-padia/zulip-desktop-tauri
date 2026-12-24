//! Checks the color behind a page in each theme of the app. A page without a
//! background of its own is only readable on the same color as in a browser.
//!
//! Only a picture of the window shows that, so this starts the real app. Its
//! window takes the focus.
//!
//! The shell makes room for the page, so that has to be a part of the app. Run
//! `pnpm build:ui`, and then this with `--features tauri/custom-protocol`. It
//! needs xdotool and `import` of `ImageMagick`.

#![cfg(target_os = "linux")]

mod app;
mod session_bus;
mod web_app;

use std::{
    fs, io,
    process::Command,
    sync::{Mutex, PoisonError, mpsc},
    thread,
    time::{Duration, Instant},
};

use serde_json::json;
use zbus::{
    fdo, interface,
    zvariant::{OwnedValue, Value},
};
use zulip_desktop_core::ServerUrl;

use crate::{
    app::{App, Data},
    session_bus::SessionBus,
};

const TIMEOUT: Duration = Duration::from_secs(60);
/// Between two looks at the window.
const INTERVAL: Duration = Duration::from_secs(1);
const PAGE: &str = "<!DOCTYPE html><h1>Log in</h1>";
const DARK_PAGE: &str =
    r#"<!DOCTYPE html><meta name="color-scheme" content="dark"><h1>Log in</h1>"#;
/// Loses its background after it has loaded, and then shows what is behind it.
const PAGE_WITH_BACKGROUND: &str =
    r#"<!DOCTYPE html><body style="background: #123456"><h1>Log in</h1>"#;
/// It is a light gray in a browser.
const CLEAR_PAGE: &str =
    r#"<!DOCTYPE html><html style="background: rgb(0 0 0 / 20%)"><h1>Log in</h1>"#;
/// How long the page keeps its background after it has loaded, in milliseconds.
const BACKGROUND_TIME: u32 = 2000;
/// Like Zulip, this follows the system. It loses its background after the change.
const PAGE_WITH_THEME: &str = r#"<!DOCTYPE html>
<style>
    :root { color-scheme: light dark; }
    body { background: light-dark(#abcdef, #123456); }
</style>
<script>
    onload = () => fetch("/loaded");
    matchMedia("(prefers-color-scheme: dark)").onchange = () => {
        fetch("/changed");
        setTimeout(() => {
            document.body.style.background = "none";
        }, 2000);
    };
</script>
"#;

/// The setting of the desktop that has its theme.
const COLOR_SCHEME: (&str, &str) = ("org.freedesktop.appearance", "color-scheme");

/// One window can cover another.
static SCREEN: Mutex<()> = Mutex::new(());

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn the_color_behind_a_page_is_its_background_in_a_browser() {
    let pages = [
        (PAGE, "FFFFFF"),
        (DARK_PAGE, "1E1E1E"),
        (PAGE_WITH_BACKGROUND, "123456"),
        (CLEAR_PAGE, "CCCCCC"),
    ];
    let _screen = SCREEN.lock().unwrap_or_else(PoisonError::into_inner);
    for theme in ["dark", "light"] {
        for (page, color) in pages {
            assert_eq!(
                color_behind(page, theme).unwrap(),
                color,
                "theme: {theme}, page: {page}"
            );
        }
    }
}

/// Opens the app with a page, and returns the color behind it once that stays.
fn color_behind(page: &'static str, theme: &str) -> io::Result<String> {
    let (sender, loads) = mpsc::channel();
    let (listener, address) = app::listen()?;
    let settings = web_app::server_settings(&address);
    app::serve(listener, move |path| match path {
        "/" => Some(format!(
            "{page}<script>onload = () => setTimeout(() => {{
                document.body.style.background = '';
                fetch('/loaded');
            }}, {BACKGROUND_TIME})</script>"
        )),
        "/api/v1/server_settings" => Some(settings.clone()),
        "/loaded" => {
            // The test stops listening when it has its result.
            let _ = sender.send(());
            Some(String::new())
        }
        _ => None,
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).map_err(io::Error::other)?)?;
    fs::write(
        data.folders[0].join("settings.json"),
        json!({"theme": theme}).to_string(),
    )?;
    let app = App::start(data.command(&[]))?;
    loads.recv_timeout(TIMEOUT).map_err(io::Error::other)?;

    lasting_color(&app)
}

/// The part of the desktop that tells apps about its theme.
struct Portal;

#[interface(name = "org.freedesktop.portal.Settings")]
impl Portal {
    #[expect(clippy::unused_self, reason = "zbus calls it like this")]
    fn read(&self, namespace: &str, key: &str) -> fdo::Result<OwnedValue> {
        if (namespace, key) != COLOR_SCHEME {
            return Err(fdo::Error::UnknownProperty(key.to_owned()));
        }
        // The theme is light, and the specification has the value twice.
        let value = OwnedValue::try_from(Value::new(Value::U32(2)));
        Ok(value.map_err(zbus::Error::from)?)
    }
}

/// `WebKitGTK` shows what is behind the page while it scrolls.
#[test]
#[ignore = "it opens the app, and takes the focus"]
fn the_color_behind_a_page_follows_the_theme_of_the_system() {
    let _screen = SCREEN.lock().unwrap_or_else(PoisonError::into_inner);
    let bus = SessionBus::start().unwrap();
    let path = "/org/freedesktop/portal/desktop";
    let desktop = bus.serve(path, Portal).unwrap();
    desktop
        .request_name("org.freedesktop.portal.Desktop")
        .unwrap();
    let (sender, requests) = mpsc::channel();
    let (listener, address) = app::listen().unwrap();
    app::serve(listener, move |path| {
        // The test stops listening when it has its result.
        let _ = sender.send(path.to_owned());
        (path == "/").then(|| PAGE_WITH_THEME.to_owned())
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let mut command = data.command(&[]);
    bus.connect(&mut command);
    let app = App::start(command).unwrap();
    while requests.recv_timeout(TIMEOUT).unwrap() != "/loaded" {}
    assert_eq!(lasting_color(&app).unwrap(), "ABCDEF");

    let (namespace, key) = COLOR_SCHEME;
    let dark = (namespace, key, Value::U32(1));
    let interface = "org.freedesktop.portal.Settings";
    desktop
        .emit_signal(None::<()>, path, interface, "SettingChanged", &dark)
        .unwrap();
    while requests.recv_timeout(TIMEOUT).unwrap() != "/changed" {}

    thread::sleep(Duration::from_secs(3));
    assert_eq!(lasting_color(&app).unwrap(), "123456");
}

/// Returns the color in the window once that stays.
fn lasting_color(app: &App) -> io::Result<String> {
    let start = Instant::now();
    let mut color = String::new();
    loop {
        thread::sleep(INTERVAL);
        let new_color = corner_color(app)?;
        if !new_color.is_empty() && new_color == color {
            return Ok(color);
        }
        if start.elapsed() > TIMEOUT {
            return Err(io::Error::other(format!("the color changes: {new_color}")));
        }
        color = new_color;
    }
}

/// The color near the bottom right corner of the window, where the page is
/// empty. This is empty before there is a window.
fn corner_color(app: &App) -> io::Result<String> {
    let process_id = app.process.id().to_string();
    let windows = run(
        "xdotool",
        &["search", "--onlyvisible", "--pid", &process_id],
    )?;
    let Some(window) = windows.lines().next() else {
        return Ok(String::new());
    };
    let corner = ["-gravity", "SouthEast", "-crop", "1x1+30+30", "-depth", "8"];
    let format = ["-format", "%[hex:p{0,0}]", "info:"];
    let picture = [&["-window", window][..], &corner, &format].concat();
    run("import", &picture)
}

fn run(program: &str, arguments: &[&str]) -> io::Result<String> {
    let output = Command::new(program).args(arguments).output()?;
    String::from_utf8(output.stdout).map_err(io::Error::other)
}
