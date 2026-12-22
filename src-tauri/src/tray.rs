//! The icon in the system tray, or in the menu bar on macOS.

use tauri::{
    AppHandle, Manager, include_image,
    menu::{MenuBuilder, MenuId},
    tray::{TrayIcon, TrayIconBuilder},
};
#[cfg(not(target_os = "macos"))]
use tauri::{
    image::Image,
    tray::{MouseButton, MouseButtonState, TrayIconEvent},
};
use zulip_desktop_core::View;

use crate::{
    app_state::{AppState, Shown},
    i18n::{tr, tr_with},
    menu, restart, shell,
};

/// KDE shows this name in its settings, and remembers by it whether the user
/// hides the icon.
const TRAY_ID: &str = "zulip";
const SHOW: &str = "tray-show";
const SETTINGS: &str = "tray-settings";
const QUIT: &str = "tray-quit";

/// The number of unread messages that the icon shows, or `None` without an
/// icon.
#[derive(Default)]
pub(crate) struct Tray(Shown<Option<u32>>);

pub(crate) fn update(app: &AppHandle) -> tauri::Result<()> {
    let count = app.state::<AppState>().read(|state| {
        let is_visible = state.settings().settings.show_tray_icon;
        is_visible.then(|| state.unread_counts().total())
    });
    app.state::<Tray>()
        .0
        .update(count, |&count| show(app, count))
}

/// Makes the next update create the icon again, with a menu in another language.
pub(crate) fn forget(app: &AppHandle) {
    app.remove_tray_by_id(TRAY_ID);
    app.state::<Tray>().0.forget();
}

fn show(app: &AppHandle, count: Option<u32>) -> tauri::Result<()> {
    let Some(count) = count else {
        app.remove_tray_by_id(TRAY_ID);
        return Ok(());
    };
    let tray = match app.tray_by_id(TRAY_ID) {
        Some(tray) => tray,
        None => create(app)?,
    };
    tray.set_tooltip(Some(tooltip(count)))?;
    // The Dock shows the count on macOS.
    #[cfg(not(target_os = "macos"))]
    tray.set_icon(Some(icon(count)?))?;
    Ok(())
}

fn create(app: &AppHandle) -> tauri::Result<TrayIcon> {
    let menu = MenuBuilder::new(app)
        .text(SHOW, "Zulip")
        .text(SETTINGS, tr("Settings"))
        .separator()
        .text(QUIT, tr("Quit"))
        .build()?;
    let builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .on_menu_event(|app, event| run(app, event.id()));
    // macOS gives this icon the color of the menu bar.
    #[cfg(target_os = "macos")]
    let builder = builder.icon_templated(include_image!("icons/tray/macos.png"));
    #[cfg(not(target_os = "macos"))]
    let builder = builder
        .icon(icon(0)?)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| handle(tray.app_handle(), &event));
    builder.build(app)
}

fn run(app: &AppHandle, menu_id: &MenuId) {
    match menu_id.as_ref() {
        SHOW => shell::show(app),
        SETTINGS => menu::show_view(app, View::Settings),
        QUIT => restart::quit(app),
        _ => {}
    }
}

#[cfg(not(target_os = "macos"))]
fn handle(app: &AppHandle, event: &TrayIconEvent) {
    if let TrayIconEvent::Click {
        button: MouseButton::Left,
        button_state: MouseButtonState::Up,
        ..
    } = event
    {
        shell::toggle(app);
    }
}

fn tooltip(count: u32) -> String {
    if count == 0 {
        tr("No unread messages")
    } else {
        tr_with(
            "{count, plural, one {# unread message} other {# unread messages}}",
            &[("count", &count.to_string())],
        )
    }
}

#[cfg(windows)]
#[expect(
    clippy::unnecessary_wraps,
    reason = "drawing the icon can fail on Linux"
)]
fn icon(count: u32) -> tauri::Result<Image<'static>> {
    Ok(if count == 0 {
        include_image!("icons/tray/windows.png")
    } else {
        include_image!("icons/tray/windows-unread.png")
    })
}

#[cfg(target_os = "linux")]
fn icon(count: u32) -> tauri::Result<Image<'static>> {
    use zulip_desktop_core::CountColors;

    use crate::badge;

    const SIZE: u16 = 48;
    const COLORS: CountColors = CountColors {
        background: [0xb9, 0xfe, 0xea],
        text: [0x00, 0x00, 0x00],
    };

    if count == 0 {
        Ok(include_image!("icons/tray/linux.png"))
    } else {
        badge::draw(count, SIZE, COLORS)
    }
}
