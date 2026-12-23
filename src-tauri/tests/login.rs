//! Checks that a login which ends in the browser comes back to the page through
//! the clipboard.
//!
//! Only the web view, the app and the system's clipboard together show that, so
//! this starts the real app. The app reads the clipboard only while the user is
//! in the page, so its window takes the focus.
//!
//! The shell gives the page its place, so it has to be a part of the app. Run
//! `pnpm build:ui`, and then this with `--features tauri/custom-protocol`. It
//! needs a window manager that gives the window the keyboard.

// On the other systems, this would replace what the developer copied.
#![cfg(target_os = "linux")]

mod app;
mod web_app;

use std::{sync::mpsc, time::Duration};

use arboard::Clipboard;
use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);

/// The page also does what the server does: it encrypts the token with the key
/// that the web app gave to the browser.
const PAGE: &str = r#"<!DOCTYPE html>
<script>
    const encode = (text) => new TextEncoder().encode(text);
    const to_hex = (bytes) => [...bytes].map((byte) => byte.toString(16).padStart(2, "0")).join("");

    async function encrypt(key, token) {
        const iv = crypto.getRandomValues(new Uint8Array(12));
        const imported = await crypto.subtle.importKey("raw", key, "AES-GCM", false, ["encrypt"]);
        const encrypted = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, imported, token);
        return to_hex(iv) + to_hex(new Uint8Array(encrypted));
    }

    async function log_in() {
        const { key, pasted } = electron_bridge.decrypt_clipboard(1);
        await fetch(`/copy/${await encrypt(key, encode("a-login-token"))}`);
        await fetch(`/token/${await pasted}`);
    }

    const timer = setInterval(() => {
        if (document.hasFocus()) {
            clearInterval(timer);
            log_in();
        }
    }, 100);
</script>
"#;

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn a_login_comes_back_from_the_browser() {
    let (sender, requests) = mpsc::channel();
    let (listener, address) = app::listen().unwrap();
    let settings = web_app::server_settings(&address);
    app::serve(listener, move |path| {
        // The test stops listening when it has its result.
        let _ = sender.send(path.to_owned());
        match path {
            "/" => Some(PAGE.to_owned()),
            "/api/v1/server_settings" => Some(settings.clone()),
            _ => Some(String::new()),
        }
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let _app = App::start(data.command(&[])).unwrap();
    let next = |prefix: &str| loop {
        let path = requests.recv_timeout(TIMEOUT).unwrap();
        if let Some(rest) = path.strip_prefix(prefix) {
            return rest.to_owned();
        }
    };

    let encrypted_token = next("/copy/");
    // Under X11, what a program copied is gone when it ends.
    let mut clipboard = Clipboard::new().unwrap();
    clipboard.set_text(encrypted_token).unwrap();

    assert_eq!(next("/token/"), "a-login-token");
}
