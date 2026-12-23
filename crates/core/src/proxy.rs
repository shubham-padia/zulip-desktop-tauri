use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use url::Url;

use crate::{Platform, ProxyBypass, ProxyError, ProxyRules, proxy_server::saved_as_string};

/// How the app connects to servers.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProxyMode {
    /// As the system's settings say.
    System,
    /// As the app's other proxy settings say.
    Manual,
    /// Without a proxy server.
    Direct,
}

impl Default for ProxyMode {
    /// Like zulip-desktop, the app uses a proxy only if the user wants one. On
    /// macOS, a web view always uses the one of the system.
    fn default() -> Self {
        if cfg!(target_os = "macos") {
            Self::System
        } else {
            Self::Direct
        }
    }
}

/// The address of a PAC file, a script that chooses a proxy server.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TS)]
#[serde(try_from = "String", into = "String")]
#[ts(export, type = "string")]
pub struct PacUrl(Url);

impl FromStr for PacUrl {
    type Err = ProxyError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let url: Url = text.parse().map_err(|_| ProxyError::InvalidPacUrl)?;
        match url.scheme() {
            "http" | "https" => Ok(Self(url)),
            // The address contains the script itself. This becomes a part of a
            // command line, and `Url` keeps a space here, with what could be
            // another argument after it.
            "data" => url
                .as_str()
                .replace(' ', "%20")
                .replace('"', "%22")
                .parse()
                .map(Self)
                .map_err(|_| ProxyError::InvalidPacUrl),
            // Chromium doesn't load a script from a file.
            _ => Err(ProxyError::InvalidPacUrl),
        }
    }
}

impl fmt::Display for PacUrl {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

saved_as_string!(PacUrl);

/// What the proxy settings mean together.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Proxy {
    System,
    Direct,
    Pac(PacUrl),
    Servers {
        rules: ProxyRules,
        bypass: ProxyBypass,
    },
    /// The user wants a proxy server of their own, but none is saved, or it
    /// can't be read.
    Missing,
}

/// Which of the proxy settings the system's web view can't follow.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProxyProblem {
    PacUnsupported,
    DirectUnsupported,
    /// There is no server, or only one of an unsupported kind.
    NoUsableServer,
    /// There is no server for `https` addresses, and the app can't connect to
    /// those directly.
    NoHttpsServer,
    /// There is no server for `https` addresses, so the app connects to those
    /// directly.
    HttpsSkipsServer,
    /// The same for `http` addresses.
    HttpSkipsServer,
    /// Some addresses can't skip the server, so they use it too.
    BypassUnsupported,
}

impl ProxyProblem {
    /// Whether the app must not connect at all. It never uses another proxy in
    /// place of the user's, or none, because that would show the user's address
    /// where they don't want it.
    #[must_use]
    pub const fn prevents_connections(self) -> bool {
        match self {
            Self::PacUnsupported
            | Self::DirectUnsupported
            | Self::NoUsableServer
            | Self::NoHttpsServer => true,
            Self::HttpsSkipsServer | Self::HttpSkipsServer | Self::BypassUnsupported => false,
        }
    }
}

impl Proxy {
    /// What a web view on this platform can't do.
    #[must_use]
    pub fn problem(&self, platform: Platform) -> Option<ProxyProblem> {
        match (self, platform) {
            (Self::Missing, _) => Some(ProxyProblem::NoUsableServer),
            (Self::Direct, Platform::MacOs) => Some(ProxyProblem::DirectUnsupported),
            (Self::Pac(_), Platform::MacOs | Platform::Linux) => Some(ProxyProblem::PacUnsupported),
            (Self::Servers { rules, .. }, Platform::MacOs) if rules.https().is_none() => {
                Some(ProxyProblem::NoHttpsServer)
            }
            (Self::Servers { rules, .. }, _) if rules.https().is_none() => {
                Some(ProxyProblem::HttpsSkipsServer)
            }
            (Self::Servers { rules, .. }, Platform::Linux | Platform::Windows)
                if rules.http().is_none() =>
            {
                Some(ProxyProblem::HttpSkipsServer)
            }
            (Self::Servers { rules, .. }, Platform::MacOs) if rules.tauri_url().is_none() => {
                Some(ProxyProblem::NoUsableServer)
            }
            (Self::Servers { bypass, .. }, Platform::MacOs) if !bypass.is_empty() => {
                Some(ProxyProblem::BypassUnsupported)
            }
            (Self::Servers { bypass, .. }, Platform::Linux)
                if !bypass.for_webkitgtk().1.is_empty() =>
            {
                Some(ProxyProblem::BypassUnsupported)
            }
            _ => None,
        }
    }

    /// The command line that gives Chromium this configuration, or `None` for
    /// its default.
    #[must_use]
    pub fn chromium_arguments(&self) -> Option<String> {
        match self {
            Self::System | Self::Missing => None,
            Self::Direct => Some("--no-proxy-server".to_owned()),
            Self::Pac(url) => Some(format!("--proxy-pac-url={url}")),
            Self::Servers { rules, bypass } if bypass.is_empty() => {
                Some(format!("--proxy-server={rules}"))
            }
            Self::Servers { rules, bypass } => Some(format!(
                "--proxy-server={rules} --proxy-bypass-list={bypass}"
            )),
        }
    }

