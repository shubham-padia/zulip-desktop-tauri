//! What Tauri and `WebKitGTK` leave to the app in its own window.

use std::cell::Cell;

use gtk::{
    atk,
    gdk::{EventMask, EventVisibility, VisibilityState, WindowState},
    glib::{self, subclass::SignalId},
    prelude::{GtkWindowExt, ObjectExt, StaticType, WidgetExt, WidgetExtManual},
};
use tauri::{AppHandle, Manager, Window, window::Color};
use webkit2gtk::WebViewExt;

use super::{WEBVIEW_LABEL, follow_full_screen, recover, window};
use crate::{organization_menu::KeyMenu, pages};

/// Places the pages again when the shell has a new size. The menu bar changes
/// that size without an event for the window, and comes after such an event. The
/// window can also say later that it is in full screen.
pub(super) fn follow_size(app: &AppHandle) -> tauri::Result<()> {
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

/// Gives the window its color before the shell has drawn anything. Until then,
/// `WebKitGTK` draws nothing, and the window would have the color of the desktop's
/// theme, which is often light.
pub(super) fn color_first_frame(app: &AppHandle, color: Color) -> tauri::Result<()> {
    let Some(shell) = app.get_webview(WEBVIEW_LABEL) else {
        return Ok(());
    };
    shell.with_webview(move |webview| {
        webview.inner().connect_draw(move |_, context| {
            let Color(red, green, blue, _) = color;
            let [red, green, blue] = [red, green, blue].map(|part| f64::from(part) / 255.0);
            context.set_source_rgb(red, green, blue);
            if let Err(error) = context.paint() {
                log::warn!("Could not color the window: {error}");
            }
            glib::Propagation::Proceed
        });
    })
}

/// Draws the window again when nothing covers it any longer.
///
/// A menu is also a window. On a desktop without a compositor, WebKitGTK leaves
/// the area where it was gray in web views that are on top of each other.
pub(super) fn draw_when_uncovered(window: &Window) -> tauri::Result<()> {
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

/// Notes whether a menu takes the focus while it is open. The events of Tauri
/// only come after that.
pub(super) fn follow_key_menu(app: &AppHandle, window: &Window) -> tauri::Result<()> {
    let app = app.clone();
    window.gtk_window()?.connect_focus_out_event(move |_, _| {
        app.state::<KeyMenu>().window_lost_focus();
        glib::Propagation::Proceed
    });
    Ok(())
}

/// Tauri only does this on macOS. On Windows, WebView2 shows a page with a
/// button to load the crashed one again.
pub(super) fn watch_for_crash(app: &AppHandle) -> tauri::Result<()> {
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

/// Shows the window, and leaves the hidden pages hidden. `Window::show` shows
/// them too, and one can cover the page of the active organization.
pub(super) fn show(window: &Window) -> tauri::Result<()> {
    let window_to_show = window.clone();
    window.run_on_main_thread(move || match window_to_show.gtk_window() {
        Ok(window) => window.show(),
        Err(error) => log::error!("Could not show the window: {error}"),
    })
}

pub(super) fn activate(app: &AppHandle, token: &str) -> tauri::Result<()> {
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

/// `WebKitGTK` tells a screen reader nothing about the live regions of a page.
pub(super) fn announce(window: &Window, text: &str) -> tauri::Result<()> {
    if let Some(accessible) = window.gtk_window()?.accessible() {
        emit_announcement(&accessible, text);
    }
    Ok(())
}

/// ATK has this signal since version 2.46.
fn emit_announcement(accessible: &atk::Object, text: &str) {
    if let Some(signal) = SignalId::lookup("announcement", atk::Object::static_type()) {
        accessible.emit::<()>(signal, &[&text]);
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use super::*;

    #[test]
    fn a_screen_reader_hears_an_announcement() {
        let accessible = glib::Object::new::<atk::Object>();
        let texts = Rc::new(RefCell::new(Vec::<String>::new()));
        let heard_texts = Rc::clone(&texts);
        accessible.connect_local("announcement", false, move |values| {
            heard_texts.borrow_mut().push(values[1].get().unwrap());
            None
        });

        emit_announcement(&accessible, "position 2 of 3");

        assert_eq!(*texts.borrow(), ["position 2 of 3"]);
    }
}
