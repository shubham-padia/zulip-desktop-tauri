use std::path::Path;

use tauri_build::{AppManifest, Attributes};

/// The commands that only the app's own page may use.
///
/// Without this list, every page could use every command, including the page of
/// an organization. A command that isn't listed is refused.
const SHELL_COMMANDS: &[&str] = &[
    "activate_organization",
    "add_account",
    "add_organization",
    "announce",
    "change_setting",
    "change_settings",
    "check_for_updates",
    "choose_custom_css_file",
    "choose_downloads_folder",
    "disconnect_organization",
    "dismiss_unsaved_change",
    "download_update",
    "find_downloads_folder",
    "find_organization",
    "focus_page",
    "focus_shell",
    "get_translation",
    "go_back",
    "is_custom_css_file_missing",
    "list_languages",
    "list_spelling_languages",
    "move_organization",
    "open_organization_menu",
    "open_organization_settings",
    "place_page",
    "reload_page",
    "reset_app",
    "restart",
    "restart_to_update",
    "retry_connection",
    "retry_unsaved_change",
    "save_logs",
    "show_menu_bar",
    "show_saved_logs",
    "show_view",
    "subscribe",
];

/// The commands that the page of an organization may use.
const BRIDGE_COMMANDS: &[&str] = &[
    "close_notification",
    "connect_page",
    "offer_pasted_files",
    "read_pasted_picture",
    "report_page_event",
    "show_notification",
    "wait_for_login_token",
];

const BRIDGE_SCRIPT: &str = "../dist/bridge/bridge.js";

fn main() {
    println!("cargo::rerun-if-changed={BRIDGE_SCRIPT}");
    if !Path::new(BRIDGE_SCRIPT).exists() {
        println!("cargo::error=Run `pnpm build:bridge` first, to build {BRIDGE_SCRIPT}.");
    }

    let commands = [SHELL_COMMANDS, BRIDGE_COMMANDS].concat().leak();
    let attributes = Attributes::new().app_manifest(AppManifest::new().commands(commands));
    if let Err(error) = tauri_build::try_build(attributes) {
        println!("cargo::error={error:#}");
    }
}
