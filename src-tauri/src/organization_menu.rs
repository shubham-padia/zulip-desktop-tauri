//! The menu that opens with a right-click on an organization in the list.

use arboard::Clipboard;
use tauri::{
    AppHandle, LogicalPosition, Manager,
    menu::{ContextMenu, Menu, MenuBuilder, MenuId, MenuItemBuilder},
};
use zulip_desktop_core::{Connection, OrganizationId, State};

use crate::{
    app_state::{self, AppState},
    bridge::{PageConnections, PageMessage, WebAppEvent},
    disconnect,
    i18n::tr,
    shell,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Command {
    Disconnect,
    ShowNotificationSettings,
    CopyUrl,
}

impl Command {
    const ALL: [Self; 3] = [
        Self::Disconnect,
        Self::ShowNotificationSettings,
        Self::CopyUrl,
    ];

    const fn prefix(self) -> &'static str {
        match self {
            Self::Disconnect => "disconnect-",
            Self::ShowNotificationSettings => "show-notification-settings-",
            Self::CopyUrl => "copy-url-",
        }
    }

    fn label(self) -> String {
        match self {
            Self::Disconnect => tr("Disconnect organization"),
            Self::ShowNotificationSettings => tr("Notification settings"),
            Self::CopyUrl => tr("Copy Zulip URL"),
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

/// Opens the menu at a place in the window, or else at the mouse pointer.
pub(crate) fn open(
    app: &AppHandle,
    organization_id: OrganizationId,
    position: Option<LogicalPosition<f64>>,
) -> tauri::Result<()> {
    let Some(window) = shell::window(app) else {
        return Ok(());
    };
    let menu = build(app, organization_id)?;
    match position {
        Some(position) => menu.popup_at(window, position),
        None => menu.popup(window),
    }
}

fn build(app: &AppHandle, organization_id: OrganizationId) -> tauri::Result<Menu<tauri::Wry>> {
    let connection = app
        .state::<AppState>()
        .read(|state| state.page(organization_id).connection());
    let mut menu = MenuBuilder::new(app);
    for command in Command::ALL {
        let is_enabled =
            command != Command::ShowNotificationSettings || connection == Connection::Connected;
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
    }
}

fn show_notification_settings(app: &AppHandle, organization_id: OrganizationId) {
    let result = app_state::change(app, |state| state.activate_organization(organization_id));
    match result {
        Ok(()) => app.state::<PageConnections>().send(
            app,
            organization_id,
            PageMessage::Event {
                name: WebAppEvent::ShowNotificationSettings,
            },
        ),
        Err(error) => log::error!("Could not show an organization: {error}"),
    }
}

fn copy_url(app: &AppHandle, organization_id: OrganizationId) {
    let url = app
        .state::<AppState>()
        .read(|state| url(state, organization_id));
    if let Some(url) = url
        && let Err(error) = Clipboard::new().and_then(|mut clipboard| clipboard.set_text(url))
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
    use zulip_desktop_core::{Folders, ServerInfo, ServerUrl};

    use super::*;

    #[test]
    fn an_item_is_found_by_its_id() {
        let organization_id = OrganizationId::generate();
        for command in Command::ALL {
            let menu_id = command.id(organization_id);

            assert_eq!(Command::from_id(&menu_id), Some((command, organization_id)));
        }
    }

    #[test]
    fn the_url_is_that_of_the_organization_with_the_menu() {
        let folder = tempfile::tempdir().unwrap();
        let folders = Folders {
            config: folder.path().to_owned(),
            electron_data: None,
            enterprise_config: folder.path().join("enterprise.json"),
        };
        let mut state = State::load(&folders).unwrap();
        let [first, second] = ["https://a.test", "https://b.test"].map(|address| {
            let url = ServerUrl::from_user_input(address).unwrap();
            state
                .add_organization(ServerInfo::not_yet_known(url))
                .unwrap()
        });

        assert_eq!(url(&state, first).as_deref(), Some("https://a.test"));
        assert_eq!(url(&state, second).as_deref(), Some("https://b.test"));
    }

    #[test]
    fn the_items_of_other_menus_are_ignored() {
        for id in ["reload", "disconnect-", "copy-url-nothing"] {
            assert_eq!(Command::from_id(&MenuId::new(id)), None, "{id}");
        }
    }
}
