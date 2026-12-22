//! Shares the app's state, and tells the shell when it changes.

use std::{
    path::PathBuf,
    sync::{Mutex, MutexGuard, PoisonError},
};

use tauri::{Manager, Wry, ipc::Channel};
use zulip_desktop_core::{Folders, Snapshot, State};

/// The name of zulip-desktop's folder in the system's folder for settings.
const ELECTRON_FOLDER: &str = "Zulip";

pub(crate) struct AppState {
    state: Mutex<State>,
    shell: Mutex<Option<Subscriber>>,
}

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

    /// Changes the state, and then shows the change in the shell.
    pub(crate) fn change<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        let result = change(&mut lock(&self.state));
        self.update_shell();
        result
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

/// A panic elsewhere doesn't make the state invalid, because each change to it
/// is complete.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `has_own_profile` is for a copy of the app that is being tested, which must
/// not show the organizations that the developer uses.
pub(crate) fn folders(app: &impl Manager<Wry>, has_own_profile: bool) -> tauri::Result<Folders> {
    let electron_data = if has_own_profile {
        None
    } else {
        Some(app.path().config_dir()?.join(ELECTRON_FOLDER))
    };
    Ok(Folders {
        config: app.path().app_config_dir()?,
        electron_data,
        enterprise_config: PathBuf::from(if cfg!(windows) {
            r"C:\Program Files\Zulip-Desktop-Config\global_config.json"
        } else {
            "/etc/zulip-desktop-config/global_config.json"
        }),
    })
}
