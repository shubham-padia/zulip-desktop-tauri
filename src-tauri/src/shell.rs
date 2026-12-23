//! The app's window, and the page in it that shows the app's own controls.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, Theme, Url, WebviewUrl, Window, WindowEvent,
    is_dev,
    utils::config::{BackgroundThrottlingPolicy, Color},
    webview::{NewWindowResponse, WebviewBuilder},
    window::WindowBuilder,
};
use zulip_desktop_core::{self as core, State, WindowContent};

#[cfg(target_os = "macos")]
use tauri::TitleBarStyle;
#[cfg(not(windows))]
use {tauri::async_runtime, tokio::time};

#[cfg(windows)]
use winsafe::HWND;

#[cfg(windows)]
use crate::badge;
#[cfg(target_os = "linux")]
use crate::menu;
use crate::{
    app_state::{self, AppState, lock},
    arguments::Arguments,
    custom_css,
    i18n::{display_name, tr},
    links, pages,
    print::PrintLimit,
    proxy, restart, window_place,
};

#[cfg(target_os = "macos")]
pub(crate) mod full_screen;

const WINDOW_LABEL: &str = "main";
pub(crate) const WEBVIEW_LABEL: &str = "shell";
const MINIMUM_SIZE: LogicalSize<f64> = LogicalSize::new(500.0, 400.0);

/// The colors behind a page until it is drawn, in the light and the dark theme.
/// They are `--c-bg` and `--web-bg` in `ui/design/tokens.css`.
const FRAME_COLORS: [Color; 2] = [Color(0x2a, 0x26, 0x4a, 0xff), Color(0x38, 0x32, 0x67, 0xff)];
const PAGE_COLORS: [Color; 2] = [Color(0xf0, 0xf0, 0xf0, 0xff), Color(0x1c, 0x1c, 0x1c, 0xff)];

const FOCUS_INTERVAL: Duration = Duration::from_secs(1);

/// Whether the window has the colors of the dark theme, once it has any.
#[derive(Default)]
pub(crate) struct ShownColors(Mutex<Option<bool>>);

/// Opens the window.
///
/// The window has no page of its own. The shell is a web view inside it, like
/// the page of each organization, so that they can be placed side by side.
pub(crate) fn open(app: &AppHandle, arguments: &Arguments) -> tauri::Result<()> {
    let is_restart = restart::finish(app);
    let starts_hidden =
        arguments.is_hidden || app.state::<AppState>().settings().start_minimized && !is_restart;
    let builder = WindowBuilder::new(app, WINDOW_LABEL)
        .title(title(app))
        .min_inner_size(MINIMUM_SIZE.width, MINIMUM_SIZE.height)
        .visible(!starts_hidden)
        .focused(!arguments.is_unfocused);
    // The other styles put the web views under the title bar.
    #[cfg(target_os = "macos")]
    let builder = builder.title_bar_style(TitleBarStyle::Transparent);
    let window = window_place::build(app, builder, starts_hidden)?;
    // `show_window` leaves out what the window contains.
    #[cfg(target_os = "linux")]
    gtk::prelude::WidgetExt::show_all(&window.default_vbox()?);
    let size = window.inner_size()?;
    proxy::open_webview(
        &window,
        None,
        // Without this, it isn't drawn while another app covers the window.
        WebviewBuilder::new(WEBVIEW_LABEL, WebviewUrl::default())
            .auto_resize()
            .background_color(choose(FRAME_COLORS, is_dark(app, &window)))
            .background_throttling(BackgroundThrottlingPolicy::Disabled)
            .on_navigation({
                let app = app.clone();
                move |url| is_own_page(url, app.config().build.dev_url.as_ref())
            })
            .on_new_window(|url, _| {
                links::open_in_browser(&url);
                NewWindowResponse::Deny
            }),
        LogicalPosition::new(0.0, 0.0),
        size,
    )?;
    show_colors(app);
    #[cfg(target_os = "linux")]
    {
        menu::listen_for_keys(app, &window)?;
        follow_size(app)?;
        draw_when_uncovered(&window)?;
        watch_for_crash(app)?;
    }
    // The app took the focus before it read this setting.
    #[cfg(target_os = "macos")]
    if starts_hidden {
        hide(app)?;
    }
    let app = app.clone();
    let focus_events = FocusEvents::default();
    window.on_window_event(move |event| match event {
        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
            pages::lay_out(&app);
            follow_full_screen(&app);
            window_place::changed(&app);
        }
        WindowEvent::Moved(_) => window_place::changed(&app),
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            close(&app);
        }
        WindowEvent::Focused(true) if focus_events.is_new(Instant::now()) => {
            pages::focus(&app);
            custom_css::window_focused(&app);
            app.state::<PrintLimit>()
                .window_got_keyboard(Instant::now());
            #[cfg(windows)]
            badge::show_again(&app);
        }
        WindowEvent::ThemeChanged(_) => show_colors(&app),
        _ => {}
    });
    Ok(())
}

