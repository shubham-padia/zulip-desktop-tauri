//! Checks what macOS and Tauri do together, in the real app.
//!
//! Its window takes the focus, so run one test at a time.
//!
//! The shell gives the page its place, so it has to be a part of the app. Run
//! `pnpm build:ui`, and then this with `--features tauri/custom-protocol`.

#![cfg(target_os = "macos")]

mod app;
mod web_app;

use std::{
    env,
    error::Error,
    fs,
    num::TryFromIntError,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use enigo::{Direction, Enigo, InputResult, Key, Keyboard};
use objc2_app_kit::NSRunningApplication;
use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);
/// Between two presses of a key.
const INTERVAL: Duration = Duration::from_secs(1);

/// macOS shows a picture of the window while it changes, so the page is hidden
/// until the change ends.
const PAGE: &str = r#"<!DOCTYPE html>
<title>Zulip</title>
<script>
    const place = () => (innerHeight === screen.height ? "full_screen" : "window");
    addEventListener("keydown", ({key}) => fetch(`/key/${key}/${place()}`));
    document.addEventListener("visibilitychange", () => fetch(`/${document.visibilityState}`));
</script>
"#;

/// The second page puts the cursor in its field again and again.
const FIELD_PAGE: &str = r#"<!DOCTYPE html>
<title>Zulip</title>
<input>
<script>
    addEventListener("keydown", ({key}) => fetch(`/key/${key}/NUMBER`));
    let times = 0;
    if (NUMBER === 1) {
        setInterval(() => {
            document.querySelector("input").blur();
            document.querySelector("input").focus();
            times += 1;
            if (times === 10) fetch("/field_used");
        }, 100);
    }
</script>
"#;

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn a_hidden_page_does_not_take_the_keyboard() {
    let (_data, _app, events) = start(numbered(FIELD_PAGE)).unwrap();
    let mut user = Enigo::new(&enigo::Settings::default()).unwrap();

    while events.recv_timeout(TIMEOUT).unwrap() != "/field_used" {}
    type_until(&mut user, &events, "/key/q/0");
}

/// Tells when it gets another width, and when it loses the keyboard.
const TOOLS_PAGE: &str = r#"<!DOCTYPE html>
<title>Zulip</title>
<script>
    let width;
    addEventListener("keydown", ({key}) => {
        width ??= innerWidth;
        fetch(`/key/${key}`);
    });
    addEventListener("resize", () => {
        if (width !== undefined && innerWidth !== width) fetch("/size/other");
    });
    addEventListener("blur", () => fetch("/blur"));
</script>
"#;

/// The developer tools must not cover the list of organizations.
#[test]
#[ignore = "it opens the app, and takes the focus"]
fn a_page_keeps_its_place_with_developer_tools() {
    let (_data, _app, events) = start(|| TOOLS_PAGE.to_owned()).unwrap();
    let mut user = Enigo::new(&enigo::Settings::default()).unwrap();

    type_until(&mut user, &events, "/key/q");
    toggle_developer_tools(&mut user).unwrap();
    loop {
        let event = events.recv_timeout(TIMEOUT).unwrap();
        assert_ne!(event, "/size/other");
        if event == "/blur" {
            break;
        }
    }
    toggle_developer_tools(&mut user).unwrap();
    type_until(&mut user, &events, "/key/q");
}

/// The user can be in the list of organizations before that.
#[test]
#[ignore = "it opens the app, and takes the focus"]
fn the_shortcut_of_the_open_organization_gives_its_page_the_keyboard() {
    let (_data, _app, events) = start(|| TOOLS_PAGE.to_owned()).unwrap();
    let mut user = Enigo::new(&enigo::Settings::default()).unwrap();

    type_until(&mut user, &events, "/key/q");
    user.key(Key::F6, Direction::Click).unwrap();
    while events.recv_timeout(TIMEOUT).unwrap() != "/blur" {}
    press_with_command(&mut user, '1').unwrap();
    type_until(&mut user, &events, "/key/q");
}

