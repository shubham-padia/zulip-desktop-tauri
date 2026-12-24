//! Opens the window where it was the last time.
//!
//! The plugin of Tauri for this doesn't save whether a window with several web
//! views is maximized or in full screen.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

#[cfg(target_os = "linux")]
use gtk::prelude::{GtkWindowExt, WidgetExt};
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, Monitor, PhysicalPosition, PhysicalSize,
    Window, Wry, async_runtime, window::WindowBuilder,
};
use tokio::time::sleep;
use zulip_desktop_core::{Folders, JsonFile, JsonFileError, Position, ScreenArea, WindowPlace};

use crate::{app_state::lock, pages, shell};

const DEFAULT_SIZE: (u32, u32) = (1100, 720);

/// How long the window has to stay in one place before it is saved. The system
/// can move it in many steps, also when the user maximizes it.
const SETTLE_TIME: Duration = Duration::from_millis(300);

pub(crate) struct SavedPlace {
    file: JsonFile,
    place: Mutex<Option<WindowPlace>>,
    /// Counts the changes, to know which is the last.
    changes: AtomicU32,
    /// The size to open the window with, which only GTK knows.
    #[cfg(target_os = "linux")]
    gtk_size: Mutex<Option<LogicalSize<u32>>>,
}

impl SavedPlace {
    pub(crate) fn load(app: &AppHandle, folders: &Folders) -> tauri::Result<Self> {
        let read = |place: Result<_, JsonFileError>| {
            place.unwrap_or_else(|error| {
                log::warn!("Could not read where the window was: {error}");
                None
            })
        };
        let place = match read(WindowPlace::load(folders)) {
            Some(place) => Some(place),
            None => match read(WindowPlace::load_from_electron(folders)) {
                Some(place) => Some(in_our_pixels(app, place)?),
                None => None,
            },
        };
        Ok(Self {
            file: WindowPlace::file(folders),
            place: Mutex::new(place),
            changes: AtomicU32::default(),
            #[cfg(target_os = "linux")]
            gtk_size: Mutex::default(),
        })
    }
}

/// How many physical pixels are in one of `WindowPlace`.
fn scale(scale_factor: f64) -> f64 {
    if cfg!(windows) { 1.0 } else { scale_factor }
}

/// Converts a place that is in logical pixels.
fn in_our_pixels(app: &AppHandle, place: WindowPlace) -> tauri::Result<WindowPlace> {
    if !cfg!(windows) {
        return Ok(place);
    }
    let main = app.primary_monitor()?;
    let scale_factor = main.map_or(1.0, |monitor| monitor.scale_factor());
    let position = place.position.map(|position| {
        let position: PhysicalPosition<i32> =
            LogicalPosition::new(position.x, position.y).to_physical(scale_factor);
        Position {
            x: position.x,
            y: position.y,
        }
    });
    let size: PhysicalSize<u32> =
        LogicalSize::new(place.width, place.height).to_physical(scale_factor);
    Ok(WindowPlace {
        position,
        width: size.width,
        height: size.height,
        ..place
    })
}

/// The screens of now, with the main one first.
fn screens(app: &AppHandle) -> tauri::Result<Vec<ScreenArea>> {
    let main = app.primary_monitor()?;
    let all = app.available_monitors()?;
    Ok(main.iter().chain(&all).map(area).collect())
}

fn area(monitor: &Monitor) -> ScreenArea {
    let scale = scale(monitor.scale_factor());
    let position = monitor.position().to_logical(scale);
    let size = monitor.size().to_logical(scale);
    ScreenArea {
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
    }
}

