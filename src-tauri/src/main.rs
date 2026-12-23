//! The Zulip desktop app.

// Without this, Windows opens a console beside the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_state;
mod arguments;
mod attention;
mod badge;
mod bridge;
mod clipboard;
mod commands;
mod confirm;
mod connections;
mod crashes;
mod custom_css;
mod dialogs;
mod disconnect;
mod downloads;
#[cfg(target_os = "linux")]
mod drops;
#[cfg(target_os = "linux")]
mod fatal_error;
mod i18n;
mod idle;
mod installation;
#[cfg(target_os = "macos")]
mod keep_awake;
mod links;
mod login;
#[cfg(target_os = "linux")]
mod memory;
mod menu;
mod notifications;
mod opener;
mod organization_icons;
mod organization_menu;
#[cfg(target_os = "macos")]
mod page_dialogs;
mod pages;
#[cfg(target_os = "linux")]
mod pasted_picture;
mod platform;
mod print;
mod proxy;
mod reset;
mod restart;
#[cfg(target_os = "linux")]
mod sandbox;
mod save_logs;
mod shell;
mod sounds;
mod spelling;
mod start_at_login;
mod temporary;
mod tray;
mod unsaved;
mod update_messages;
mod updates;
mod window_place;
mod zoom;

use std::{env, error::Error};

use log::LevelFilter;
use tauri::{
    App, AppHandle, Context, Manager, RunEvent,
    plugin::{self, TauriPlugin},
};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
use tauri_plugin_log::{RotationStrategy, Target, TargetKind, attach_logger};
use zulip_desktop_core::{AppInfo, ServerClient, State};

use crate::{
    app_state::{AppState, StateChanged},
    arguments::Arguments,
    badge::Badge,
    bridge::{LastShortcut, PageConnections, WaitingReports},
    clipboard::AppClipboard,
    connections::Connections,
    custom_css::CustomCss,
    downloads::DownloadsState,
    i18n::{Language, tr, tr_with},
    links::RecentLinks,
    login::Logins,
    menu::AppMenu,
    notifications::PageNotifications,
    pages::{Opening, PageLayout, WaitingMoves},
    print::PrintLimit,
    restart::{Reopened, SavedDrafts},
    save_logs::SavedLogs,
    spelling::Spelling,
    start_at_login::StartAtLogin,
    tray::Tray,
    unsaved::UnsavedChange,
    window_place::SavedPlace,
    zoom::ZoomLevels,
};

fn main() -> Result<(), Box<dyn Error>> {
    // `env::args` panics if an argument isn't valid Unicode.
    let arguments = env::args_os().map(|argument| argument.to_string_lossy().into_owned());
    let arguments = Arguments::parse(arguments)?;
    #[cfg(target_os = "linux")]
    let sandbox = prepare_webkit();
    let mut context = context();
    let config = context.config_mut();
    config.identifier = arguments.identifier(&config.identifier);

    let has_own_profile = arguments.profile.is_some();
    #[cfg(target_os = "macos")]
    let takes_focus = arguments.takes_focus();

    let builder = tauri::Builder::default()
        // This has to come first, so that a second copy stops before it does
        // anything else.
        .plugin(tauri_plugin_single_instance::init(|app, arguments, _| {
            if !Arguments::parse(arguments).is_ok_and(|arguments| arguments.takes_focus()) {
                return;
            }
            restart::reopen(app);
        }))
        .plugin(log_plugin())
        .plugin(dialogs::plugin())
        .invoke_handler(tauri::generate_handler![
            bridge::close_notification,
            bridge::connect_page,
            #[cfg(target_os = "linux")]
            bridge::read_pasted_picture,
            bridge::report_page_event,
            bridge::show_notification,
            bridge::wait_for_login_token,
            commands::activate_organization,
            commands::add_account,
            commands::add_organization,
            commands::change_setting,
            commands::change_settings,
            commands::check_for_updates,
            commands::choose_custom_css_file,
            commands::choose_downloads_folder,
            commands::disconnect_organization,
            commands::dismiss_unsaved_change,
            commands::download_update,
            commands::find_downloads_folder,
            commands::find_organization,
            commands::focus_page,
            commands::focus_shell,
            commands::get_translation,
            commands::go_back,
            commands::is_custom_css_file_missing,
            commands::list_languages,
            commands::list_spelling_languages,
            commands::move_organization,
            commands::open_organization_menu,
            commands::open_organization_settings,
            commands::place_page,
            commands::reload_page,
            commands::reset_app,
            commands::restart,
            commands::restart_to_update,
            commands::retry_connection,
            commands::retry_unsaved_change,
            commands::save_logs,
            commands::show_menu_bar,
            commands::show_saved_logs,
            commands::show_view,
            commands::subscribe,
        ])
        .register_uri_scheme_protocol(organization_icons::SCHEME, |context, request| {
            organization_icons::answer(&context, &request)
        })
        .on_menu_event(|app, event| menu::handle(app, event.id()))
        .on_menu_event(|app, event| organization_menu::handle(app, event.id()))
        .setup(move |app| {
            #[cfg(target_os = "linux")]
            sandbox::log_problem(&sandbox);
            set_up(app, &arguments);
            Ok(())
        });
    // A copy for development must not start in place of the installed one.
    let builder = if tauri::is_dev() || has_own_profile {
        builder
    } else {
        builder.plugin(tauri_plugin_autostart::Builder::new().build())
    };
    #[cfg(target_os = "macos")]
    let builder = prepare_for_macos(builder, takes_focus);
    // This plugin can't start without its configuration.
    let builder = if updates::is_configured(context.config()) {
        builder.plugin(tauri_plugin_updater::Builder::new().build())
    } else {
        builder
    };
    let app = builder
        .build(context)
        .inspect_err(|error| dialogs::show_without_app(&start_failure(error)))?;
    app.run(|app, event| handle_event(app, &event));
    Ok(())
}