fn toggle_developer_tools(user: &mut Enigo) -> InputResult<()> {
    user.key(Key::Alt, Direction::Press)?;
    press_with_command(user, 'u')?;
    user.key(Key::Alt, Direction::Release)
}

const VIDEO_PAGE: &str = r#"<!DOCTYPE html>
<title>Zulip</title>
<video controls></video>
<script>
    const place = () =>
        innerWidth === screen.width && innerHeight === screen.height ? "video" : "window";
    addEventListener("fullscreenchange", () => {
        if (document.fullscreenElement !== null) fetch("/video_starts");
    });
    addEventListener("keydown", ({key}) => {
        if (key === "v") document.querySelector("video").requestFullscreen();
        else fetch(`/key/${key}/${place()}/NUMBER`);
    });
</script>
"#;

/// A switch between the organizations must end a video in full screen, so that
/// its page works when the user comes back.
#[test]
#[ignore = "it opens the app, and takes the focus"]
fn a_page_works_after_a_switch_during_its_video() {
    let (_data, _app, events) = start(numbered(VIDEO_PAGE)).unwrap();
    let mut user = Enigo::new(&enigo::Settings::default()).unwrap();

    type_until(&mut user, &events, "/key/q/window/0");
    user.key(Key::Unicode('v'), Direction::Click).unwrap();
    while events.recv_timeout(TIMEOUT).unwrap() != "/video_starts" {}
    type_until(&mut user, &events, "/key/q/video/0");
    press_with_command(&mut user, '2').unwrap();
    type_until(&mut user, &events, "/key/q/window/1");
    press_with_command(&mut user, '1').unwrap();
    type_until(&mut user, &events, "/key/q/window/0");
}

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn typing_and_closing_work_after_the_full_screen() {
    let (data, app, events) = start(|| PAGE.to_owned()).unwrap();
    let mut user = Enigo::new(&enigo::Settings::default()).unwrap();

    type_until(&mut user, &events, "/key/q/window");
    toggle_full_screen(&mut user).unwrap();
    wait_for_change(&events).unwrap();
    type_until(&mut user, &events, "/key/q/full_screen");
    toggle_full_screen(&mut user).unwrap();
    wait_for_change(&events).unwrap();
    type_until(&mut user, &events, "/key/q/window");

    toggle_full_screen(&mut user).unwrap();
    wait_for_change(&events).unwrap();
    type_until(&mut user, &events, "/key/q/full_screen");
    press_with_command(&mut user, 'w').unwrap();
    let start = Instant::now();
    while !is_hidden(&app).unwrap() {
        assert!(start.elapsed() < TIMEOUT, "the window stayed");
        thread::sleep(Duration::from_millis(100));
    }
    // This shows the window again.
    let _second_start = App::start(data.command(&[])).unwrap();
    type_until(&mut user, &events, "/key/q/window");
}

/// macOS adds the list of windows, and its own items for them, to the menu that
/// the app names as the one for windows.
#[test]
#[ignore = "it opens the app, and takes the focus"]
fn macos_adds_its_items_to_the_window_menu() {
    let (_data, app, _events) = start(|| PAGE.to_owned()).unwrap();
    let script = format!(
        "tell application \"System Events\" to get name of menu items of menu 1 of \
         menu bar item \"Window\" of menu bar 1 of \
         (first process whose unix id is {})",
        app.process.id(),
    );

    let start = Instant::now();
    loop {
        let output = Command::new("osascript")
            .args(["-e", &script])
            .output()
            .unwrap();
        let names = String::from_utf8_lossy(&output.stdout);
        // The title of the window.
        if names.contains("Zulip - ") {
            break;
        }
        assert!(start.elapsed() < TIMEOUT, "{output:?}");
        thread::sleep(INTERVAL);
    }
}

