//! The app's window, and the page in it that shows the app's own controls.

use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, WebviewUrl, Window, WindowEvent,
    utils::config::BackgroundThrottlingPolicy, webview::WebviewBuilder, window::WindowBuilder,
};
use zulip_desktop_core::State;

#[cfg(target_os = "macos")]
use tauri::TitleBarStyle;
#[cfg(not(windows))]
use {std::time::Duration, tauri::async_runtime, tokio::time};

use crate::{app_state::AppState, arguments::Arguments, pages};

const WINDOW_LABEL: &str = "main";
pub(crate) const WEBVIEW_LABEL: &str = "shell";
const DEFAULT_SIZE: LogicalSize<f64> = LogicalSize::new(1100.0, 720.0);
const MINIMUM_SIZE: LogicalSize<f64> = LogicalSize::new(500.0, 400.0);

/// Opens the window.
///
/// The window has no page of its own. The shell is a web view inside it, like
/// the page of each organization, so that they can be placed side by side.
pub(crate) fn open(app: &AppHandle, arguments: &Arguments) -> tauri::Result<()> {
    let builder = WindowBuilder::new(app, WINDOW_LABEL)
        .title(app.state::<AppState>().read(State::title))
        .inner_size(DEFAULT_SIZE.width, DEFAULT_SIZE.height)
        .min_inner_size(MINIMUM_SIZE.width, MINIMUM_SIZE.height)
        .visible(!arguments.is_hidden)
        .focused(!arguments.is_unfocused);
    // The other styles put the web views under the title bar.
    #[cfg(target_os = "macos")]
    let builder = builder.title_bar_style(TitleBarStyle::Transparent);
    let window = builder.build()?;
    let size = window.inner_size()?;
    window.add_child(
        // Without this, it isn't drawn while another app covers the window.
        WebviewBuilder::new(WEBVIEW_LABEL, WebviewUrl::default())
            .auto_resize()
            .background_throttling(BackgroundThrottlingPolicy::Disabled),
        LogicalPosition::new(0, 0),
        size,
    )?;
    #[cfg(target_os = "linux")]
    {
        follow_size(app)?;
        watch_for_crash(app)?;
    }
    let app = app.clone();
    window.on_window_event(move |event| {
        if matches!(
            event,
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }
        ) {
            pages::lay_out(&app);
        }
    });
    Ok(())
}

/// Places the pages again when the shell has a new size. The menu bar changes
/// that size without an event for the window, and comes after such an event.
#[cfg(target_os = "linux")]
fn follow_size(app: &AppHandle) -> tauri::Result<()> {
    use std::cell::Cell;

    use gtk::prelude::WidgetExt;

    let Some(shell) = app.get_webview(WEBVIEW_LABEL) else {
        return Ok(());
    };
    let app = app.clone();
    shell.with_webview(move |webview| {
        let last_size = Cell::new((0, 0));
        webview.inner().connect_size_allocate(move |_, place| {
            let size = (place.width(), place.height());
            if last_size.replace(size) != size {
                pages::lay_out(&app);
            }
        });
    })
}

/// Tauri only does this on macOS. On Windows, WebView2 shows a page with a
/// button to load the crashed one again.
#[cfg(target_os = "linux")]
fn watch_for_crash(app: &AppHandle) -> tauri::Result<()> {
    use webkit2gtk::WebViewExt;

    let Some(shell) = app.get_webview(WEBVIEW_LABEL) else {
        return Ok(());
    };
    let app = app.clone();
    shell.with_webview(move |webview| {
        webview
            .inner()
            .connect_web_process_terminated(move |_, _| recover(&app));
    })
}

/// Loads the shell again after it crashed.
#[cfg(not(windows))]
pub(crate) fn recover(app: &AppHandle) {
    log::error!("The shell crashed");
    let app = app.clone();
    async_runtime::spawn(async move {
        // It can crash again at once.
        time::sleep(Duration::from_secs(1)).await;
        if let Some(shell) = app.get_webview(WEBVIEW_LABEL)
            && let Err(error) = shell.reload()
        {
            log::error!("Could not load the shell again: {error}");
        }
    });
}

/// Shows the state in the parts of the window that the system draws.
pub(crate) fn update(app: &AppHandle) {
    let Some(window) = window(app) else { return };
    let title = app.state::<AppState>().read(State::title);
    if let Err(error) = window.set_title(&title) {
        log::error!("Could not change the title of the window: {error}");
    }
}

pub(crate) fn window(app: &AppHandle) -> Option<Window> {
    app.get_window(WINDOW_LABEL)
}

/// Brings the window in front of others, wherever it was.
pub(crate) fn show(app: &AppHandle) -> tauri::Result<()> {
    let Some(window) = window(app) else {
        return Ok(());
    };
    window.show()?;
    window.unminimize()?;
    window.set_focus()
}
