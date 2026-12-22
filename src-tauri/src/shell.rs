//! The app's window, and the page in it that shows the app's own controls.

use tauri::{
    LogicalPosition, LogicalSize, Manager, WebviewUrl, webview::WebviewBuilder,
    window::WindowBuilder,
};

const WINDOW_LABEL: &str = "main";
const WEBVIEW_LABEL: &str = "shell";
const DEFAULT_SIZE: LogicalSize<f64> = LogicalSize::new(1100.0, 720.0);
const MINIMUM_SIZE: LogicalSize<f64> = LogicalSize::new(500.0, 400.0);

/// Opens the window.
///
/// The window has no page of its own. The shell is a web view inside it, like
/// the page of each organization, so that they can be placed side by side.
pub(crate) fn open(app: &impl Manager<tauri::Wry>, is_visible: bool) -> tauri::Result<()> {
    let window = WindowBuilder::new(app, WINDOW_LABEL)
        .title("Zulip")
        .inner_size(DEFAULT_SIZE.width, DEFAULT_SIZE.height)
        .min_inner_size(MINIMUM_SIZE.width, MINIMUM_SIZE.height)
        .visible(is_visible)
        .build()?;
    let size = window.inner_size()?;
    window.add_child(
        WebviewBuilder::new(WEBVIEW_LABEL, WebviewUrl::default()).auto_resize(),
        LogicalPosition::new(0, 0),
        size,
    )?;
    Ok(())
}

/// Brings the window in front of others, wherever it was.
pub(crate) fn show(app: &impl Manager<tauri::Wry>) -> tauri::Result<()> {
    let Some(window) = app.get_window(WINDOW_LABEL) else {
        return Ok(());
    };
    window.show()?;
    window.unminimize()?;
    window.set_focus()
}