/// macOS can block http in an app with an `Info.plist`. The bare program has none,
/// so this packages it.
#[test]
#[ignore = "it opens the app, and takes the focus"]
fn the_packaged_app_opens_an_organization_with_http() {
    let (listener, address) = app::listen().unwrap();
    // macOS never blocks "localhost" itself.
    let address = address.replace("localhost", "zulip.localhost");
    let settings = web_app::server_settings(&address);
    let (sender, requests) = mpsc::channel();
    app::serve(listener, move |path| match path {
        "/" => {
            let _ = sender.send(());
            Some(PAGE.to_owned())
        }
        "/api/v1/server_settings" => Some(settings.clone()),
        _ => None,
    });
    let mut data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let program = package(&mut data).unwrap();
    let mut command = Command::new(program);
    command.args(data.command(&[]).get_args());
    let _app = App::start(command).unwrap();

    requests.recv_timeout(TIMEOUT).unwrap();
}

/// Makes an app like the bundler of Tauri, and returns its program.
fn package(data: &mut Data) -> Result<PathBuf, Box<dyn Error>> {
    let identifier = format!("org.zulip.desktop.tauri.{}", data.profile);
    let app = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{identifier}.app"));
    let program = app.join("Contents/MacOS/zulip-desktop");
    fs::create_dir_all(app.join("Contents/MacOS"))?;
    fs::copy(env!("CARGO_BIN_EXE_zulip-desktop"), &program)?;
    let information = include_str!("../Info.plist").replacen(
        "<dict>",
        &format!(
            "<dict>
                <key>CFBundleIdentifier</key>
                <string>{identifier}</string>
                <key>CFBundleExecutable</key>
                <string>zulip-desktop</string>"
        ),
        1,
    );
    fs::write(app.join("Contents/Info.plist"), information)?;
    let home = PathBuf::from(env::var("HOME")?);
    data.folders.extend([
        app,
        home.join("Library/WebKit").join(&identifier),
        home.join("Library/Caches").join(&identifier),
    ]);
    Ok(program)
}

/// The page that loads first gets the number 0.
fn numbered(page: &'static str) -> impl Fn() -> String {
    let loads = AtomicUsize::new(0);
    move || {
        let number = loads.fetch_add(1, Ordering::Relaxed);
        page.replace("NUMBER", &number.to_string())
    }
}

/// Starts the app, and returns what its pages report.
fn start(
    page: impl Fn() -> String + Send + Sync + 'static,
) -> Result<(Data, App, Receiver<String>), Box<dyn Error>> {
    let (sender, events) = mpsc::channel();
    let (listener, address) = app::listen()?;
    let settings = web_app::server_settings(&address);
    app::serve(listener, move |path| match path {
        "/" => Some(page()),
        "/api/v1/server_settings" => Some(settings.clone()),
        _ if path.starts_with("/key/")
            || matches!(
                path,
                "/blur" | "/field_used" | "/hidden" | "/visible" | "/size/other" | "/video_starts"
            ) =>
        {
            // The test stops listening when it has its result.
            let _ = sender.send(path.to_owned());
            Some(String::new())
        }
        _ => None,
    });
    let data = Data::new(&ServerUrl::from_user_input(&address)?)?;
    let app = App::start(data.command(&[]))?;
    Ok((data, app, events))
}

fn press_with_command(user: &mut Enigo, key: char) -> InputResult<()> {
    user.key(Key::Meta, Direction::Press)?;
    user.key(Key::Unicode(key), Direction::Click)?;
    user.key(Key::Meta, Direction::Release)
}

fn is_hidden(app: &App) -> Result<bool, TryFromIntError> {
    let id = app.process.id().try_into()?;
    let app = NSRunningApplication::runningApplicationWithProcessIdentifier(id);
    Ok(app.is_some_and(|app| app.isHidden()))
}