fn handle_event(app: &AppHandle, event: &RunEvent) {
    match event {
        RunEvent::ExitRequested { code, .. } => updates::exit_requested(app, *code),
        RunEvent::Exit => {
            #[cfg(target_os = "macos")]
            restart::finish_pages(app);
            updates::install(app);
        }
        // The user clicked the icon in the Dock.
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => restart::reopen(app),
        _ => {}
    }
}

#[cfg(target_os = "macos")]
fn prepare_for_macos(
    builder: tauri::Builder<tauri::Wry>,
    takes_focus: bool,
) -> tauri::Builder<tauri::Wry> {
    builder
        .activate_ignoring_other_apps(takes_focus)
        .enable_macos_default_menu(false)
        .on_web_content_process_terminate(recover)
        .register_asynchronous_uri_scheme_protocol(
            page_dialogs::SCHEME,
            |context, request, responder| page_dialogs::handle(&context, &request, responder),
        )
}

/// Returns why if the pages are not isolated.
#[cfg(target_os = "linux")]
fn prepare_webkit() -> std::io::Result<()> {
    // This ends the process if it only has to explain an error.
    fatal_error::explain();
    let sandbox = sandbox::turn_on();
    fatal_error::watch();
    sandbox
}

/// The other systems tell this to each web view.
#[cfg(target_os = "macos")]
fn recover(webview: &tauri::Webview) {
    if let Some(organization_id) = pages::organization_id(webview.label()) {
        crashes::recover(webview.app_handle(), organization_id);
    } else {
        shell::recover(webview.app_handle());
    }
}

/// What `build.rs` made. The macro can only be used once.
fn context() -> Context {
    tauri::generate_context!()
}

fn set_up(app: &App, arguments: &Arguments) {
    if let Err(error) = try_to_set_up(app, arguments) {
        stop(app.handle(), error.as_ref());
    }
}

fn try_to_set_up(app: &App, arguments: &Arguments) -> Result<(), Box<dyn Error>> {
    let reset_result = reset::finish(app.handle());
    let folders = app_state::folders(app, arguments.profile.is_some())?;
    let app_info = AppInfo {
        version: app.package_info().version.to_string(),
        updated_by_package_manager: installation::is_left_to_package_manager(app.config()),
    };
    let state = State::load(&folders, app_info)?;
    let proxy = state.proxy().cloned();
    app.manage(AppState::new(state));
    app.manage(StateChanged::default());
    app.manage(AppMenu::default());
    app.manage(Tray::default());
    app.manage(Language::default());
    // A dialog can come before the first update of everything.
    i18n::update(app.handle());
    app.manage(ServerClient::new(
        &platform::user_agent(),
        proxy.as_ref().ok(),
    ));
    app.manage(Reopened::default());
    app.manage(SavedDrafts::default());
    app.manage(Connections::default());
    app.manage(crashes::Crashes::default());
    app.manage(RecentLinks::default());
    #[cfg(target_os = "macos")]
    app.manage(page_dialogs::PageDialogs::default());
    app.manage(shell::ShownColors::default());
    app.manage(sounds::Sounds::default());
    #[cfg(target_os = "linux")]
    app.manage(pasted_picture::PastedPicture::default());
    app.manage(Spelling::default());
    app.manage(CustomCss::default());
    app.manage(SavedLogs::default());
    app.manage(StartAtLogin::default());
    app.manage(Logins::default());
    app.manage(PageConnections::default());
    app.manage(WaitingReports::default());
    app.manage(LastShortcut::default());
    app.manage(AppClipboard::default());
    app.manage(PageLayout::default());
    app.manage(WaitingMoves::default());
    app.manage(Opening::default());
    app.manage(PrintLimit::default());
    app.manage(Badge::default());
    app.manage(PageNotifications::default());
    app.manage(UnsavedChange::default());
    app.manage(SavedPlace::load(app.handle(), &folders)?);
    app.manage(DownloadsState::default());
    app.manage(ZoomLevels::load(&folders.config));
    if let Err(error) = temporary::delete_all(app.handle()) {
        log::warn!("Could not delete temporary files: {error}");
    }
    if let Err(error) = start_at_login::check(app.handle()) {
        log::error!("Could not check whether the app starts at login: {error}");
    }
    #[cfg(target_os = "macos")]
    {
        spelling::turn_on_in_system();
        spelling::keep_typed_text();
    }
    shell::open(app.handle(), arguments)?;
    if let Err(error) = reset_result {
        reset::explain_failure(app.handle(), error.as_ref());
    }
    if let Err(problem) = proxy {
        log::error!("The app can't use the proxy settings: {problem:?}");
    }
    if app
        .state::<AppState>()
        .read(State::has_unusable_enterprise_config)
    {
        explain_enterprise_config(app.handle());
    }
    explain_incomplete_import(app.handle());
    explain_missing_organizations(app.handle());
    explain_damaged_settings(app.handle());
    pages::open_all(app.handle());
    pages::delete_removed_profiles(app.handle());
    connections::watch_for_wake(app.handle());
    app_state::show_outside_window(app.handle());
    idle::watch(app.handle());
    #[cfg(target_os = "macos")]
    keep_awake::start(app.handle());
    #[cfg(unix)]
    restart::watch_for_termination(app.handle());
    #[cfg(windows)]
    restart::watch_for_end_of_session(app.handle());
    updates::start(app.handle());
    Ok(())
}

