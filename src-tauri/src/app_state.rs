//! Shares the app's state, and tells the shell when it changes.

use std::sync::{Mutex, MutexGuard, PoisonError};

use tauri::{AppHandle, Manager, Wry, ipc::Channel};
use zulip_desktop_core::{Folders, Snapshot, State};

use crate::{i18n, pages, platform, shell, sounds};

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
    let result = change(&mut lock(&app_state.state));
    app_state.update_shell();
    i18n::update(app);
    pages::lay_out(app);
    shell::update_title(app);
    shell::show_colors(app);
    sounds::update(app);
    result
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
}

/// A panic elsewhere doesn't make the state invalid, because each change to it
/// is complete.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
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
        enterprise_config: platform::enterprise_config(),
    })
}
