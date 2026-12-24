//! The menu that opens with a right-click on an organization in the list.

#[cfg(target_os = "linux")]
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(target_os = "linux")]
use tauri::Window;
use tauri::{
    AppHandle, LogicalPosition, Manager,
    menu::{ContextMenu, Menu, MenuBuilder, MenuId, MenuItemBuilder},
};
use zulip_desktop_core::{Connection, OrganizationId, State, StateError};

use crate::{
    app_state::{self, AppState},
    bridge::{PageConnections, PageMessage, WebAppEvent},
    clipboard, disconnect,
    i18n::tr,
    pages, shell, unsaved,
};

/// Whether a menu that a key opened has the focus of the window. On Linux, a menu
/// is a window of its own.
#[cfg(target_os = "linux")]
#[derive(Default)]
pub(crate) struct KeyMenu {
    is_open: AtomicBool,
    took_focus: AtomicBool,
}

#[cfg(target_os = "linux")]
impl KeyMenu {
    pub(crate) fn window_lost_focus(&self) {
        let is_open = self.is_open.load(Ordering::Relaxed);
        self.took_focus.store(is_open, Ordering::Relaxed);
    }

    /// The page gets the keyboard together with the window, and not the list.
    pub(crate) fn forget_list(&self) {
        self.took_focus.store(false, Ordering::Relaxed);
    }

    /// Whether the window only lost the focus to the menu the last time.
    pub(crate) fn took_focus(&self) -> bool {
        self.took_focus.load(Ordering::Relaxed)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Command {
    Disconnect,
    ShowNotificationSettings,
    CopyUrl,
    MoveUp,
    MoveDown,
}

impl Command {
    const ALL: [Self; 5] = [
        Self::Disconnect,
        Self::ShowNotificationSettings,
        Self::CopyUrl,
        Self::MoveUp,
        Self::MoveDown,
    ];

    const fn prefix(self) -> &'static str {
        match self {
            Self::Disconnect => "disconnect-",
            Self::ShowNotificationSettings => "show-notification-settings-",
            Self::CopyUrl => "copy-url-",
            Self::MoveUp => "move-up-",
            Self::MoveDown => "move-down-",
        }
    }

    fn label(self) -> String {
        match self {
            Self::Disconnect => tr("Disconnect organization"),
            Self::ShowNotificationSettings => tr("Notification settings"),
            Self::CopyUrl => tr("Copy Zulip URL"),
            Self::MoveUp => tr("Move up"),
            Self::MoveDown => tr("Move down"),
        }
    }

    fn is_enabled(self, state: &State, organization_id: OrganizationId) -> bool {
        match self {
            Self::Disconnect | Self::CopyUrl => true,
            Self::ShowNotificationSettings => {
                state.page(organization_id).connection() == Connection::Connected
            }
            Self::MoveUp => state.organizations().id_at(0) != Some(organization_id),
            Self::MoveDown => {
                let last = state.organizations().len().saturating_sub(1);
                state.organizations().id_at(last) != Some(organization_id)
            }
        }
    }

    fn id(self, organization_id: OrganizationId) -> MenuId {
        MenuId::new(format!("{}{organization_id}", self.prefix()))
    }

    /// Returns `None` for an item of another menu.
    fn from_id(menu_id: &MenuId) -> Option<(Self, OrganizationId)> {
        Self::ALL.into_iter().find_map(|command| {
            let organization_id = menu_id.as_ref().strip_prefix(command.prefix())?;
            Some((command, organization_id.parse().ok()?))
        })
    }
}

/// Opens the menu at a place in the shell, or else at the mouse pointer. This
/// returns when the menu has closed.
pub(crate) fn open(
    app: &AppHandle,
    organization_id: OrganizationId,
    is_from_mouse: bool,
    position: Option<LogicalPosition<f64>>,
) -> tauri::Result<()> {
    let Some(window) = shell::window(app) else {
        return Ok(());
    };
    let menu = build(app, organization_id)?;
    #[cfg(target_os = "linux")]
    let position = position
        .map(|position| place_in_window(&window, position))
        .transpose()?;
    #[cfg(target_os = "linux")]
    let key_menu = app.state::<KeyMenu>();
    #[cfg(target_os = "linux")]
    key_menu.is_open.store(!is_from_mouse, Ordering::Relaxed);
    let result = match position {
        Some(position) => menu.popup_at(window, position),
        None => menu.popup(window),
    };
    #[cfg(target_os = "linux")]
    key_menu.is_open.store(false, Ordering::Relaxed);
    result?;
    // The click took the keyboard from the page. After a key, it stays in the
    // list. The item that the user chose runs after this.
    if is_from_mouse {
        pages::focus(app);
    }
    Ok(())
}

/// Adds what is above and beside the shell: the menu bar, and under Wayland also
/// the title bar and the shadow that GTK draws.
#[cfg(target_os = "linux")]
fn place_in_window(
    window: &Window,
    position: LogicalPosition<f64>,
) -> tauri::Result<LogicalPosition<f64>> {
    use gtk::{
        glib::object::ObjectExt,
        prelude::{ContainerExt, WidgetExt},
    };

    let shell = window
        .default_vbox()?
        .children()
        .into_iter()
        .find(ObjectExt::is::<gtk::Fixed>);
    let (left, top) = shell
        .and_then(|shell| shell.translate_coordinates(&window.gtk_window().ok()?, 0, 0))
        .unwrap_or_default();
    Ok(LogicalPosition::new(
        position.x + f64::from(left),
        position.y + f64::from(top),
    ))
}

fn build(app: &AppHandle, organization_id: OrganizationId) -> tauri::Result<Menu<tauri::Wry>> {
    let commands = app.state::<AppState>().read(|state| {
        Command::ALL.map(|command| (command, command.is_enabled(state, organization_id)))
    });
    let mut menu = MenuBuilder::new(app);
    for (command, is_enabled) in commands {
        if command == Command::MoveUp {
            menu = menu.separator();
        }
        let item = MenuItemBuilder::with_id(command.id(organization_id), command.label())
            .enabled(is_enabled)
            .build(app)?;
        menu = menu.item(&item);
    }
    menu.build()
}

/// Does what an item of the menu says.
pub(crate) fn handle(app: &AppHandle, menu_id: &MenuId) {
    let Some((command, organization_id)) = Command::from_id(menu_id) else {
        return;
    };
    match command {
        Command::Disconnect => disconnect::ask(app, organization_id),
        Command::ShowNotificationSettings => show_notification_settings(app, organization_id),
        Command::CopyUrl => copy_url(app, organization_id),
        Command::MoveUp => move_from_menu(app, organization_id, -1),
        Command::MoveDown => move_from_menu(app, organization_id, 1),
    }
}

fn move_from_menu(app: &AppHandle, organization_id: OrganizationId, step_count: isize) {
    if let Err(error) = move_by(app, organization_id, step_count) {
        log::error!("Could not move an organization: {error}");
    }
}

/// Moves an organization down the list, or up if the number is negative.
pub(crate) fn move_by(
    app: &AppHandle,
    organization_id: OrganizationId,
    step_count: isize,
) -> Result<(), StateError> {
    unsaved::attempt(app, move |app| {
        app_state::change(app, |state| {
            state.move_organization(organization_id, step_count)
        })
    })
}

fn show_notification_settings(app: &AppHandle, organization_id: OrganizationId) {
    let result = app_state::change(app, |state| state.activate_organization(organization_id));
    match result {
        Ok(()) => {
            app.state::<PageConnections>().send(
                app,
                organization_id,
                PageMessage::Event {
                    name: WebAppEvent::ShowNotificationSettings,
                },
            );
            // After a key, the list still has the keyboard.
            pages::focus(app);
        }
        Err(error) => log::error!("Could not show an organization: {error}"),
    }
}

fn copy_url(app: &AppHandle, organization_id: OrganizationId) {
    let url = app
        .state::<AppState>()
        .read(|state| url(state, organization_id));
    if let Some(url) = url
        && let Err(error) = clipboard::copy(app, url)
    {
        log::error!("Could not copy the address of an organization: {error}");
    }
}

fn url(state: &State, organization_id: OrganizationId) -> Option<String> {
    let organization = state.organizations().get(organization_id)?;
    Some(organization.url.to_string())
}

#[cfg(test)]
mod tests {
    use zulip_desktop_core::{AppInfo, Folders, ServerInfo, ServerUrl};

