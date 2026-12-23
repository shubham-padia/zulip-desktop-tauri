//! Checks that a page of another site can't use the bridge while the page of the
//! organization is on its way.
//!
//! `WebKitGTK` already has the address of the organization then, so this starts
//! the real app. The app stays hidden.

#![cfg(target_os = "linux")]

mod app;
mod web_app;

use std::{
    net::TcpListener,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);

/// This page may use the bridge.
const OWN_PAGE: &str = r#"<!DOCTYPE html>
<script type="module">
    await __TAURI_INTERNALS__.invoke("close_notification", {number: 1});
    location = "OTHER_SITE";
</script>
"#;

/// Goes back to the organization, but its server hangs up. So the app loads the
/// organization's page, and this one stays until the server answers.
const OTHER_PAGE: &str = r#"<!DOCTYPE html>
<script type="module">
    location = "OWN_SITE/hang-up";
    let result;
    do {
        await new Promise((resolve) => setTimeout(resolve, 100));
        result = await __TAURI_INTERNALS__
            .invoke("close_notification", {number: 1})
            .then(() => "allowed", (error) => error);
        // Tauri refuses this while the web view has the address of this page.
    } while (result.includes("not allowed on"));
    // A page can't reach its server while the web view loads another one.
    setInterval(() => {
        window.stop();
        fetch(`/result/${result}`);
    }, 100);
</script>
"#;

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn another_site_cannot_use_the_bridge_while_a_page_arrives() {
    let (own_listener, own_address) = app::listen().unwrap();
    let (other_listener, other_address) = app::listen().unwrap();
    let other_page = OTHER_PAGE.replace("OWN_SITE", &own_address);
    let (sender, results) = mpsc::channel();
    app::serve(other_listener, move |path| {
        if let Some(result) = path.strip_prefix("/result/") {
            // The test stops listening when it has its result.
            let _ = sender.send(result.to_owned());
        }
        (path == "/").then(|| other_page.clone())
    });
    let own_page = OWN_PAGE.replace("OTHER_SITE", &other_address);
    serve_once(
        own_listener,
        own_page,
        web_app::server_settings(&own_address),
    );
    let data = Data::new(&ServerUrl::from_user_input(&own_address).unwrap()).unwrap();
    let _app = App::start(data.command(&["--hidden"])).unwrap();

    let result = results.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(result, "not_an_organization");
}

/// Starts a server that gives each account its page only once.
fn serve_once(listener: TcpListener, page: String, settings: String) {
    let page_count = Arc::new(AtomicU32::new(0));
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let page_count = page_count.clone();
            let page = page.clone();
            let settings = settings.clone();
            thread::spawn(move || match app::read_path(&stream)?.as_str() {
                "/" if page_count.fetch_add(1, Ordering::Relaxed) < 2 => {
                    app::respond(&stream, Some(page))
                }
                "/" => loop {
                    thread::park();
                },
                "/api/v1/server_settings" => app::respond(&stream, Some(settings)),
                "/hang-up" => Ok(()),
                _ => app::respond(&stream, None::<String>),
            });
        }
    });
}
