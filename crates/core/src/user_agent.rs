/// The version of zulip-desktop that this app is compatible with.
///
/// Zulip servers refuse versions that are too old, and offer the login flow
/// for desktop apps only to `ZulipElectron`. So this has to name a supported
/// version of zulip-desktop, whatever the version of this app is. See
/// `DESKTOP_MINIMUM_VERSION` in zulip/zulip.
const COMPATIBLE_VERSION: &str = "5.14.3";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Platform {
    Linux,
    MacOs,
    Windows,
}

impl Platform {
    pub const CURRENT: Self = if cfg!(target_os = "macos") {
        Self::MacOs
    } else if cfg!(windows) {
        Self::Windows
    } else {
        Self::Linux
    };
}

/// Returns the user agent for the pages of an organization.
///
/// Apart from the names of the two apps, this is what the system's web view
/// would send. The app's own name comes last, so that it can be told from
/// zulip-desktop.
#[must_use]
pub fn user_agent(platform: Platform, webview_version: &str) -> String {
    let app_version = env!("CARGO_PKG_VERSION");
    let engine = match platform {
        Platform::Linux => "(X11; Linux) AppleWebKit/605.1.15 (KHTML, like Gecko) Safari/605.1.15",
        Platform::MacOs => {
            "(Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)"
        }
        Platform::Windows => {
            // WebView2's version is that of its Chromium.
            let major = webview_version.split('.').next().unwrap_or_default();
            &format!(
                "(Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) \
                 Chrome/{major}.0.0.0 Safari/537.36 Edg/{major}.0.0.0"
            )
        }
    };
    format!("ZulipElectron/{COMPATIBLE_VERSION} {engine} ZulipTauri/{app_version}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLATFORMS: [Platform; 3] = [Platform::Linux, Platform::MacOs, Platform::Windows];

    #[test]
    fn servers_can_read_the_name_and_a_supported_version() {
        for platform in PLATFORMS {
            let user_agent = user_agent(platform, "143.0.3650.80");

            // zulip/zulip takes the name up to the first slash, and the
            // version up to the next space.
            let (name, rest) = user_agent.split_once('/').unwrap();
            assert_eq!(name, "ZulipElectron");
            let version = rest.split(' ').next().unwrap();
            let version: Vec<u32> = version
                .split('.')
                .map(|part| part.parse().unwrap())
                .collect();
            // DESKTOP_WARNING_VERSION in zulip/zulip, as of December 2026.
            assert!(version >= vec![5, 9, 3]);
        }
    }

    #[test]
    fn it_names_this_app() {
        for platform in PLATFORMS {
            assert!(user_agent(platform, "1.2").ends_with(" ZulipTauri/0.1.0"));
        }
    }

    #[test]
    fn it_names_the_browser_that_windows_uses() {
        let user_agent = user_agent(Platform::Windows, "143.0.3650.80");

        assert!(user_agent.contains(" Chrome/143.0.0.0 "), "{user_agent}");
    }
}
