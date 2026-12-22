//! What differs between operating systems.

use std::path::PathBuf;

use zulip_desktop_core::Platform;

/// How the app presents itself to servers.
pub(crate) fn user_agent() -> String {
    zulip_desktop_core::user_agent(
        Platform::CURRENT,
        &tauri::webview_version().unwrap_or_default(),
    )
}

/// The file that a system administrator can provide.
pub(crate) fn enterprise_config() -> PathBuf {
    PathBuf::from(if cfg!(windows) {
        r"C:\Program Files\Zulip-Desktop-Config\global_config.json"
    } else {
        "/etc/zulip-desktop-config/global_config.json"
    })
}