fn toggle_full_screen(user: &mut Enigo) -> InputResult<()> {
    user.key(Key::Control, Direction::Press)?;
    user.key(Key::Meta, Direction::Press)?;
    user.key(Key::Unicode('f'), Direction::Click)?;
    user.key(Key::Meta, Direction::Release)?;
    user.key(Key::Control, Direction::Release)
}

/// Fails if the page is not hidden and then shown again.
fn wait_for_change(events: &Receiver<String>) -> Result<(), RecvTimeoutError> {
    while events.recv_timeout(TIMEOUT)? != "/hidden" {}
    while events.recv_timeout(TIMEOUT)? != "/visible" {}
    Ok(())
}

/// Types until a key reaches the page in the right place.
fn type_until(user: &mut Enigo, events: &Receiver<String>, expected: &str) {
    let start = Instant::now();
    let mut last_event = None;
    loop {
        assert!(
            start.elapsed() < TIMEOUT,
            "the page never got {expected}, and last {last_event:?}"
        );
        assert!(user.key(Key::Unicode('q'), Direction::Click).is_ok());
        let next_press = Instant::now() + INTERVAL;
        while let Ok(event) =
            events.recv_timeout(next_press.saturating_duration_since(Instant::now()))
        {
            if event == expected {
                return;
            }
            last_event = Some(event);
        }
    }
}

const PROBE_PAGE: &str = r#"<!DOCTYPE html>
<title>Zulip</title>
<video controls></video>
<script>
    const tell = (text) => fetch(`/key/probe/${encodeURIComponent(text)}`);
    const state = () => `${Math.round(performance.now())}ms focus=${document.hasFocus()} visible=${document.visibilityState} active=${navigator.userActivation?.isActive} size=${innerWidth}x${innerHeight}/${screen.width}x${screen.height}`;
    addEventListener("fullscreenchange", () => {
        tell(`change ${document.fullscreenElement !== null} ${state()}`);
        if (document.fullscreenElement !== null) fetch("/video_starts");
    });
    addEventListener("fullscreenerror", () => tell(`fullscreenerror ${state()}`));
    for (const name of ["focus", "blur"]) addEventListener(name, () => tell(`${name} ${state()}`));
    addEventListener("keydown", ({key}) => {
        if (key === "v") {
            tell(`v ${state()}`);
            document.querySelector("video").requestFullscreen().then(
                () => tell(`resolved ${state()}`),
                (error) => tell(`rejected ${error} ${state()}`),
            );
        } else fetch(`/key/${key}`);
    });
</script>
"#;

#[test]
#[ignore = "probe"]
fn probe_video() {
    let mut failures = 0;
    for round in 0..40 {
        let (_data, _app, events) = start(|| PROBE_PAGE.to_owned()).unwrap();
        let mut user = Enigo::new(&enigo::Settings::default()).unwrap();
        type_until(&mut user, &events, "/key/q");
        let pressed = Instant::now();
        user.key(Key::Unicode('v'), Direction::Click).unwrap();
        let mut log = Vec::new();
        let mut is_started = false;
        while pressed.elapsed() < Duration::from_secs(12) {
            if let Ok(event) = events.recv_timeout(Duration::from_millis(200)) {
                log.push(format!("{:?} {event}", pressed.elapsed()));
                if event == "/video_starts" {
                    is_started = true;
                    break;
                }
            }
        }
        println!("PROBE {round} started={is_started} {:?}", pressed.elapsed());
        if !is_started {
            failures += 1;
            for line in &log {
                println!("PROBE   {line}");
            }
            let _ = Command::new("screencapture").args(["-x", "/tmp/failed.png"]).status();
            for key in ['q', 'v', 'q'] {
                user.key(Key::Unicode(key), Direction::Click).unwrap();
                let since = Instant::now();
                while since.elapsed() < Duration::from_secs(4) {
                    if let Ok(event) = events.recv_timeout(Duration::from_millis(200)) {
                        println!("PROBE   after {key}: {event}");
                    }
                }
            }
        }
    }
    println!("PROBE failures {failures}");
}
