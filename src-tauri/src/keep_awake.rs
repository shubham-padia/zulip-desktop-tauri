//! Keeps the pages running on macOS while the user can't see them.
//!
//! macOS gives such a page the lowest priority. While other apps use the
//! processor, it can then stand still for minutes, and new messages would
//! arrive late. A call from the app raises the priority for a moment, which
//! is enough for the page to handle what has arrived.

use std::{thread, time::Duration};

use tauri::{AppHandle, Manager};

use crate::pages;

/// How late a message can be.
const INTERVAL: Duration = Duration::from_secs(3);

pub(crate) fn start(app: &AppHandle) {
    let app = app.clone();
    thread::spawn(move || {
        loop {
            thread::sleep(INTERVAL);
            for (label, webview) in app.webviews() {
                if pages::organization_id(&label).is_some()
                    && let Err(error) = webview.eval("0")
                {
                    log::warn!("Could not keep {label} awake: {error}");
                }
            }
        }
    });
}
