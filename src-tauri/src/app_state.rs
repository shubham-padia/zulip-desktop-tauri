//! Shares the app's state, and tells the shell when it changes.

use std::{
    path::PathBuf,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Instant,
};

use tauri::{AppHandle, Manager, Wry, ipc::Channel};
use tokio::sync::Notify;
use zulip_desktop_core::{
    Folders, OrganizationId, PageState, Settings, Snapshot, State, last_used_folder,
    make_private_folder,
};

use crate::{
    badge, custom_css, i18n, menu, organization_icons, pages, platform, shell, sounds, spelling,
    start_at_login, tray,
};

/// The name of zulip-desktop's folder in the system's folder for settings.
const ELECTRON_FOLDER: &str = "Zulip";
/// The system's folder for settings, as the snap and the Flatpak of
/// zulip-desktop see it, in the home folder.
const SANDBOXED_CONFIG_FOLDERS: [&str; 2] = [
    "snap/zulip/current/.config",
    ".var/app/org.zulip.Zulip/config",
];

pub(crate) struct AppState {
    state: Mutex<State>,
    shell: Mutex<Option<Subscriber>>,
}

/// Wakes the task that waits for a change to the state. There is only one.
#[derive(Default)]
pub(crate) struct StateChanged(pub(crate) Notify);

struct Subscriber {
    channel: Channel<Snapshot>,
    last_snapshot: Option<Snapshot>,
}

impl AppState {
    pub(crate) fn new(state: State) -> Self {
        Self {
            state: Mutex::new(state),
            shell: Mutex::default(),
        }
    }

    pub(crate) fn read<T>(&self, read: impl FnOnce(&State) -> T) -> T {
        read(&lock(&self.state))
    }

    pub(crate) fn settings(&self) -> Settings {
        self.read(State::settings).settings
    }

    /// Saves what is only in the memory, before the app ends.
    pub(crate) fn save(&self) {
        self.read(State::save_page_reports);
    }

    /// Sends the state to the shell now, and whenever it changes.
    pub(crate) fn subscribe(&self, channel: Channel<Snapshot>) {
        *lock(&self.shell) = Some(Subscriber {
            channel,
            last_snapshot: None,
        });
        self.update_shell();
    }

    fn update_shell(&self) {
        // This stays locked until the end, so that snapshots are sent in order.
        let mut shell = lock(&self.shell);
        let Some(subscriber) = &mut *shell else {
            return;
        };
        let snapshot = Some(self.read(State::snapshot));
        if subscriber.last_snapshot == snapshot {
            return;
        }
        subscriber.last_snapshot.clone_from(&snapshot);
        if let Some(snapshot) = snapshot
            && let Err(error) = subscriber.channel.send(snapshot)
        {
            log::error!("Could not update the shell: {error}");
        }
    }
}

/// Changes the state, and then shows the change everywhere.
pub(crate) fn change<T>(app: &AppHandle, change: impl FnOnce(&mut State) -> T) -> T {
    let app_state = app.state::<AppState>();
    let (result, missing_icons) = {
        let mut state = lock(&app_state.state);
        (change(&mut state), state.take_missing_icons(Instant::now()))
    };
    app.state::<StateChanged>().0.notify_one();
    organization_icons::load(app, missing_icons);
    app_state.update_shell();
    pages::lay_out(app);
    shell::show_colors(app);
    sounds::update(app);
    show_outside_window(app);
    result
}

/// Changes what is known about the page of an organization. Returns `None` if
/// there is no such organization.
pub(crate) fn update_page<T>(
    app: &AppHandle,
    organization_id: OrganizationId,
    update: impl FnOnce(&mut PageState) -> T,
) -> Option<T> {
    change(app, |state| state.update_page(organization_id, update))
}

/// Shows the state in the parts of the system that the app has a place in.
pub(crate) fn show_outside_window(app: &AppHandle) {
    let update = {
        let app = app.clone();
        move || {
            i18n::update(&app);
            shell::update_title(&app);
            if let Err(error) = badge::update(&app) {
                log::error!("Could not update the badge: {error}");
            }
            if let Err(error) = tray::update(&app) {
                log::error!("Could not update the tray icon: {error}");
            }
            if let Err(error) = menu::update(&app) {
                log::error!("Could not update the menu: {error}");
            }
            if let Err(error) = spelling::update(&app) {
                log::error!("Could not turn spelling on or off: {error}");
            }
            if let Err(error) = custom_css::update(&app) {
                log::error!("Could not change the custom CSS: {error}");
            }
            if let Err(error) = start_at_login::update(&app) {
                log::error!("Could not change whether the app starts at login: {error}");
            }
        }
    };
    // Changes on several threads are shown in turn here, so that the last one
    // stays.
    if let Err(error) = app.run_on_main_thread(update) {
        log::error!("Could not show the state outside the window: {error}");
    }
}

/// What a part of the system shows now, to update it only when that changes.
#[derive(Default)]
pub(crate) struct Shown<T>(Mutex<Option<T>>);

impl<T: PartialEq> Shown<T> {
    /// Calls `show` if `new` is different. If that fails, the next change to
    /// the state tries again.
    pub(crate) fn update<E>(
        &self,
        new: T,
        show: impl FnOnce(&T) -> Result<(), E>,
    ) -> Result<(), E> {
        if lock(&self.0).as_ref() != Some(&new) {
            show(&new)?;
            *lock(&self.0) = Some(new);
        }
        Ok(())
    }

    /// Makes the next update happen even without a change.
    pub(crate) fn forget(&self) {
        *lock(&self.0) = None;
    }
}

/// A panic elsewhere doesn't make the state invalid, because each change to it
/// is complete.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where the app and its web views save files. Two of these can be the same.
pub(crate) fn own_folders(app: &AppHandle) -> tauri::Result<[PathBuf; 4]> {
    let path = app.path();
    Ok([
        path.app_config_dir()?,
        path.app_data_dir()?,
        path.app_local_data_dir()?,
        path.app_cache_dir()?,
    ])
}

/// Keeps other users of the computer from the logins and the messages in the
/// app's folders. Some systems let them open the home folder, and WebKitGTK
/// lets everyone read its files.
pub(crate) fn protect_folders(app: &AppHandle) -> tauri::Result<()> {
    // On macOS, the logs are somewhere else.
    let logs = app.path().app_log_dir()?;
    for folder in own_folders(app)?.iter().chain([&logs]) {
        if let Err(error) = make_private_folder(folder) {
            log::error!("Could not protect {}: {error}", folder.display());
        }
    }
    Ok(())
}

/// `has_own_profile` is for a copy of the app that is being tested, which must
/// not show the organizations that the developer uses.
pub(crate) fn folders(app: &impl Manager<Wry>, has_own_profile: bool) -> tauri::Result<Folders> {
    let electron_data = if has_own_profile {
        None
    } else {
        let mut config_folders = vec![app.path().config_dir()?];
        if cfg!(target_os = "linux") {
            let home = app.path().home_dir()?;
            config_folders.extend(SANDBOXED_CONFIG_FOLDERS.map(|folder| home.join(folder)));
        }
        last_used_folder(
            config_folders
                .iter()
                .map(|folder| folder.join(ELECTRON_FOLDER))
                .collect(),
        )
    };
    Ok(Folders {
        config: app.path().app_config_dir()?,
        electron_data,
        enterprise_config: platform::enterprise_config(),
    })
}