/// Only an administrator can repair the file, so the user has to ask for that.
fn explain_enterprise_config(app: &AppHandle) {
    let title = tr("Error loading global_config");
    let text = tr(
        "We encountered an error while reading global_config.json, please make sure the file \
         contains valid JSON and valid values. Zulip won't connect to any server until this is \
         fixed.",
    );
    dialogs::report(app, title, text);
}

fn explain_incomplete_import(app: &AppHandle) {
    let folder = app.state::<AppState>().read(|state| {
        let folder = state.unimported_organizations_folder()?;
        Some(folder.display().to_string())
    });
    let Some(folder) = folder else { return };
    let title = tr("Some of your organizations are missing");
    let text = tr_with(
        "Zulip could not import everything from its previous version. You can add the missing \
         organizations again. The old list is still in {directory}.",
        &[("directory", &folder)],
    );
    dialogs::report(app, title, text);
}

fn explain_missing_organizations(app: &AppHandle) {
    let folder = app.state::<AppState>().read(|state| {
        let folder = state.damaged_organizations_folder()?;
        Some(folder.display().to_string())
    });
    let Some(folder) = folder else { return };
    let title = tr("Some of your organizations are missing");
    let text = tr_with(
        "The list of your organizations is damaged. You may have to add your previous \
         organizations again. The damaged list is still in {directory}.",
        &[("directory", &folder)],
    );
    dialogs::report(app, title, text);
}

/// Without this, the app could go around the user's proxy, and they would not
/// know.
fn explain_damaged_settings(app: &AppHandle) {
    let folder = app.state::<AppState>().read(|state| {
        let folder = state.damaged_settings_folder()?;
        Some(folder.display().to_string())
    });
    let Some(folder) = folder else { return };
    let title = tr("Some of your settings are lost");
    let text = tr_with(
        "Your settings are damaged, so Zulip uses the default for those that it can't read. \
         Check them, above all the proxy. The damaged settings are still in {directory}.",
        &[("directory", &folder)],
    );
    dialogs::report(app, title, text);
}

/// Tells the user why the app can't start. Going on could replace files that
/// can still be repaired.
fn stop(app: &AppHandle, error: &dyn Error) {
    log::error!("{error}");
    let app_to_exit = app.clone();
    app.dialog()
        .message(start_failure(error))
        .kind(MessageDialogKind::Error)
        .show(move |_| app_to_exit.exit(1));
}

fn start_failure(error: &dyn Error) -> String {
    tr_with(
        "Zulip can't start: {error}.",
        &[("error", &error.to_string())],
    )
}

/// The app can start without a log file, for example if it may not write to the
/// folder. The plugin alone would stop it.
fn log_plugin() -> TauriPlugin<tauri::Wry> {
    let builder = || {
        tauri_plugin_log::Builder::new()
            .level(LevelFilter::Info)
            .max_file_size(1_000_000)
            .rotation_strategy(RotationStrategy::KeepSome(3))
    };
    plugin::Builder::new("log-file")
        .setup(move |app, _| {
            let (result, problem) = match builder().split(app) {
                Ok(logger) => (logger, None),
                Err(error) => {
                    let only_stdout = [Target::new(TargetKind::Stdout)];
                    (builder().targets(only_stdout).split(app)?, Some(error))
                }
            };
            let (_, level, logger) = result;
            attach_logger(level, logger)?;
            if let Some(error) = problem {
                log::error!("Could not open the log file: {error}");
            }
            Ok(())
        })
        .build()
}