/// When the window last got the focus.
///
/// If the app gives the focus to a web view that has it already, WebView2 takes
/// it away for a moment. Tauri then says that the window got the focus. If the
/// app followed that, it would never end, and the user could not type.
#[derive(Default)]
struct FocusEvents(Mutex<Option<Instant>>);

impl FocusEvents {
    fn is_new(&self, now: Instant) -> bool {
        let mut last = lock(&self.0);
        let is_new =
            !cfg!(windows) || last.is_none_or(|last| now.duration_since(last) >= FOCUS_INTERVAL);
        if is_new {
            *last = Some(now);
        }
        is_new
    }
}

/// Whether the shell may go to an address. Another site in its place would look
/// like a part of the app.
fn is_own_page(url: &Url, development_url: Option<&Url>) -> bool {
    let is_bundled = if cfg!(windows) {
        url.scheme() == "http" && url.host_str() == Some("tauri.localhost")
    } else {
        url.scheme() == "tauri"
    };
    is_bundled || is_dev() && development_url.is_some_and(|own| own.origin() == url.origin())
}

/// Places the pages again when the shell has a new size. The menu bar changes
/// that size without an event for the window, and comes after such an event. The
/// window can also say later that it is in full screen.
#[cfg(target_os = "linux")]
fn follow_size(app: &AppHandle) -> tauri::Result<()> {
    use std::cell::Cell;

    use gtk::{gdk::WindowState, glib, prelude::WidgetExt};

    let (Some(window), Some(shell)) = (window(app), app.get_webview(WEBVIEW_LABEL)) else {
        return Ok(());
    };
    let app_to_change = app.clone();
    window
        .gtk_window()?
        .connect_window_state_event(move |_, event| {
            if event.changed_mask().contains(WindowState::FULLSCREEN) {
                pages::lay_out(&app_to_change);
                follow_full_screen(&app_to_change);
            }
            glib::Propagation::Proceed
        });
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

/// Draws the window again when nothing covers it any longer.
///
/// A menu is also a window. On a desktop without a compositor, WebKitGTK leaves
/// the area where it was gray in web views that are on top of each other.
#[cfg(target_os = "linux")]
fn draw_when_uncovered(window: &Window) -> tauri::Result<()> {
    use gtk::{
        gdk::{EventMask, EventVisibility, VisibilityState},
        glib,
        prelude::{WidgetExt, WidgetExtManual},
    };

    let window = window.gtk_window()?;
    window.add_events(EventMask::VISIBILITY_NOTIFY_MASK);
    window.connect_event(|window, event| {
        let visibility = event
            .downcast_ref::<EventVisibility>()
            .map(EventVisibility::state);
        if visibility == Some(VisibilityState::Unobscured) {
            window.queue_draw();
        }
        glib::Propagation::Proceed
    });
    Ok(())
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

/// Tells the shell, which says how to leave the full screen. A video has its own
/// way to do that, and macOS shows it in another window.
pub(crate) fn follow_full_screen(app: &AppHandle) {
    let covers_screen =
        window(app).is_some_and(|window| matches!(covers_screen(&window), Ok(true)));
    let is_full_screen =
        covers_screen && (cfg!(target_os = "macos") || !pages::has_video(app, covers_screen));
    if is_full_screen != app.state::<AppState>().read(State::is_full_screen) {
        app_state::change(app, |state| state.set_full_screen(is_full_screen));
        // At the end of the full screen, Tauri takes the keyboard from the web
        // view that had it.
        #[cfg(target_os = "macos")]
        if !is_full_screen {
            pages::focus(app);
            full_screen::finish_close(app);
        }
    }
}

/// Whether the window is in full screen, also if a web view did that for a
/// video. On Linux, `is_fullscreen` only knows what the app itself did.
pub(crate) fn covers_screen(window: &Window) -> tauri::Result<bool> {
    #[cfg(target_os = "linux")]
    {
        use gtk::{gdk::WindowState, prelude::WidgetExt};

        let gdk_window = window.gtk_window()?.window();
        Ok(gdk_window.is_some_and(|window| window.state().contains(WindowState::FULLSCREEN)))
    }
    #[cfg(not(target_os = "linux"))]
    window.is_fullscreen()
}

fn title(app: &AppHandle) -> String {
    let content = app
        .state::<AppState>()
        .read(|state| match state.window_content() {
            WindowContent::Organization(organization) => display_name(state, organization),
            WindowContent::AddOrganization => tr("Add organization"),
            WindowContent::Settings => tr("Settings"),
        });
    format!("Zulip - {content}")
}

/// Shows the state in the title. The language has to be up to date before.
pub(crate) fn update_title(app: &AppHandle) {
    if let Some(window) = window(app)
        && let Err(error) = window.set_title(&title(app))
    {
        log::error!("Could not change the title of the window: {error}");
    }
}

/// Changes the colors behind the pages after a change of the theme.
pub(crate) fn show_colors(app: &AppHandle) {
    let Some(window) = window(app) else { return };
    let is_dark = is_dark(app, &window);
    if lock(&app.state::<ShownColors>().0).replace(is_dark) == Some(is_dark) {
        return;
    }
    let frame = choose(FRAME_COLORS, is_dark);
    let mut results = Vec::new();
    // This would also color the title bar of macOS and the menu bar of Linux,
    // but not the text in them.
    if cfg!(windows) {
        results.push(window.set_background_color(Some(frame)));
    }
    for webview in window.webviews() {
        let color = if webview.label() == WEBVIEW_LABEL {
            frame
        } else {
            choose(PAGE_COLORS, is_dark)
        };
        results.push(webview.set_background_color(Some(color)));
    }
    for error in results.into_iter().filter_map(Result::err) {
        log::error!("Could not change a background color: {error}");
    }
}

/// The color behind the page of an organization.
pub(crate) fn page_background(app: &AppHandle, window: &Window) -> Color {
    choose(PAGE_COLORS, is_dark(app, window))
}

fn is_dark(app: &AppHandle, window: &Window) -> bool {
    let theme = app.state::<AppState>().settings().theme;
    match theme {
        core::Theme::Automatic => matches!(window.theme(), Ok(Theme::Dark)),
        core::Theme::Light => false,
        core::Theme::Dark => true,
    }
}

fn choose([light, dark]: [Color; 2], is_dark: bool) -> Color {
    if is_dark { dark } else { light }
}

/// Hides the window, so that messages still arrive, or quits.
fn close(app: &AppHandle) {
    let quits = app.state::<AppState>().settings().quit_on_close;
    if quits {
        restart::quit(app);
        return;
    }
    // macOS doesn't hide a window that is in full screen.
    #[cfg(target_os = "macos")]
    if full_screen::leave_to_close(app) {
        return;
    }
    if let Err(error) = hide(app) {
        log::error!("Could not hide the window: {error}");
    }
}

pub(crate) fn hide(app: &AppHandle) -> tauri::Result<()> {
    // Nobody can tell afterwards.
    window_place::save(app);
    // This gives the focus to another app.
    #[cfg(target_os = "macos")]
    app.hide()?;
    #[cfg(not(target_os = "macos"))]
    if let Some(window) = window(app) {
        window.hide()?;
    }
    Ok(())
}

/// Shows the window, or hides it if the user can see it.
#[cfg(not(target_os = "macos"))]
pub(crate) fn toggle(app: &AppHandle) {
    if !is_visible(app) {
        show(app);
    } else if let Err(error) = hide(app) {
        log::error!("Could not hide the window: {error}");
    }
}

pub(crate) fn window(app: &AppHandle) -> Option<Window> {
    app.get_window(WINDOW_LABEL)
}

/// Whether the user works in the window, and not in another app.
///
/// On Windows, Tauri says no from the moment when the app hides the page that
/// had the keyboard, although no other app has it. So this asks the system.
#[cfg(windows)]
pub(crate) fn has_focus(app: &AppHandle) -> bool {
    let window = window(app).and_then(|window| window.hwnd().ok());
    let in_front = HWND::GetForegroundWindow();
    matches!((window, in_front), (Some(window), Some(in_front)) if window.0 == in_front.ptr())
}

/// Whether the user works in the window, and not in another app.
#[cfg(not(windows))]
pub(crate) fn has_focus(app: &AppHandle) -> bool {
    window(app).is_some_and(|window| window.is_focused().unwrap_or_default())
}

/// Whether the window is open. Others can still cover it.
pub(crate) fn is_visible(app: &AppHandle) -> bool {
    window(app).is_some_and(|window| {
        window.is_visible().unwrap_or_default() && !window.is_minimized().unwrap_or_default()
    })
}

/// Brings the window in front of others, wherever it was.
pub(crate) fn show(app: &AppHandle) {
    if let Err(error) = try_show(app) {
        log::error!("Could not show the window: {error}");
    }
}

/// Brings the window in front of others after a click outside of the app.
///
/// Wayland only allows this with a token, which the desktop gives to the app that
/// the user clicked.
#[cfg_attr(
    not(target_os = "linux"),
    expect(unused_variables, reason = "the other systems have no tokens")
)]
pub(crate) fn raise(app: &AppHandle, activation_token: Option<&str>) {
    #[cfg(target_os = "linux")]
    if let Some(token) = activation_token
        && let Err(error) = activate(app, token)
    {
        log::error!("Could not bring the window to the front: {error}");
    }
    show(app);
}

