use std::fmt;

use thiserror::Error;
use url::Url;

#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum ProxyError {
    #[error("the proxy server is not valid")]
    InvalidServer,
    #[error("the kind of proxy server is not supported")]
    UnsupportedKind,
    #[error("a proxy server with a username or password is not supported")]
    HasCredentials,
    #[error("the proxy rules are not supported")]
    UnsupportedRules,
    #[error("an address that skips the proxy is not valid")]
    InvalidBypass,
    #[error("the address of the PAC file is not valid")]
    InvalidPacUrl,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ServerKind {
    Http,
    Https,
    Socks4,
    Socks5,
}

impl ServerKind {
    const fn name(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
            Self::Socks4 => "socks4",
            Self::Socks5 => "socks5",
        }
    }

    const fn default_port(self) -> u16 {
        match self {
            Self::Http => 80,
            Self::Https => 443,
            Self::Socks4 | Self::Socks5 => 1080,
        }
    }
}

/// A proxy server, such as `http://proxy.example.com:3128`.
///
/// This is not a `Url`, because that drops the port when it is the usual one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProxyServer {
    kind: ServerKind,
    host: String,
    port: u16,
}

impl ProxyServer {
    pub(crate) fn parse(text: &str, default_kind: ServerKind) -> Result<Self, ProxyError> {
        let (kind, address) = match text.split_once("://") {
            None => (default_kind, text),
            Some(("http", address)) => (ServerKind::Http, address),
            Some(("https", address)) => (ServerKind::Https, address),
            Some(("socks4", address)) => (ServerKind::Socks4, address),
            Some(("socks" | "socks5", address)) => (ServerKind::Socks5, address),
            Some(_) => return Err(ProxyError::UnsupportedKind),
        };
        let address = address.strip_suffix('/').unwrap_or(address);
        if address.contains('@') {
            return Err(ProxyError::HasCredentials);
        }
        // For `http`, unlike `socks5`, `Url` checks the host as browsers do.
        let url =
            Url::parse(&format!("http://{address}")).map_err(|_| ProxyError::InvalidServer)?;
        if url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
            return Err(ProxyError::InvalidServer);
        }
        let host = url.host_str().ok_or(ProxyError::InvalidServer)?;
        if host.contains(['=', ';', ',', '"']) {
            return Err(ProxyError::InvalidServer);
        }
        let port = match url.port() {
            Some(port) => port,
            None if address.ends_with(":80") => 80,
            None => kind.default_port(),
        };
        Ok(Self {
            kind,
            host: host.to_owned(),
            port,
        })
    }

    /// The address for Tauri, which supports two kinds of servers, and no HTTP
    /// server at port 80.
    pub(crate) fn tauri_url(&self) -> Option<Url> {
        let is_supported = match self.kind {
            ServerKind::Http => self.port != ServerKind::Http.default_port(),
            ServerKind::Socks5 => true,
            ServerKind::Https | ServerKind::Socks4 => false,
        };
        is_supported.then(|| self.to_string().parse().ok())?
    }

    /// The address for reqwest. The server also looks up names, as it does for
    /// the web views.
    pub(crate) fn reqwest_url(&self) -> String {
        let name = match self.kind {
            ServerKind::Http => "http",
            ServerKind::Https => "https",
            ServerKind::Socks4 => "socks4a",
            ServerKind::Socks5 => "socks5h",
        };
        format!("{name}://{}:{}", self.host, self.port)
    }
}

impl fmt::Display for ProxyServer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { kind, host, port } = self;
        write!(formatter, "{}://{host}:{port}", kind.name())
    }
}

/// Saves a type as the text that it is read from.
macro_rules! saved_as_string {
    ($name:ident) => {
        impl TryFrom<String> for $name {
            type Error = ProxyError;

            fn try_from(text: String) -> Result<Self, Self::Error> {
                text.parse()
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> Self {
                value.to_string()
            }
        }
    };
}

pub(crate) use saved_as_string;

#[cfg(test)]
mod tests {
    use super::*;

    fn server(text: &str) -> Result<ProxyServer, ProxyError> {
        ProxyServer::parse(text, ServerKind::Http)
    }

    #[test]
    fn a_server_always_has_a_kind_and_a_port() {
        for (text, expected) in [
            ("proxy.test:3128", "http://proxy.test:3128"),
            ("http://proxy.test", "http://proxy.test:80"),
            ("proxy.test:80", "http://proxy.test:80"),
            ("https://proxy.test", "https://proxy.test:443"),
            ("https://proxy.test:80", "https://proxy.test:80"),
            ("socks5://10.0.0.1/", "socks5://10.0.0.1:1080"),
            ("http://[::1]:8080", "http://[::1]:8080"),
        ] {
            assert_eq!(server(text).unwrap().to_string(), expected);
        }
    }

    #[test]
    fn other_servers_are_refused() {
        for (text, error) in [
            ("", ProxyError::InvalidServer),
            ("quic://a.test:1", ProxyError::UnsupportedKind),
            ("http://iago:secret@a.test:1", ProxyError::HasCredentials),
            ("http://a.test:1/proxy.pac", ProxyError::InvalidServer),
            ("a.test:1?proxy.pac", ProxyError::InvalidServer),
            ("a.test:1#proxy.pac", ProxyError::InvalidServer),
            ("a.test:1 --other-argument", ProxyError::InvalidServer),
            ("a=b.test:1", ProxyError::InvalidServer),
        ] {
            assert_eq!(server(text), Err(error), "{text}");
        }
    }

    #[test]
    fn tauri_gets_only_what_it_supports() {
        for (text, url) in [
            ("http://a.test:3128", Some("http://a.test:3128/")),
            ("socks5://a.test:1080", Some("socks5://a.test:1080")),
            ("http://a.test:80", None),
            ("http://a.test", None),
            ("https://a.test:3128", None),
            ("socks4://a.test:1080", None),
        ] {
            let server_url = server(text).unwrap().tauri_url();
            assert_eq!(server_url.as_ref().map(Url::as_str), url, "{text}");
        }
    }

    #[test]
    fn the_server_looks_up_the_names_of_other_servers() {
        for (text, url) in [
            ("http://a.test", "http://a.test:80"),
            ("https://a.test", "https://a.test:443"),
            ("socks4://a.test", "socks4a://a.test:1080"),
            ("socks5://a.test", "socks5h://a.test:1080"),
        ] {
            assert_eq!(server(text).unwrap().reqwest_url(), url);
        }
    }
}