    /// Whether the user chose a server that no connection of a page may go
    /// around. WebRTC does that unless it is told not to.
    #[must_use]
    pub const fn is_from_user(&self) -> bool {
        matches!(self, Self::Pac(_) | Self::Servers { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn servers(rules: &str, bypass: &str) -> Proxy {
        Proxy::Servers {
            rules: rules.parse().unwrap(),
            bypass: bypass.parse().unwrap(),
        }
    }

    #[test]
    fn each_platform_supports_a_part_of_the_settings() {
        use ProxyProblem::{
            BypassUnsupported, DirectUnsupported, HttpSkipsServer, HttpsSkipsServer, NoHttpsServer,
            NoUsableServer, PacUnsupported,
        };

        let pac = Proxy::Pac("https://a.test/proxy.pac".parse().unwrap());
        for (proxy, macos, linux, windows) in [
            (Proxy::System, None, None, None),
            (Proxy::Direct, Some(DirectUnsupported), None, None),
            (pac, Some(PacUnsupported), Some(PacUnsupported), None),
            (
                Proxy::Missing,
                Some(NoUsableServer),
                Some(NoUsableServer),
                Some(NoUsableServer),
            ),
            (servers("a.test:3128", ""), None, None, None),
            (servers("socks5://a.test", ""), None, None, None),
            (
                servers("https=a.test:3128", ""),
                None,
                Some(HttpSkipsServer),
                Some(HttpSkipsServer),
            ),
            (servers("a.test", ""), Some(NoUsableServer), None, None),
            (servers("a.test:80", ""), Some(NoUsableServer), None, None),
            (
                servers("https://a.test:3128", ""),
                Some(NoUsableServer),
                None,
                None,
            ),
            (
                servers("socks4://a.test", ""),
                Some(NoUsableServer),
                None,
                None,
            ),
            (
                servers("socks=a.test:1080", ""),
                Some(NoUsableServer),
                None,
                None,
            ),
            (
                servers("http=a.test:3128", ""),
                Some(NoHttpsServer),
                Some(HttpsSkipsServer),
                Some(HttpsSkipsServer),
            ),
            (
                servers("a.test:3128", "*.b.test"),
                Some(BypassUnsupported),
                None,
                None,
            ),
            (
                servers("a.test:3128", "b.test"),
                Some(BypassUnsupported),
                Some(BypassUnsupported),
                None,
            ),
            (
                servers("a.test:3128", "<local>"),
                Some(BypassUnsupported),
                Some(BypassUnsupported),
                None,
            ),
        ] {
            assert_eq!(proxy.problem(Platform::MacOs), macos, "{proxy:?}");
            assert_eq!(proxy.problem(Platform::Linux), linux, "{proxy:?}");
            assert_eq!(proxy.problem(Platform::Windows), windows, "{proxy:?}");
        }
    }

    #[test]
    fn a_pac_file_cannot_add_an_argument() {
        for (text, expected) in [
            ("https://a.test/a b.pac", "https://a.test/a%20b.pac"),
            (
                "data:x --remote-debugging-port=9222 \"",
                "data:x%20--remote-debugging-port=9222%20%22",
            ),
        ] {
            assert_eq!(text.parse::<PacUrl>().unwrap().to_string(), expected);
        }
        for text in ["file:///C:/proxy.pac", "javascript:1", "proxy.pac"] {
            assert_eq!(text.parse::<PacUrl>(), Err(ProxyError::InvalidPacUrl));
        }
    }

    #[test]
    fn chromium_gets_the_configuration_as_arguments() {
        let pac = Proxy::Pac("https://a.test/proxy.pac".parse().unwrap());
        for (proxy, arguments) in [
            (Proxy::System, None),
            (Proxy::Direct, Some("--no-proxy-server")),
            (pac, Some("--proxy-pac-url=https://a.test/proxy.pac")),
            (Proxy::Missing, None),
            (
                servers("a.test:1", ""),
                Some("--proxy-server=http://a.test:1"),
            ),
            (
                servers("a.test:1", "b.test,c.test"),
                Some("--proxy-server=http://a.test:1 --proxy-bypass-list=b.test;c.test"),
            ),
        ] {
            assert_eq!(proxy.chromium_arguments().as_deref(), arguments);
        }
    }

    #[test]
    fn the_app_only_connects_if_nothing_gets_around_the_wanted_proxy() {
        for problem in [
            ProxyProblem::PacUnsupported,
            ProxyProblem::DirectUnsupported,
            ProxyProblem::NoUsableServer,
            ProxyProblem::NoHttpsServer,
        ] {
            assert!(problem.prevents_connections(), "{problem:?}");
        }
        // The settings say what these mean.
        for problem in [
            ProxyProblem::HttpsSkipsServer,
            ProxyProblem::HttpSkipsServer,
            ProxyProblem::BypassUnsupported,
        ] {
            assert!(!problem.prevents_connections(), "{problem:?}");
        }
    }

    #[test]
    fn webrtc_is_told_about_a_proxy_that_the_user_chose() {
        let pac = Proxy::Pac("https://a.test/proxy.pac".parse().unwrap());
        for (proxy, is_from_user) in [
            (pac, true),
            (servers("a.test:1", ""), true),
            (Proxy::System, false),
            (Proxy::Direct, false),
            (Proxy::Missing, false),
        ] {
            assert_eq!(proxy.is_from_user(), is_from_user, "{proxy:?}");
        }
    }
}