#[cfg(target_os = "linux")]
fn activate(app: &AppHandle, token: &str) -> tauri::Result<()> {
    use gtk::prelude::GtkWindowExt;

    let Some(window) = window(app) else {
        return Ok(());
    };
    let window_to_activate = window.clone();
    let token = token.to_owned();
    window.run_on_main_thread(move || match window_to_activate.gtk_window() {
        Ok(window) => window.set_startup_id(&token),
        Err(error) => log::error!("Could not activate the window: {error}"),
    })
}

/// Gives the keyboard to the app's own page, inside of the window.
pub(crate) fn focus(app: &AppHandle) {
    if let Some(Err(error)) = app
        .get_webview(WEBVIEW_LABEL)
        .map(|webview| webview.set_focus())
    {
        log::error!("Could not focus the shell: {error}");
    }
}

/// Gives the keyboard to the list of organizations. `ui/shell.ts` listens for
/// this event.
pub(crate) fn focus_rail(app: &AppHandle) -> tauri::Result<()> {
    focus(app);
    app.get_webview(WEBVIEW_LABEL).map_or(Ok(()), |webview| {
        webview.eval(r#"window.dispatchEvent(new Event("focus-rail"));"#)
    })
}

fn try_show(app: &AppHandle) -> tauri::Result<()> {
    #[cfg(target_os = "macos")]
    {
        full_screen::forget_close(app);
        app.show()?;
    }
    let Some(window) = window(app) else {
        return Ok(());
    };
    show_window(&window)?;
    window.unminimize()?;
    window.set_focus()
}

#[cfg(not(target_os = "linux"))]
fn show_window(window: &Window) -> tauri::Result<()> {
    window.show()
}

/// Shows the window, and leaves the hidden pages hidden. `Window::show` shows
/// them too, and one can cover the page of the active organization.
#[cfg(target_os = "linux")]
fn show_window(window: &Window) -> tauri::Result<()> {
    use gtk::prelude::WidgetExt;

    let window_to_show = window.clone();
    window.run_on_main_thread(move || match window_to_show.gtk_window() {
        Ok(window) => window.show(),
        Err(error) => log::error!("Could not show the window: {error}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn the_focus_that_the_app_moves_itself_is_not_news() {
        let events = FocusEvents::default();
        let start = Instant::now();

        assert!(events.is_new(start));
        assert!(!events.is_new(start + Duration::from_millis(10)));
        assert!(events.is_new(start + FOCUS_INTERVAL));
    }

    #[test]
    fn only_the_pages_of_the_app_open_in_the_shell() {
        let own = if cfg!(windows) {
            "http://tauri.localhost/"
        } else {
            "tauri://localhost/"
        };
        for (address, is_own) in [
            (own, true),
            ("https://example.com/", false),
            ("https://tauri.localhost.example.com/", false),
            ("data:text/html,Zulip", false),
            ("file:///etc/passwd", false),
        ] {
            assert_eq!(
                is_own_page(&address.parse().unwrap(), None),
                is_own,
                "{address}"
            );
        }
    }
}
