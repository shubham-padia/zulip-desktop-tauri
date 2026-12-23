//! Checks that a page opens by itself after an outage.
//!
//! The core decides when to try again. This starts the real app, which
//! has to do that. The app stays hidden.

mod app;
mod web_app;

use std::{fs, io, net::TcpListener, sync::mpsc, thread, time::Duration};

use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

/// Where the app asks whether the server works.
const SETTINGS: &str = "/api/v1/server_settings";
/// Far more than the first pauses between two attempts.
const TIMEOUT: Duration = Duration::from_secs(60);

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn the_page_opens_when_the_server_is_back() {
    let (listener, address) = app::listen().unwrap();
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let _app = App::start(data.command(&["--hidden"])).unwrap();
    // Once for each account, and then once more after a pause. By then, no page
    // still tries to open: some web views do that twice at once.
    let listener = hang_up(listener, SETTINGS, 3).unwrap();

    let settings = web_app::server_settings(&address);
    let (sender, requests) = mpsc::channel();
    app::serve(listener, move |path| {
        // The test stops listening when it has its result.
        let _ = sender.send(path.to_owned());
        match path {
            "/" => Some(String::new()),
            SETTINGS => Some(settings.clone()),
            _ => None,
        }
    });

    // The app saves what the server says before it loads the page. A page that was
    // slow to start can still come before that.
    let mut saved = String::new();
    while !saved.contains(r#""name": "Test""#) {
        while requests.recv_timeout(TIMEOUT).unwrap() != "/" {}
        saved = fs::read_to_string(data.folders[0].join("organizations.json")).unwrap();
    }
}

/// macOS doesn't tell the app that a page could not load.
#[cfg(not(target_os = "macos"))]
#[test]
#[ignore = "it opens the app, so it needs a display"]
fn the_login_opens_when_its_site_is_back() {
    let (listener, address) = app::listen().unwrap();
    let (login_listener, login_address) = app::listen().unwrap();
    let settings = web_app::server_settings(&address);
    let log_in = format!("<script>location = '{login_address}/sso'</script>");
    app::serve(listener, move |path| match path {
        "/" => Some(log_in.clone()),
        SETTINGS => Some(settings.clone()),
        _ => None,
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let _app = App::start(data.command(&["--hidden"])).unwrap();

    // Each account can try twice at once.
    let login_listener = hang_up(login_listener, "/sso", 5).unwrap();
    let (sender, requests) = mpsc::channel();
    app::serve(login_listener, move |path| {
        // The test stops listening when it has its result.
        let _ = sender.send(path.to_owned());
        Some(String::new())
    });
    assert_eq!(requests.recv_timeout(TIMEOUT).unwrap(), "/sso");
}

/// Hangs up until the app has asked for `path` this often.
fn hang_up(listener: TcpListener, path: &'static str, count: u32) -> io::Result<TcpListener> {
    let (sender, listeners) = mpsc::channel();
    thread::spawn(move || sender.send(refuse(listener, path, count)));
    listeners.recv_timeout(TIMEOUT).map_err(io::Error::other)?
}

fn refuse(listener: TcpListener, path: &str, count: u32) -> io::Result<TcpListener> {
    let mut request_count = 0;
    while request_count < count {
        let (stream, _) = listener.accept()?;
        // A web view can open a connection and not use it. On macOS, this fails if
        // the web view has closed it already.
        let is_open = stream
            .set_read_timeout(Some(Duration::from_secs(1)))
            .is_ok();
        if is_open && app::read_path(&stream).is_ok_and(|requested| requested == path) {
            request_count += 1;
        }
    }
    Ok(listener)
}
