use tauri_build::{AppManifest, Attributes};

/// The commands that only the app's own page may use.
///
/// Without this list, every page could use every command, including the page of
/// an organization. A command that isn't listed is refused.
const SHELL_COMMANDS: &[&str] = &[
    "activate_organization",
    "change_setting",
    "place_page",
    "subscribe",
];

fn main() {
    let attributes = Attributes::new().app_manifest(AppManifest::new().commands(SHELL_COMMANDS));
    if let Err(error) = tauri_build::try_build(attributes) {
        println!("cargo::error={error:#}");
    }
}
