use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use url::Url;

use crate::{ProxyBypass, ProxyError, ProxyRules, proxy_server::saved_as_string};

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

impl Proxy {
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let servers = Proxy::Servers {
            rules: "a.test:1".parse().unwrap(),
            bypass: "b.test,c.test".parse().unwrap(),
        };
        let pac = Proxy::Pac("https://a.test/proxy.pac".parse().unwrap());
        for (proxy, arguments) in [
            (Proxy::System, None),
            (Proxy::Direct, Some("--no-proxy-server")),
            (pac, Some("--proxy-pac-url=https://a.test/proxy.pac")),
            (
                servers,
                Some("--proxy-server=http://a.test:1 --proxy-bypass-list=b.test;c.test"),
            ),
        ] {
            assert_eq!(proxy.chromium_arguments().as_deref(), arguments);
        }
    }
}