    use super::*;

    #[test]
    fn an_item_is_found_by_its_id() {
        let organization_id = OrganizationId::generate();
        for command in Command::ALL {
            let menu_id = command.id(organization_id);

            assert_eq!(Command::from_id(&menu_id), Some((command, organization_id)));
        }
    }

    /// Returns a state with an organization at each address.
    fn state_with<const COUNT: usize>(
        addresses: [&str; COUNT],
    ) -> (State, [OrganizationId; COUNT]) {
        let folder = tempfile::tempdir().unwrap();
        let folders = Folders {
            config: folder.path().to_owned(),
            electron_data: None,
            enterprise_config: folder.path().join("enterprise.json"),
        };
        let mut state = State::load(&folders, AppInfo::default()).unwrap();
        let organization_ids = addresses.map(|address| {
            let url = ServerUrl::from_user_input(address).unwrap();
            state
                .add_organization(ServerInfo::not_yet_known(url))
                .unwrap()
        });
        (state, organization_ids)
    }

    #[test]
    fn the_url_is_that_of_the_organization_with_the_menu() {
        let (state, [first, second]) = state_with(["https://a.test", "https://b.test"]);

        assert_eq!(url(&state, first).as_deref(), Some("https://a.test"));
        assert_eq!(url(&state, second).as_deref(), Some("https://b.test"));
    }

    #[test]
    fn an_organization_moves_only_inside_the_list() {
        let (state, [first, second, last]) = state_with(["a.test", "b.test", "c.test"]);
        for (organization_id, can_move_up, can_move_down) in [
            (first, false, true),
            (second, true, true),
            (last, true, false),
        ] {
            assert_eq!(
                Command::MoveUp.is_enabled(&state, organization_id),
                can_move_up
            );
            assert_eq!(
                Command::MoveDown.is_enabled(&state, organization_id),
                can_move_down
            );
        }

        let (state, [only]) = state_with(["a.test"]);
        assert!(!Command::MoveUp.is_enabled(&state, only));
        assert!(!Command::MoveDown.is_enabled(&state, only));
    }

    #[test]
    fn the_items_of_other_menus_are_ignored() {
        for id in ["reload", "disconnect-", "copy-url-nothing"] {
            assert_eq!(Command::from_id(&MenuId::new(id)), None, "{id}");
        }
    }
}
