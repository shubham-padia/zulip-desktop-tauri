//! The menu, and the keyboard shortcuts in it.

#[cfg(windows)]
use std::time::Duration;
use std::{
    error::Error,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

#[cfg(windows)]
use enigo::{Direction, Enigo, Key, Keyboard};
use serde_json::Value;
#[cfg(target_os = "linux")]
use tauri::Window;
#[cfg(target_os = "macos")]
use tauri::menu::PredefinedMenuItem;
use tauri::{
    AppHandle, Manager, Webview, Wry,
    menu::{
        AboutMetadataBuilder, CheckMenuItemBuilder, Menu, MenuBuilder, MenuId, MenuItem,
        MenuItemBuilder, Submenu, SubmenuBuilder,
    },
};
#[cfg(windows)]
use tokio::{sync::oneshot, time};
#[cfg(windows)]
use winsafe::co::VK;
use zulip_desktop_core::{EffectiveSettings, Organization, OrganizationId, Settings, State, View};
#[cfg(windows)]
use zulip_desktop_webview_keys::PressedKey;

#[cfg(target_os = "linux")]
use crate::pasted_picture;
use crate::{
    app_state::{self, AppState, Shown, lock},
    bridge::{LastShortcut, PageConnections, PageMessage, PageShortcut, WebAppEvent},
    clipboard,
    i18n::{display_name, tr, tr_with},
    opener, pages, print, restart, save_logs, shell, unsaved, update_messages, updates,
    zoom::{self, Zoom},
};

const WEBSITE_URL: &str = "https://zulip.com";
const HELP_URL: &str = "https://zulip.com/help/";
const SUPPORT_URL: &str = "https://zulip.com/help/contact-support";
/// The organizations after these have no shortcut.
const LAST_DIGIT: usize = 9;
const SWITCH_PREFIX: &str = "switch-to-";
#[cfg(windows)]
const KEY_CHECK_INTERVAL: Duration = Duration::from_millis(10);

#[derive(Default)]
pub(crate) struct AppMenu {
    content: Shown<MenuContent>,
    /// Whether the window covers the screen, for example for a video.
    is_full_screen: AtomicBool,
}

/// What can change in the menu.
#[derive(Clone, Debug, Default, PartialEq)]
#[expect(clippy::struct_excessive_bools, reason = "each is a check mark")]
struct MenuContent {
    organizations: Vec<(OrganizationId, String)>,
    active_organization_id: Option<OrganizationId>,
    /// Whether the page of an organization is on the screen, and not the app's
    /// own.
    has_page: bool,
    /// Whether the user can see that page, and not what is wrong with it.
    has_usable_page: bool,
    is_do_not_disturb: bool,
    has_tray_icon: bool,
    has_sidebar: bool,
    is_bar_hidden: bool,
    /// The settings that an administrator chose.
    locked: Vec<&'static str>,
}

impl MenuContent {
    fn new(state: &State) -> Self {
        let EffectiveSettings {
            settings, locked, ..
        } = state.settings();
        let Settings {
            do_not_disturb,
            show_tray_icon,
            show_sidebar,
            hide_menu_bar,
            ..
        } = settings;
        let active_organization_id = state.active_organization_id();
        let has_page = active_organization_id.is_some() && state.view() == View::Organization;
        Self {
            organizations: state
                .organizations()
                .iter()
                .map(|organization| {
                    (
                        organization.organization_id,
                        display_name(state, organization),
                    )
                })
                .collect(),
            active_organization_id,
            has_page,
            has_usable_page: has_page
                && active_organization_id
                    .is_some_and(|organization_id| state.page(organization_id).is_usable()),
            is_do_not_disturb: do_not_disturb,
            has_tray_icon: show_tray_icon,
            has_sidebar: show_sidebar,
            is_bar_hidden: hide_menu_bar,
            locked,
        }
    }

    /// Whether the user can choose the item of this command.
    fn allows(&self, command: Command) -> bool {
        match command {
            Command::CopyAddress | Command::Reload | Command::TogglePageDeveloperTools => {
                self.has_page
            }
            Command::ShowKeyboardShortcuts
            | Command::LogOut
            | Command::ZoomIn
            | Command::ZoomOut
            | Command::ResetZoom
            | Command::Back
            | Command::Forward => self.has_usable_page,
            Command::SwitchToNext | Command::SwitchToPrevious => self.organizations.len() > 1,
            Command::ToggleDoNotDisturb => self.may_change("do_not_disturb"),
            Command::ToggleTrayIcon => self.may_change("show_tray_icon"),
            Command::ToggleSidebar => self.may_change("show_sidebar"),
            Command::ToggleMenuBar => self.may_change("hide_menu_bar"),
            _ => true,
        }
    }

    /// Whether the user can change a setting. The settings page says why not.
    fn may_change(&self, name: &str) -> bool {
        !self.locked.contains(&name)
    }
}

/// Defines the items that are always there: the name of each, and its ID.
macro_rules! commands {
    ($($(#[$attribute:meta])* $name:ident = $id:literal,)*) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        enum Command {
            $($(#[$attribute])* $name,)*
            SwitchTo(OrganizationId),
        }

        impl Command {
            fn id(self) -> MenuId {
                match self {
                    $($(#[$attribute])* Self::$name => MenuId::new($id),)*
                    Self::SwitchTo(organization_id) => {
                        MenuId::new(format!("{SWITCH_PREFIX}{organization_id}"))
                    }
                }
            }

            /// Returns `None` for an item of another menu.
            fn from_id(menu_id: &MenuId) -> Option<Self> {
                match menu_id.as_ref() {
                    $($(#[$attribute])* $id => Some(Self::$name),)*
                    id => {
                        let organization_id = id.strip_prefix(SWITCH_PREFIX)?;
                        organization_id.parse().ok().map(Self::SwitchTo)
                    }
                }
            }
        }
    };
}

commands! {
    AddOrganization = "add-organization",
    ShowSettings = "show-settings",
    ToggleDoNotDisturb = "toggle-do-not-disturb",
    ToggleTrayIcon = "toggle-tray-icon",
    ToggleSidebar = "toggle-sidebar",
    ToggleMenuBar = "toggle-menu-bar",
    ShowKeyboardShortcuts = "show-keyboard-shortcuts",
    LogOut = "log-out",
    CopyAddress = "copy-address",
    Reload = "reload",
    ReloadAll = "reload-all",
    ZoomIn = "zoom-in",
    ZoomOut = "zoom-out",
    ResetZoom = "reset-zoom",
    Back = "back",
    Forward = "forward",
    SwitchToNext = "switch-to-next",
    SwitchToPrevious = "switch-to-previous",
    OpenHelpCenter = "open-help-center",
    ContactSupport = "contact-support",
    CheckForUpdates = "check-for-updates",
    ShowReleaseNotes = "show-release-notes",
    SaveLogs = "save-logs",
    ToggleFullScreen = "toggle-full-screen",
    ToggleAppDeveloperTools = "toggle-app-developer-tools",
    TogglePageDeveloperTools = "toggle-page-developer-tools",
    #[cfg(windows)]
    Undo = "undo",
    #[cfg(not(target_os = "macos"))]
    Redo = "redo",
    #[cfg(windows)]
    Cut = "cut",
    #[cfg(windows)]
    Copy = "copy",
    #[cfg(not(target_os = "macos"))]
    Paste = "paste",
    #[cfg(not(target_os = "macos"))]
    PasteAndMatchStyle = "paste-and-match-style",
    #[cfg(windows)]
    SelectAll = "select-all",
    Minimize = "minimize",
    Close = "close",
    Quit = "quit",
}

impl Command {
    const fn has_check_mark(self) -> bool {
        matches!(
            self,
            Self::ToggleDoNotDisturb
                | Self::ToggleTrayIcon
                | Self::ToggleSidebar
                | Self::ToggleMenuBar
                | Self::SwitchTo(_)
        )
    }

    /// Whether this runs again and again while the user holds its keys down.
    #[cfg(windows)]
    const fn can_repeat(self) -> bool {
        matches!(self, Self::ZoomIn | Self::ZoomOut)
    }
}

pub(crate) fn update(app: &AppHandle) -> tauri::Result<()> {
    let content = app.state::<AppState>().read(MenuContent::new);
    app.state::<AppMenu>()
        .content
        .update(content, |content| show(app, content))
}

/// Makes the next update build the menu again, for example in another language.
pub(crate) fn forget(app: &AppHandle) {
    app.state::<AppMenu>().content.forget();
}

fn show(app: &AppHandle, content: &MenuContent) -> tauri::Result<()> {
    let submenus = submenus(app, content)?;
    match app.menu() {
        // Without a menu bar for a moment, the page would jump up and down. The
        // other systems only draw the window once the new one is there.
        Some(menu) if cfg!(windows) => replace(&menu, &submenus)?,
        _ => {
            app.set_menu(build(app, &submenus)?)?;
        }
    }
    #[cfg(target_os = "macos")]
    name_for_system(&submenus)?;
    #[cfg(target_os = "linux")]
    keep_shortcuts(app)?;
    show_bar(app, content.is_bar_hidden)
}

/// Hides the menu bar while the window is in full screen. Afterwards, it is as
/// the settings say.
pub(crate) fn follow_full_screen(app: &AppHandle, is_full_screen: bool) -> tauri::Result<()> {
    let menu = app.state::<AppMenu>();
    if menu.is_full_screen.swap(is_full_screen, Ordering::Relaxed) == is_full_screen {
        return Ok(());
    }
    let is_hidden = app
        .state::<AppState>()
        .read(|state| state.settings().settings.hide_menu_bar);
    show_bar(app, is_hidden)
}

/// On macOS, the menu bar belongs to the system, and this does nothing.
fn show_bar(app: &AppHandle, is_hidden: bool) -> tauri::Result<()> {
    if is_hidden
        || app
            .state::<AppMenu>()
            .is_full_screen
            .load(Ordering::Relaxed)
    {
        app.hide_menu()
    } else {
        app.show_menu()
    }
}

fn submenus(app: &AppHandle, content: &MenuContent) -> tauri::Result<[Submenu<Wry>; 7]> {
    Ok([
        app_menu(app, content)?,
        edit_menu(app)?,
        view_menu(app, content)?,
        history_menu(app, content)?,
        window_menu(app, content)?,
        tools_menu(app, content)?,
        help_menu(app)?,
    ])
}

/// Tells macOS which submenu is for windows, so that it adds its own items for
/// them, and which one is for help, so that it adds the search. This has no
/// effect on a submenu that isn't in the menu bar yet.
#[cfg(target_os = "macos")]
fn name_for_system([_, _, _, _, window, _, help]: &[Submenu<Wry>; 7]) -> tauri::Result<()> {
    window.set_as_windows_menu_for_nsapp()?;
    help.set_as_help_menu_for_nsapp()
}

fn build(app: &AppHandle, submenus: &[Submenu<Wry>]) -> tauri::Result<Menu<Wry>> {
    let mut menu = MenuBuilder::new(app);
    for submenu in submenus {
        menu = menu.item(submenu);
    }
    menu.build()
}

/// Changes one submenu after the other. With more of them at a time, the bar
/// could need a second line.
fn replace(menu: &Menu<Wry>, submenus: &[Submenu<Wry>]) -> tauri::Result<()> {
    for (index, submenu) in submenus.iter().enumerate() {
        menu.remove_at(index)?;
        menu.insert(submenu, index)?;
    }
    Ok(())
}

/// GTK turns off the shortcuts of a menu bar that is hidden. This keeps them.
#[cfg(target_os = "linux")]
fn keep_shortcuts(app: &AppHandle) -> tauri::Result<()> {
    use gtk::prelude::{Cast, ContainerExt, WidgetExt, WidgetExtManual};

    let Some(window) = shell::window(app) else {
        return Ok(());
    };
    app.run_on_main_thread(move || match window.default_vbox() {
        Ok(content) => {
            for child in content.children() {
                if let Ok(menu_bar) = child.downcast::<gtk::MenuBar>() {
                    menu_bar.connect_can_activate_accel(|menu_bar, _| menu_bar.is_sensitive());
                }
            }
        }
        Err(error) => log::error!("Could not find the menu bar: {error}"),
    })
}

/// The first menu. On macOS, the system shows the name of the app in its place.
fn app_menu(app: &AppHandle, content: &MenuContent) -> tauri::Result<Submenu<Wry>> {
    let title = if cfg!(target_os = "macos") {
        "Zulip".to_owned()
    } else {
        tr("File")
    };
    let menu = SubmenuBuilder::new(app, title)
        .item(&item(
            app,
            Command::AddOrganization,
            &tr("Add organization"),
            Some("CmdOrCtrl+Shift+N"),
            true,
        )?)
        .item(
            &CheckMenuItemBuilder::with_id(Command::ToggleDoNotDisturb.id(), tr("Do not disturb"))
                .checked(content.is_do_not_disturb)
                .enabled(content.allows(Command::ToggleDoNotDisturb))
                .accelerator("CmdOrCtrl+Shift+M")
                .build(app)?,
        )
        .item(&item(
            app,
            Command::ShowSettings,
            &tr("App settings"),
            Some("CmdOrCtrl+,"),
            true,
        )?)
        .item(&item(
            app,
            Command::ShowKeyboardShortcuts,
            &tr("Keyboard shortcuts"),
            Some("CmdOrCtrl+Shift+K"),
            content.allows(Command::ShowKeyboardShortcuts),
        )?)
        .separator()
        .item(&item(
            app,
            Command::CopyAddress,
            &tr("Copy Zulip URL"),
            Some("CmdOrCtrl+Shift+C"),
            content.allows(Command::CopyAddress),
        )?)
        .item(&item(
            app,
            Command::LogOut,
            &tr("Log out of organization"),
            None,
            content.allows(Command::LogOut),
        )?)
        .separator();
    #[cfg(target_os = "macos")]
    let menu = menu
        .services_with_text(tr("Services"))
        .separator()
        .hide_with_text(tr("Hide"))
        .hide_others_with_text(tr("Hide others"))
        .show_all_with_text(tr("Unhide"))
        .separator();
    let menu = add_window_items(app, menu)?;
    #[cfg(target_os = "macos")]
    let menu = menu.quit_with_text(tr("Quit"));
    #[cfg(not(target_os = "macos"))]
    let menu = menu.item(&item(
        app,
        Command::Quit,
        &tr("Quit"),
        Some("Ctrl+Q"),
        true,
    )?);
    menu.build()
}

/// Without this menu, the shortcuts in it don't work on macOS.
#[cfg(not(windows))]
fn edit_menu(app: &AppHandle) -> tauri::Result<Submenu<Wry>> {
    let menu = SubmenuBuilder::new(app, tr("Edit"))
        .undo_with_text(tr("Undo"))
        .redo_with_text(tr("Redo"))
        .separator()
        .cut_with_text(tr("Cut"))
        .copy_with_text(tr("Copy"));
    #[cfg(target_os = "linux")]
    let menu = menu
        .item(&item(
            app,
            Command::Paste,
            &tr("Paste"),
            Some("Ctrl+V"),
            true,
        )?)
        .item(&item(
            app,
            Command::PasteAndMatchStyle,
            &tr("Paste and match style"),
            Some("Ctrl+Shift+V"),
            true,
        )?);
    #[cfg(target_os = "macos")]
    let menu = menu
        .paste_with_text(tr("Paste"))
        .item(&PredefinedMenuItem::paste_and_match_style(
            app,
            Some(&tr("Paste and match style")),
        )?);
    menu.select_all_with_text(tr("Select all")).build()
}

/// Each item presses the keys of its command. The menu must not know them as its
/// own shortcuts, or it could take them again, without end. So they are only in
/// the text, where a tab moves them to the right. The web view has these
/// shortcuts anyway.
#[cfg(windows)]
fn edit_menu(app: &AppHandle) -> tauri::Result<Submenu<Wry>> {
    let edit_item =
        |command, text: String, keys| item(app, command, &format!("{text}\t{keys}"), None, true);
    SubmenuBuilder::new(app, tr("Edit"))
        .item(&edit_item(Command::Undo, tr("Undo"), "Ctrl+Z")?)
        .item(&edit_item(Command::Redo, tr("Redo"), "Ctrl+Y")?)
        .separator()
        .item(&edit_item(Command::Cut, tr("Cut"), "Ctrl+X")?)
        .item(&edit_item(Command::Copy, tr("Copy"), "Ctrl+C")?)
        .item(&edit_item(Command::Paste, tr("Paste"), "Ctrl+V")?)
        .item(&edit_item(
            Command::PasteAndMatchStyle,
            tr("Paste and match style"),
            "Ctrl+Shift+V",
        )?)
        .item(&edit_item(Command::SelectAll, tr("Select all"), "Ctrl+A")?)
        .build()
}

/// These are in two menus.
fn add_window_items<'a>(
    app: &'a AppHandle,
    menu: SubmenuBuilder<'a, Wry, AppHandle>,
) -> tauri::Result<SubmenuBuilder<'a, Wry, AppHandle>> {
    #[cfg(target_os = "macos")]
    let [minimize, close] = [
        PredefinedMenuItem::minimize(app, Some(&tr("Minimize")))?,
        PredefinedMenuItem::close_window(app, Some(&tr("Close")))?,
    ];
    #[cfg(not(target_os = "macos"))]
    let [minimize, close] = [
        item(
            app,
            Command::Minimize,
            &tr("Minimize"),
            Some("Ctrl+M"),
            true,
        )?,
        item(app, Command::Close, &tr("Close"), Some("Ctrl+W"), true)?,
    ];
    Ok(menu.item(&minimize).item(&close))
}

fn view_menu(app: &AppHandle, content: &MenuContent) -> tauri::Result<Submenu<Wry>> {
    let menu = SubmenuBuilder::new(app, tr("View"))
        .item(&item(
            app,
            Command::Reload,
            &tr("Reload"),
            Some("CmdOrCtrl+R"),
            content.allows(Command::Reload),
        )?)
        .item(&item(
            app,
            Command::ReloadAll,
            &tr("Hard reload"),
            Some("CmdOrCtrl+Shift+R"),
            true,
        )?)
        .separator();
    #[cfg(target_os = "macos")]
    let menu = menu.fullscreen_with_text(tr("Toggle full screen"));
    #[cfg(not(target_os = "macos"))]
    let menu = menu.item(&item(
        app,
        Command::ToggleFullScreen,
        &tr("Toggle full screen"),
        Some("F11"),
        true,
    )?);
    let menu = menu
        .item(&item(
            app,
            Command::ZoomIn,
            &tr("Zoom in"),
            Some("CmdOrCtrl+="),
            content.allows(Command::ZoomIn),
        )?)
        .item(&item(
            app,
            Command::ZoomOut,
            &tr("Zoom out"),
            Some("CmdOrCtrl+-"),
            content.allows(Command::ZoomOut),
        )?)
        .item(&item(
            app,
            Command::ResetZoom,
            &tr("Actual size"),
            Some("CmdOrCtrl+0"),
            content.allows(Command::ResetZoom),
        )?)
        .separator()
        .item(
            &CheckMenuItemBuilder::with_id(Command::ToggleTrayIcon.id(), tr("Show tray icon"))
                .checked(content.has_tray_icon)
                .enabled(content.allows(Command::ToggleTrayIcon))
                .build(app)?,
        )
        .item(
            &CheckMenuItemBuilder::with_id(
                Command::ToggleSidebar.id(),
                tr("Show organization list"),
            )
            .checked(content.has_sidebar)
            .enabled(content.allows(Command::ToggleSidebar))
            .accelerator("CmdOrCtrl+Shift+S")
            .build(app)?,
        );
    #[cfg(not(target_os = "macos"))]
    let menu = menu.item(
        &CheckMenuItemBuilder::with_id(Command::ToggleMenuBar.id(), tr("Auto hide menu bar"))
            .checked(content.is_bar_hidden)
            .enabled(content.allows(Command::ToggleMenuBar))
            .build(app)?,
    );
    menu.build()
}

fn history_menu(app: &AppHandle, content: &MenuContent) -> tauri::Result<Submenu<Wry>> {
    // On macOS, Command with an arrow key moves the cursor in a text. A menu
    // would take these keys before the page sees them.
    let [back, forward] = if cfg!(target_os = "macos") {
        [None, None]
    } else {
        [Some("Alt+Left"), Some("Alt+Right")]
    };
    SubmenuBuilder::new(app, tr("History"))
        .item(&item(
            app,
            Command::Back,
            &tr("Back"),
            back,
            content.allows(Command::Back),
        )?)
        .item(&item(
            app,
            Command::Forward,
            &tr("Forward"),
            forward,
            content.allows(Command::Forward),
        )?)
        .build()
}

fn window_menu(app: &AppHandle, content: &MenuContent) -> tauri::Result<Submenu<Wry>> {
    let menu = SubmenuBuilder::new(app, tr("Window"));
    let mut menu = add_window_items(app, menu)?.separator();
    for (index, (organization_id, name)) in content.organizations.iter().enumerate() {
        let mut item =
            CheckMenuItemBuilder::with_id(Command::SwitchTo(*organization_id).id(), literal(name))
                .checked(
                    content.has_page && content.active_organization_id == Some(*organization_id),
                );
        if index < LAST_DIGIT {
            item = item.accelerator(format!("CmdOrCtrl+{}", index + 1));
        }
        menu = menu.item(&item.build(app)?);
    }
    menu.separator()
        .item(&item(
            app,
            Command::SwitchToNext,
            &tr("Switch to next organization"),
            Some("Ctrl+Tab"),
            content.allows(Command::SwitchToNext),
        )?)
        .item(&item(
            app,
            Command::SwitchToPrevious,
            &tr("Switch to previous organization"),
            Some("Ctrl+Shift+Tab"),
            content.allows(Command::SwitchToPrevious),
        )?)
        .build()
}

fn tools_menu(app: &AppHandle, content: &MenuContent) -> tauri::Result<Submenu<Wry>> {
    let [app_shortcut, page_shortcut] = if cfg!(target_os = "macos") {
        ["Alt+Cmd+I", "Alt+Cmd+U"]
    } else {
        ["Ctrl+Shift+I", "Ctrl+Shift+U"]
    };
    let mut menu = SubmenuBuilder::new(app, tr("Tools")).item(&item(
        app,
        Command::CheckForUpdates,
        &tr("Check for updates"),
        None,
        updates::is_configured(app.config()),
    )?);
    if updates::release_page(app).is_some() {
        menu = menu.item(&item(
            app,
            Command::ShowReleaseNotes,
            &tr("Release notes"),
            None,
            true,
        )?);
    }
    menu.separator()
        .item(&item(
            app,
            Command::SaveLogs,
            &tr("Download app logs"),
            None,
            true,
        )?)
        .separator()
        .item(&item(
            app,
            Command::ToggleAppDeveloperTools,
            &tr("Toggle DevTools for Zulip app"),
            Some(app_shortcut),
            true,
        )?)
        .item(&item(
            app,
            Command::TogglePageDeveloperTools,
            &tr("Toggle DevTools for active tab"),
            Some(page_shortcut),
            content.allows(Command::TogglePageDeveloperTools),
        )?)
        .build()
}

fn help_menu(app: &AppHandle) -> tauri::Result<Submenu<Wry>> {
    let version = app.package_info().version.to_string();
    let about = AboutMetadataBuilder::new()
        .name(Some("Zulip"))
        .version(Some(&version))
        .website(Some(WEBSITE_URL))
        .license(Some("Apache-2.0"))
        .build();
    SubmenuBuilder::new(app, tr("Help"))
        .item(
            &MenuItemBuilder::new(tr_with(
                "Zulip Desktop v{version}",
                &[("version", &version)],
            ))
            .enabled(false)
            .build(app)?,
        )
        .about_with_text(tr("About Zulip"), Some(about))
        .item(&item(
            app,
            Command::OpenHelpCenter,
            &tr("Help center"),
            None,
            true,
        )?)
        .item(&item(
            app,
            Command::ContactSupport,
            &tr("Report an issue"),
            None,
            true,
        )?)
        .build()
}

fn item(
    app: &AppHandle,
    command: Command,
    text: &str,
    shortcut: Option<&str>,
    is_enabled: bool,
) -> tauri::Result<MenuItem<Wry>> {
    let mut item = MenuItemBuilder::with_id(command.id(), text).enabled(is_enabled);
    if let Some(shortcut) = shortcut {
        item = item.accelerator(shortcut);
    }
    item.build(app)
}

/// In the text of a menu item, `&` marks the letter that selects it.
fn literal(text: &str) -> String {
    let text = text.replace('&', "&&");
    if cfg!(windows) {
        // Its menus draw the invisible characters of `isolate` as boxes.
        text.replace(['\u{2068}', '\u{2069}'], "")
    } else {
        text
    }
}

/// Does what an item of the menu says.
pub(crate) fn handle(app: &AppHandle, menu_id: &MenuId) {
    let Some(command) = Command::from_id(menu_id) else {
        return;
    };
    if let Err(error) = run(app, command) {
        log::error!("The menu item {command:?} failed: {error}");
    }
    // The system changes the check mark of an item that the user clicks, even
    // if the state stays the same.
    if command.has_check_mark() {
        app.state::<AppMenu>().content.forget();
        app_state::show_outside_window(app);
    }
}

/// The organization whose page got the keys of "Copy Zulip URL" from the user, and
/// can give them back to the menu once. Only Windows needs this.
#[derive(Default)]
pub(crate) struct OfferedKey(Mutex<Option<OrganizationId>>);

/// Does what the user asked for in the page of an organization, with a shortcut
/// that the menu can't have.
pub(crate) fn follow_shortcut(
    app: &AppHandle,
    organization_id: OrganizationId,
    shortcut: PageShortcut,
) {
    // The user can't press a key in a page that is not on the screen.
    let is_on_screen = app
        .state::<AppState>()
        .read(|state| state.is_on_screen(organization_id));
    // This is second, so that other pages can't use up the limit.
    if !is_on_screen || !app.state::<LastShortcut>().is_next_allowed(Instant::now()) {
        return;
    }
    let result = match shortcut {
        PageShortcut::Back => run(app, Command::Back),
        PageShortcut::CopyAddress => {
            // Otherwise, a page could replace what the user copied at any time.
            if lock(&app.state::<OfferedKey>().0).take() != Some(organization_id) {
                return;
            }
            run(app, Command::CopyAddress)
        }
        PageShortcut::FocusRail => shell::focus_rail(app).map_err(Into::into),
        PageShortcut::Forward => run(app, Command::Forward),
        PageShortcut::Print => print::print(app).map_err(Into::into),
        PageShortcut::ReloadAll => run(app, Command::ReloadAll),
        PageShortcut::ResetZoom => run(app, Command::ResetZoom),
        PageShortcut::ShowMenuBar => show_hidden_bar(app).map_err(Into::into),
        PageShortcut::ZoomIn => run(app, Command::ZoomIn),
        PageShortcut::ZoomOut => run(app, Command::ZoomOut),
    };
    if let Err(error) = result {
        log::error!("The shortcut {shortcut:?} failed: {error}");
    }
}

/// Runs the commands of the shortcuts that GTK doesn't follow. It never does
/// that for the Tab key, and an item of the menu has only one shortcut. Other
/// apps for Linux redo with Ctrl+Shift+Z, not with the Ctrl+Y of our item.
///
/// On a French or Czech keyboard, for example, a digit needs Shift. There, GTK
/// only follows a shortcut such as Ctrl+1 if the user also presses Shift.
///
/// With a Russian or Arabic layout, GTK finds a shortcut by what the key types in
/// the user's other layout. But these have a comma too, on another key, and then
/// GTK only follows Ctrl+comma there.
#[cfg(target_os = "linux")]
pub(crate) fn listen_for_keys(app: &AppHandle, window: &Window) -> tauri::Result<()> {
    use gtk::{
        gdk::EventKey,
        glib::Propagation,
        prelude::{GtkWindowExt, WidgetExt},
    };

    let app = app.clone();
    let command_for_event = move |app: &AppHandle, event: &EventKey| {
        let digit_command = || {
            let digit = digit_with_shift(event)?;
            app.state::<AppState>()
                .read(|state| command_for_digit(digit, &state.organizations().ids()))
        };
        command_for_key(event.keyval(), event.state())
            .or_else(digit_command)
            .or_else(|| is_control_comma(event).then_some(Command::ShowSettings))
    };
    window
        .gtk_window()?
        .connect_key_press_event(move |window, event| {
            // GTK sends other keys to the menu first. A web view that has no use
            // for this one gives it back, and then the menu gets it.
            if is_code_shortcut(event.keyval(), event.state()) && window.propagate_key_event(event)
            {
                return Propagation::Stop;
            }
            let Some(command) = command_for_event(&app, event) else {
                return Propagation::Proceed;
            };
            if let Err(error) = run(&app, command) {
                log::error!("The shortcut for {command:?} failed: {error}");
            }
            Propagation::Stop
        });
    Ok(())
}

/// While the user writes a message, the web app formats code with the shortcut of
/// "Copy Zulip URL".
#[cfg(target_os = "linux")]
fn is_code_shortcut(key: gtk::gdk::keys::Key, state: gtk::gdk::ModifierType) -> bool {
    use gtk::gdk::{ModifierType, keys::constants};

    [constants::c, constants::C].contains(&key)
        && pressed_modifiers(state) == ModifierType::CONTROL_MASK | ModifierType::SHIFT_MASK
}

/// Returns the digit of a key that the user pressed with only Control, if it
/// needs Shift.
#[cfg(target_os = "linux")]
fn digit_with_shift(event: &gtk::gdk::EventKey) -> Option<usize> {
    use gtk::gdk::{Keymap, ModifierType, keys::Key};

    let digit = |key: Key| key.to_unicode()?.to_digit(10);
    if pressed_modifiers(event.state()) != ModifierType::CONTROL_MASK
        || digit(event.keyval()).is_some()
    {
        return None;
    }
    let (key, ..) = Keymap::for_display(&event.window()?.display())?.translate_keyboard_state(
        event.hardware_keycode().into(),
        ModifierType::SHIFT_MASK,
        event.group().into(),
    )?;
    digit(Key::from(key))?.try_into().ok()
}

#[cfg(target_os = "linux")]
fn is_control_comma(event: &gtk::gdk::EventKey) -> bool {
    use gtk::gdk::{Keymap, ModifierType, keys::Key};

    if pressed_modifiers(event.state()) != ModifierType::CONTROL_MASK {
        return false;
    }
    let Some(keymap) = event
        .window()
        .and_then(|window| Keymap::for_display(&window.display()))
    else {
        return false;
    };
    let in_other_layouts: Vec<Key> = keymap
        .entries_for_keycode(event.hardware_keycode().into())
        .into_iter()
        .filter(|(place, _)| place.level() == 0)
        .map(|(_, key)| Key::from(key))
        .collect();
    is_comma_in_latin_layout(event.keyval(), &in_other_layouts)
}

/// Returns whether a key that types another script is the comma in one of the
/// layouts. The semicolon of a French layout has a meaning of its own.
#[cfg(target_os = "linux")]
fn is_comma_in_latin_layout(
    typed: gtk::gdk::keys::Key,
    in_other_layouts: &[gtk::gdk::keys::Key],
) -> bool {
    let is_other_script = typed
        .to_unicode()
        .is_some_and(|letter| letter.is_alphabetic() && !letter.is_ascii());
    is_other_script && in_other_layouts.contains(&gtk::gdk::keys::constants::comma)
}

#[cfg(target_os = "linux")]
fn command_for_digit(digit: usize, organization_ids: &[OrganizationId]) -> Option<Command> {
    match digit.checked_sub(1) {
        Some(index) => organization_ids.get(index).copied().map(Command::SwitchTo),
        None => Some(Command::ResetZoom),
    }
}

/// The rest of the state is about Num Lock and the buttons of the mouse.
#[cfg(target_os = "linux")]
fn pressed_modifiers(state: gtk::gdk::ModifierType) -> gtk::gdk::ModifierType {
    use gtk::gdk::ModifierType;

    state
        & (ModifierType::CONTROL_MASK
            | ModifierType::SHIFT_MASK
            | ModifierType::MOD1_MASK
            | ModifierType::MOD4_MASK)
}

#[cfg(target_os = "linux")]
fn command_for_key(key: gtk::gdk::keys::Key, state: gtk::gdk::ModifierType) -> Option<Command> {
    use gtk::gdk::{ModifierType, keys::constants};

    let with_shift = ModifierType::CONTROL_MASK | ModifierType::SHIFT_MASK;
    let modifiers = pressed_modifiers(state);
    if key == constants::Tab && modifiers == ModifierType::CONTROL_MASK {
        Some(Command::SwitchToNext)
    } else if [constants::Tab, constants::ISO_Left_Tab].contains(&key) && modifiers == with_shift {
        Some(Command::SwitchToPrevious)
    } else if [constants::z, constants::Z].contains(&key) && modifiers == with_shift {
        Some(Command::Redo)
    } else {
        None
    }
}

/// Runs the commands of the shortcuts, which a web view on Windows doesn't pass
/// on to the menu.
#[cfg(windows)]
pub(crate) fn listen_for_keys(webview: &Webview) -> tauri::Result<()> {
    let app = webview.app_handle().clone();
    let organization_id = pages::organization_id(webview.label());
    webview.with_webview(move |webview| {
        let take = move |key| take_key(&app, organization_id, key);
        if let Err(error) = zulip_desktop_webview_keys::listen(&webview.controller(), take) {
            log::error!("Could not listen for the shortcuts of the menu: {error}");
        }
    })
}

/// Returns whether the key is a shortcut of the menu. The page doesn't get such
/// a key, also if its item is grey.
#[cfg(windows)]
fn take_key(app: &AppHandle, organization_id: Option<OrganizationId>, key: PressedKey) -> bool {
    let is_down = |modifier| winsafe::GetKeyState(modifier).0;
    let (command, is_allowed) = app.state::<AppState>().read(|state| {
        let command = command_for_key(key.code, is_down, &state.organizations().ids());
        let is_allowed = command.is_some_and(|command| MenuContent::new(state).allows(command));
        (command, is_allowed)
    });
    let Some(command) = command else {
        return false;
    };
    // While the user writes a message, the web app formats code with this one. If it
    // has no use for the key, `bridge/shortcuts.ts` gives it back.
    if command == Command::CopyAddress
        && let Some(organization_id) = organization_id
        && pages::comes_from_home(app, organization_id)
    {
        *lock(&app.state::<OfferedKey>().0) = Some(organization_id);
        return false;
    }
    if is_allowed && (!key.is_repeat || command.can_repeat()) {
        let app = app.clone();
        // The web view waits for the end of this function, and the command can
        // need the web view.
        tauri::async_runtime::spawn(async move {
            if u32::from(VK::TAB.raw()) == key.code && !is_released(&app, VK::TAB).await {
                return;
            }
            let result = app.clone().run_on_main_thread(move || {
                if let Err(error) = run(&app, command) {
                    log::error!("The shortcut for {command:?} failed: {error}");
                }
            });
            if let Err(error) = result {
                log::error!("Could not run {command:?}: {error}");
            }
        });
    }
    true
}

/// Waits until the user releases a key. Returns `false` if the user goes to
/// another app before that.
///
/// A web view that gets the focus while Tab is down moves to its first field.
/// This also happens to the page that the user leaves.
#[cfg(windows)]
async fn is_released(app: &AppHandle, key: VK) -> bool {
    while shell::has_focus(app) {
        let (sender, is_down) = oneshot::channel();
        // `GetAsyncKeyState` already changes before the web view gets the key. This
        // changes with it, but only on the main thread.
        let result = app.run_on_main_thread(move || {
            // Nothing waits anymore if the app ends.
            let _ = sender.send(winsafe::GetKeyState(key).0);
        });
        if result.is_err() {
            return false;
        }
        match is_down.await {
            Ok(true) => time::sleep(KEY_CHECK_INTERVAL).await,
            Ok(false) => return true,
            Err(_) => return false,
        }
    }
    false
}

/// Returns the command of a key and exactly these modifiers. `AltGr` is Control
/// and Alt together, and writes a character.
///
/// The web view has the shortcuts of the Edit and History menus itself. Without
/// the arrow, the page would think that the user pressed only Alt, which shows a
/// hidden menu bar.
#[cfg(windows)]
fn command_for_key(
    code: u32,
    is_down: impl Fn(VK) -> bool,
    organization_ids: &[OrganizationId],
) -> Option<Command> {
    if is_down(VK::LWIN) || is_down(VK::RWIN) {
        return None;
    }
    let commands: &[(VK, Command)] = match [VK::CONTROL, VK::SHIFT, VK::MENU].map(is_down) {
        [false, false, false] => &[(VK::F11, Command::ToggleFullScreen)],
        [true, false, false] => {
            let digits = (u32::from(VK::CHAR_1.raw())..).take(LAST_DIGIT);
            for (digit, organization_id) in digits.zip(organization_ids) {
                if code == digit {
                    return Some(Command::SwitchTo(*organization_id));
                }
            }
            &[
                (VK::OEM_COMMA, Command::ShowSettings),
                (VK::CHAR_M, Command::Minimize),
                (VK::CHAR_W, Command::Close),
                (VK::CHAR_Q, Command::Quit),
                (VK::CHAR_R, Command::Reload),
                (VK::OEM_PLUS, Command::ZoomIn),
                (VK::OEM_MINUS, Command::ZoomOut),
                (VK::CHAR_0, Command::ResetZoom),
                (VK::TAB, Command::SwitchToNext),
            ]
        }
        [true, true, false] => &[
            (VK::CHAR_N, Command::AddOrganization),
            (VK::CHAR_M, Command::ToggleDoNotDisturb),
            (VK::CHAR_K, Command::ShowKeyboardShortcuts),
            (VK::CHAR_C, Command::CopyAddress),
            (VK::CHAR_R, Command::ReloadAll),
            (VK::CHAR_S, Command::ToggleSidebar),
            (VK::CHAR_I, Command::ToggleAppDeveloperTools),
            (VK::CHAR_U, Command::TogglePageDeveloperTools),
            (VK::TAB, Command::SwitchToPrevious),
        ],
        _ => &[],
    };
    commands
        .iter()
        .find(|(key, _)| u32::from(key.raw()) == code)
        .map(|(_, command)| *command)
}

/// Shows a menu bar that the user has hidden, until the next time.
pub(crate) fn show_hidden_bar(app: &AppHandle) -> tauri::Result<()> {
    let is_hidden = app
        .state::<AppState>()
        .read(|state| state.settings().settings.hide_menu_bar);
    match shell::window(app) {
        Some(window) if is_hidden && window.is_menu_visible()? => window.hide_menu(),
        Some(window) if is_hidden => window.show_menu(),
        _ => Ok(()),
    }
}

fn run(app: &AppHandle, command: Command) -> Result<(), Box<dyn Error>> {
    match command {
        Command::AddOrganization => show_view(app, View::AddOrganization),
        Command::ShowSettings => show_view(app, View::Settings),
        Command::ToggleDoNotDisturb => {
            toggle(app, "do_not_disturb", |settings| settings.do_not_disturb)?;
        }
        Command::ToggleTrayIcon => {
            toggle(app, "show_tray_icon", |settings| settings.show_tray_icon)?;
        }
        Command::ToggleSidebar => {
            toggle(app, "show_sidebar", |settings| settings.show_sidebar)?;
        }
        Command::ToggleMenuBar => {
            toggle(app, "hide_menu_bar", |settings| settings.hide_menu_bar)?;
        }
        Command::ShowKeyboardShortcuts => {
            shell::show(app);
            send_to_active(app, WebAppEvent::ShowKeyboardShortcuts);
        }
        Command::LogOut => {
            shell::show(app);
            send_to_active(app, WebAppEvent::Logout);
        }
        Command::CopyAddress => {
            if let Some(organization) = active_organization(app) {
                clipboard::copy(app, organization.url.to_string())?;
            }
        }
        Command::Reload => pages::reload_active(app),
        Command::ReloadAll => pages::reload_all(app),
        Command::ZoomIn => zoom::change(app, Zoom::In)?,
        Command::ZoomOut => zoom::change(app, Zoom::Out)?,
        Command::ResetZoom => zoom::change(app, Zoom::Reset)?,
        Command::Back => pages::go_back_in_active(app),
        Command::Forward => pages::run_script_in_active(app, "history.forward()")?,
        Command::SwitchTo(organization_id) => switch(app, |_| Some(organization_id))?,
        Command::SwitchToNext => switch(app, |state| {
            state.organizations().next(state.active_organization_id())
        })?,
        Command::SwitchToPrevious => switch(app, |state| {
            state
                .organizations()
                .previous(state.active_organization_id())
        })?,
        Command::OpenHelpCenter => opener::open(HELP_URL)?,
        Command::ContactSupport => opener::open(SUPPORT_URL)?,
        Command::CheckForUpdates => {
            shell::show(app);
            update_messages::check_from_menu(app);
        }
        Command::ShowReleaseNotes => {
            if let Some(url) = updates::release_page(app) {
                opener::open(url)?;
            }
        }
        Command::SaveLogs => save_logs::save_and_show(app),
        Command::ToggleAppDeveloperTools => {
            if let Some(webview) = app.get_webview(shell::WEBVIEW_LABEL) {
                toggle_developer_tools(app, &webview);
            }
        }
        Command::TogglePageDeveloperTools => {
            if let Some(webview) = pages::active(app) {
                toggle_developer_tools(app, &webview);
            }
        }
        Command::ToggleFullScreen => {
            if let Some(window) = shell::window(app) {
                window.set_fullscreen(!shell::covers_screen(&window)?)?;
            }
        }
        #[cfg(windows)]
        Command::Undo => press_with_control(app, &[], Key::Z)?,
        #[cfg(windows)]
        Command::Redo => press_with_control(app, &[], Key::Y)?,
        #[cfg(windows)]
        Command::Cut => press_with_control(app, &[], Key::X)?,
        #[cfg(windows)]
        Command::Copy => press_with_control(app, &[], Key::C)?,
        #[cfg(windows)]
        Command::Paste => press_with_control(app, &[], Key::V)?,
        #[cfg(windows)]
        Command::PasteAndMatchStyle => press_with_control(app, &[Key::Shift], Key::V)?,
        #[cfg(windows)]
        Command::SelectAll => press_with_control(app, &[], Key::A)?,
        #[cfg(target_os = "linux")]
        Command::Redo | Command::Paste | Command::PasteAndMatchStyle => edit(app, command)?,
        Command::Minimize => {
            if let Some(window) = shell::window(app) {
                window.minimize()?;
            }
        }
        Command::Close => {
            if let Some(window) = shell::window(app) {
                window.close()?;
            }
        }
        Command::Quit => restart::quit(app),
    }
    Ok(())
}

/// Presses keys in the web view that has the focus.
#[cfg(windows)]
fn press_with_control(
    app: &AppHandle,
    modifiers: &[Key],
    letter: Key,
) -> Result<(), Box<dyn Error>> {
    // Otherwise the keys would go to another app.
    if !shell::has_focus(app) {
        return Ok(());
    }
    // It releases the keys at the end of this function.
    let mut keyboard = Enigo::new(&enigo::Settings::default())?;
    keyboard.key(Key::Control, Direction::Press)?;
    for modifier in modifiers {
        keyboard.key(*modifier, Direction::Press)?;
    }
    keyboard.key(letter, Direction::Click)?;
    Ok(())
}

/// Edits the text in the web view that has the focus.
///
/// Tauri has an item for "Paste and match style" only on macOS. Its item for
/// "Paste" doesn't tell the app about a paste.
#[cfg(target_os = "linux")]
fn edit(app: &AppHandle, command: Command) -> tauri::Result<()> {
    use gtk::prelude::WidgetExt;
    use webkit2gtk::WebViewExt;

    let editing_command = match command {
        Command::Redo => "Redo",
        Command::PasteAndMatchStyle => "PasteAsPlainText",
        _ => "Paste",
    };
    for (label, webview) in app.webviews() {
        let organization_id = pages::organization_id(&label);
        let app = app.clone();
        webview.with_webview(move |webview| {
            let webview = webview.inner();
            if webview.is_focus() {
                if !matches!(command, Command::Redo)
                    && let Some(organization_id) = organization_id
                {
                    pasted_picture::keep(&app, organization_id);
                }
                webview.execute_editing_command(editing_command);
            }
        })?;
    }
    Ok(())
}

/// Lets the developer tools of a page start in a window of their own. macOS would
/// put them into the window of the app, on top of the list of organizations.
///
/// The user can still move them there, which this keeps.
#[cfg(target_os = "macos")]
pub(crate) fn give_developer_tools_a_window() {
    use objc2_foundation::{NSUserDefaults, ns_string};

    let name = ns_string!("__WebInspectorPageGroupLevel1__.WebKit2InspectorStartsAttached");
    let defaults = NSUserDefaults::standardUserDefaults();
    if defaults.objectForKey(name).is_none() {
        defaults.setBool_forKey(false, name);
    }
}

fn toggle_developer_tools(app: &AppHandle, webview: &Webview) {
    if webview.is_devtools_open() {
        webview.close_devtools();
        // On macOS, tools in the window of the app leave the page as wide as the
        // window, and keep the keyboard.
        pages::lay_out(app);
        pages::focus(app);
    } else {
        webview.open_devtools();
    }
}

fn send_to_active(app: &AppHandle, name: WebAppEvent) {
    let active = app.state::<AppState>().read(State::active_organization_id);
    if let Some(organization_id) = active {
        let message = PageMessage::Event { name };
        app.state::<PageConnections>()
            .send(app, organization_id, message);
    }
}

fn toggle(
    app: &AppHandle,
    name: &'static str,
    read: impl FnOnce(&Settings) -> bool,
) -> Result<(), Box<dyn Error>> {
    let is_on = app
        .state::<AppState>()
        .read(|state| read(&state.settings().settings));
    unsaved::attempt(app, move |app| {
        app_state::change(app, |state| state.change_setting(name, Value::Bool(!is_on)))
    })?;
    Ok(())
}

/// On macOS, the menu is there even while the window is hidden.
fn switch(
    app: &AppHandle,
    choose: impl FnOnce(&State) -> Option<OrganizationId>,
) -> Result<(), Box<dyn Error>> {
    app_state::change(app, |state| match choose(state) {
        Some(organization_id) => state.activate_organization(organization_id),
        None => Ok(()),
    })?;
    shell::show(app);
    // It can be the one that is already open, while the list has the keyboard.
    pages::focus(app);
    Ok(())
}

pub(crate) fn show_view(app: &AppHandle, view: View) {
    app_state::change(app, |state| state.show_view(view));
    shell::show(app);
}

fn active_organization(app: &AppHandle) -> Option<Organization> {
    app.state::<AppState>().read(|state| {
        let organization_id = state.active_organization_id()?;
        state.organizations().get(organization_id).cloned()
    })
}

#[cfg(test)]
mod tests {
    use zulip_desktop_core::isolate;

    use super::*;

    #[test]
    fn a_command_is_found_by_its_id() {
        let switch_to = Command::SwitchTo(OrganizationId::generate());
        for command in [Command::Reload, Command::SwitchToNext, switch_to] {
            assert_eq!(Command::from_id(&command.id()), Some(command));
        }
    }

    #[test]
    fn the_settings_leave_the_page_behind_them_alone() {
        let mut content = MenuContent {
            has_page: true,
            has_usable_page: true,
            ..MenuContent::default()
        };
        let needs_a_page = [Command::Reload, Command::ZoomIn, Command::Back];
        assert_eq!(
            needs_a_page.map(|command| content.allows(command)),
            [true; 3]
        );

        content.has_page = false;
        content.has_usable_page = false;

        assert_eq!(
            needs_a_page.map(|command| content.allows(command)),
            [false; 3]
        );
        assert!(content.allows(Command::ToggleFullScreen));
    }

    #[test]
    fn the_items_of_other_menus_are_ignored() {
        for id in ["tray-quit", "switch-to-nothing", ""] {
            assert_eq!(Command::from_id(&MenuId::new(id)), None, "{id}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_shortcut_needs_exactly_its_keys() {
        let organization_ids = [OrganizationId::generate(), OrganizationId::generate()];
        let command = |modifiers: &[VK], key: VK| {
            let is_down = |modifier| modifiers.contains(&modifier);
            command_for_key(key.raw().into(), is_down, &organization_ids)
        };

        for (modifiers, key, expected) in [
            (&[][..], VK::F11, Command::ToggleFullScreen),
            (&[VK::CONTROL], VK::CHAR_Q, Command::Quit),
            (&[VK::CONTROL], VK::TAB, Command::SwitchToNext),
            (
                &[VK::CONTROL],
                VK::CHAR_2,
                Command::SwitchTo(organization_ids[1]),
            ),
            (
                &[VK::CONTROL, VK::SHIFT],
                VK::CHAR_M,
                Command::ToggleDoNotDisturb,
            ),
        ] {
            assert_eq!(command(modifiers, key), Some(expected));
        }
        for (modifiers, key) in [
            (&[][..], VK::CHAR_Q),
            (&[], VK::LEFT),
            (&[VK::SHIFT], VK::CHAR_2),
            (&[VK::CONTROL], VK::F11),
            // There are only two organizations.
            (&[VK::CONTROL], VK::CHAR_3),
            // The web view has these.
            (&[VK::CONTROL], VK::CHAR_C),
            (&[VK::MENU], VK::LEFT),
            // AltGr writes "@" with this key on a German keyboard.
            (&[VK::CONTROL, VK::MENU], VK::CHAR_Q),
            (&[VK::LWIN, VK::CONTROL], VK::CHAR_2),
        ] {
            assert_eq!(command(modifiers, key), None, "{modifiers:?} {key:?}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn keys_that_gtk_leaves_out_have_commands() {
        use gtk::gdk::{ModifierType, keys::constants};

        let control = ModifierType::CONTROL_MASK;
        let shift = ModifierType::SHIFT_MASK;
        let num_lock = ModifierType::MOD2_MASK;
        for (key, modifiers, expected) in [
            (
                constants::Tab,
                control | num_lock,
                Some(Command::SwitchToNext),
            ),
            (
                constants::ISO_Left_Tab,
                control | shift,
                Some(Command::SwitchToPrevious),
            ),
            (constants::Tab, ModifierType::empty(), None),
            (constants::ISO_Left_Tab, shift, None),
            (constants::Tab, control | ModifierType::MOD1_MASK, None),
            (constants::Z, control | shift, Some(Command::Redo)),
            // With Caps Lock, this is the lower-case letter.
            (constants::z, control | shift, Some(Command::Redo)),
            (constants::z, control, None),
            (constants::a, control, None),
        ] {
            assert_eq!(command_for_key(key, modifiers), expected);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_digit_switches_or_resets_the_zoom() {
        let organization_ids = [OrganizationId::generate(), OrganizationId::generate()];

        for (digit, expected) in [
            (1, Some(Command::SwitchTo(organization_ids[0]))),
            (2, Some(Command::SwitchTo(organization_ids[1]))),
            (3, None),
            (0, Some(Command::ResetZoom)),
        ] {
            assert_eq!(command_for_digit(digit, &organization_ids), expected);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_key_of_another_script_can_be_the_comma() {
        use gtk::gdk::keys::constants::{Arabic_waw, Cyrillic_be, comma, semicolon};

        assert!(is_comma_in_latin_layout(Cyrillic_be, &[comma, Cyrillic_be]));
        assert!(is_comma_in_latin_layout(Arabic_waw, &[Arabic_waw, comma]));
        assert!(!is_comma_in_latin_layout(Cyrillic_be, &[Cyrillic_be]));
        assert!(!is_comma_in_latin_layout(semicolon, &[semicolon, comma]));
        // GTK follows this one.
        assert!(!is_comma_in_latin_layout(comma, &[comma, Cyrillic_be]));
    }

    #[test]
    fn the_name_of_an_organization_is_shown_as_it_is() {
        assert_eq!(literal("R&D"), "R&&D");
        let expected = if cfg!(windows) {
            "Zulip".to_owned()
        } else {
            isolate("Zulip")
        };
        assert_eq!(literal(&isolate("Zulip")), expected);
    }
}