/// Opens the window where it was the last time.
///
/// It must not go to full screen if it `starts_hidden`, because macOS would show
/// it.
pub(crate) fn build(
    app: &AppHandle,
    builder: WindowBuilder<'_, Wry, AppHandle>,
    starts_hidden: bool,
) -> tauri::Result<Window> {
    let Some(place) = *lock(&app.state::<SavedPlace>().place) else {
        return builder
            .inner_size(DEFAULT_SIZE.0.into(), DEFAULT_SIZE.1.into())
            .prevent_overflow()
            .center()
            .build();
    };
    let (position, (width, height)) = place.on_screens(&screens(app)?);
    let mut builder = builder.inner_size(width.into(), height.into());
    if let Some(Position { x, y }) = position {
        builder = builder.position(x.into(), y.into());
    }
    // The builder only takes logical pixels, so on Windows the window first has
    // another size.
    #[cfg(windows)]
    let builder = builder.visible(false);
    let window = builder.build()?;
    #[cfg(windows)]
    {
        if let Some(Position { x, y }) = position {
            window.set_position(PhysicalPosition::new(x, y))?;
        }
        window.set_size(PhysicalSize::new(width, height))?;
    }
    // The builder would forget the normal size of a window in full screen on
    // macOS, and Windows that of one that is moved while it is maximized.
    if place.is_maximized {
        window.maximize()?;
    }
    #[cfg(windows)]
    if !starts_hidden {
        window.show()?;
    }
    if place.is_full_screen && !starts_hidden {
        window.set_fullscreen(true)?;
    }
    Ok(window)
}

/// Notes each new size of the window, because only the main thread can ask GTK.
///
/// Under Wayland, GTK draws the title bar and the shadow of the window. The size
/// that Tauri knows includes them, so a window that opens with it is larger than
/// before.
#[cfg(target_os = "linux")]
pub(crate) fn follow_size(app: &AppHandle, window: &Window) -> tauri::Result<()> {
    let app = app.clone();
    window
        .gtk_window()?
        .connect_size_allocate(move |window, _| {
            let (width, height) = window.size();
            let size = LogicalSize::new(width.unsigned_abs(), height.unsigned_abs());
            *lock(&app.state::<SavedPlace>().gtk_size) = Some(size);
        });
    Ok(())
}

/// Saves the place of the window once it stays there.
pub(crate) fn changed(app: &AppHandle) {
    let changes = &app.state::<SavedPlace>().changes;
    let change = changes.fetch_add(1, Ordering::Relaxed) + 1;
    let app = app.clone();
    async_runtime::spawn(async move {
        sleep(SETTLE_TIME).await;
        if app.state::<SavedPlace>().changes.load(Ordering::Relaxed) == change {
            save(&app);
        }
    });
}

/// Saves the place of the window now.
pub(crate) fn save(app: &AppHandle) {
    let Some(window) = shell::window(app) else {
        return;
    };
    let now = match current(app, &window) {
        Ok(Some(now)) => now,
        Ok(None) => return,
        Err(error) => {
            log::error!("Could not find out where the window is: {error}");
            return;
        }
    };
    let saved = app.state::<SavedPlace>();
    let mut last = lock(&saved.place);
    let place = WindowPlace::after(*last, now, DEFAULT_SIZE);
    if last.replace(place) != Some(place)
        && let Err(error) = saved.file.write(&place)
    {
        log::error!("Could not save where the window is: {error}");
    }
}

/// Returns `None` if the window is nowhere, because it is minimized or hidden, or
/// if it covers the screen only for a video. A hidden window also isn't maximized
/// on Linux.
fn current(app: &AppHandle, window: &Window) -> tauri::Result<Option<WindowPlace>> {
    if window.is_minimized()? || !window.is_visible()? {
        return Ok(None);
    }
    // On Linux, the window only knows what the app itself did, and only the main
    // thread can find out more.
    let is_full_screen = if cfg!(target_os = "linux") {
        pages::was_window_full_screen(app)
    } else {
        window.is_fullscreen()?
    };
    if pages::has_video(app, is_full_screen) {
        return Ok(None);
    }
    let scale = scale(window.scale_factor()?);
    let position = window.outer_position()?.to_logical(scale);
    #[cfg(target_os = "linux")]
    let Some(size) = *lock(&app.state::<SavedPlace>().gtk_size) else {
        return Ok(None);
    };
    #[cfg(not(target_os = "linux"))]
    let size = window.inner_size()?.to_logical(scale);
    Ok(Some(WindowPlace {
        position: Some(Position {
            x: position.x,
            y: position.y,
        }),
        width: size.width,
        height: size.height,
        is_maximized: window.is_maximized()?,
        is_full_screen,
    }))
}
