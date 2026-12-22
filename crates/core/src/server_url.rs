use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use ts_rs::TS;
use url::{Host, Origin, Url};

/// The app saves this and sends it to its own page, so a server must not
/// choose how long it is.
const LONGEST_ICON_URL: usize = 2000;

const ZULIP_CLOUD_DOMAIN: &str = "zulipchat.com";

/// The address of a Zulip organization, such as `https://chat.zulip.org`.
///
/// Zulip serves each organization from the root of its own host. So this holds
/// only a scheme, a host and a port, and two addresses of one organization are
/// always equal.
///
/// The host has no characters with a meaning in a pattern, because the app
/// gives permissions to a pattern that it makes from the address.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, TS)]
#[serde(try_from = "String", into = "String")]
#[ts(export, type = "string")]
pub struct ServerUrl(Url);

#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum ServerUrlError {
    #[error("the address is not a valid URL")]
    Invalid,
    #[error("the address must start with http:// or https://")]
    UnsupportedScheme,
    #[error("the address must not contain a username or password")]
    HasCredentials,
}

impl ServerUrl {
    /// Reads an address that a person typed, where the scheme is optional.
    /// An organization in Zulip Cloud needs only its name, such as `rust-lang`.
    ///
    /// # Errors
    ///
    /// Returns an error if the text can't be the address of a server.
    pub fn from_user_input(input: &str) -> Result<Self, ServerUrlError> {
        let input = input.trim();
        if is_subdomain(input) && !is_localhost(input) {
            format!("https://{input}.{ZULIP_CLOUD_DOMAIN}").parse()
        } else {
            Self::from_address(input)
        }
    }

    /// Reads an address where only the scheme is optional. A name such as
    /// `zulip` is a server in the user's own network.
    ///
    /// # Errors
    ///
    /// Returns an error if the text can't be the address of a server.
    pub fn from_address(address: &str) -> Result<Self, ServerUrlError> {
        let address = address.trim();
        if let Some((scheme, rest)) = split_mistyped_scheme(address) {
            format!("{scheme}://{rest}").parse()
        } else if address.contains("://") {
            address.parse()
        } else if is_localhost(address) {
            format!("http://{address}").parse()
        } else {
            format!("https://{address}").parse()
        }
    }

    #[must_use]
    pub const fn as_url(&self) -> &Url {
        &self.0
    }

    #[must_use]
    pub fn origin(&self) -> Origin {
        self.0.origin()
    }

    /// Whether a page or link belongs to this organization.
    #[must_use]
    pub fn contains(&self, url: &Url) -> bool {
        self.origin() == url.origin()
    }

    /// Reads the address of an icon, which is a path on some servers and a
    /// whole URL on others. An empty one would lead to the front page.
    #[must_use]
    pub fn icon_url(&self, icon: &str) -> Option<Url> {
        if icon.is_empty() || icon.len() > LONGEST_ICON_URL {
            return None;
        }
        let url = self.0.join(icon).ok()?;
        matches!(url.scheme(), "http" | "https").then_some(url)
    }
}

/// Finds an address such as `https//chat.zulip.org`, which would lead to a
/// server with the name "https".
fn split_mistyped_scheme(input: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = input.split_once('/')?;
    let scheme = scheme.strip_suffix(':').unwrap_or(scheme);
    let is_known = ["http", "https"]
        .iter()
        .any(|known| scheme.eq_ignore_ascii_case(known));
    is_known.then(|| (scheme, rest.trim_start_matches('/')))
}

/// Development servers don't have a certificate.
fn is_localhost(input: &str) -> bool {
    let host = input.split(['/', ':']).next().unwrap_or_default();
    host.eq_ignore_ascii_case("localhost")
}

/// A URL can also have a host such as `*` or `a(b`, which no server has.
fn has_ordinary_host(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(domain)) => domain
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_')),
        Some(Host::Ipv4(_) | Host::Ipv6(_)) => true,
        None => false,
    }
}

/// Whether this is only a name, and not the address of a host.
fn is_subdomain(input: &str) -> bool {
    !input.is_empty()
        && input
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-')
}

impl std::str::FromStr for ServerUrl {
    type Err = ServerUrlError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut url = Url::parse(text).map_err(|_| ServerUrlError::Invalid)?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(ServerUrlError::UnsupportedScheme);
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(ServerUrlError::HasCredentials);
        }
        if !has_ordinary_host(&url) {
            return Err(ServerUrlError::Invalid);
        }
        url.set_path("");
        url.set_query(None);
        url.set_fragment(None);
        Ok(Self(url))
    }
}

impl TryFrom<String> for ServerUrl {
    type Error = ServerUrlError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<ServerUrl> for String {
    fn from(url: ServerUrl) -> Self {
        url.to_string()
    }
}

impl fmt::Display for ServerUrl {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0.origin().ascii_serialization())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(input: &str) -> String {
        ServerUrl::from_user_input(input).unwrap().to_string()
    }

    #[test]
    fn the_scheme_is_optional_when_typed() {
        assert_eq!(typed("chat.zulip.org"), "https://chat.zulip.org");
        assert_eq!(typed("  chat.zulip.org  "), "https://chat.zulip.org");
        assert_eq!(
            typed("zulip.example.com:8443"),
            "https://zulip.example.com:8443"
        );
        assert_eq!(typed("http://zulip.internal"), "http://zulip.internal");
    }

    #[test]
    fn a_mistyped_scheme_is_understood() {
        assert_eq!(typed("https//chat.zulip.org"), "https://chat.zulip.org");
        assert_eq!(
            typed("https:/chat.zulip.org/login/"),
            "https://chat.zulip.org"
        );
        assert_eq!(typed("HTTP//zulip.example.com"), "http://zulip.example.com");
        assert_eq!(typed("https.example.com"), "https://https.example.com");
    }

    #[test]
    fn other_kinds_of_hosts_are_accepted() {
        for address in [
            "https://zulip_1.example.com",
            "https://192.0.2.1:8443",
            "http://[2001:db8::1]:9991",
            "https://xn--bcher-kva.example",
        ] {
            assert_eq!(typed(address), address);
        }
        assert_eq!(
            typed("https://bücher.example"),
            "https://xn--bcher-kva.example"
        );
    }

    #[test]
    fn a_name_is_an_organization_in_zulip_cloud() {
        assert_eq!(typed("rust-lang"), "https://rust-lang.zulipchat.com");
        assert_eq!(typed(" Lean4 "), "https://lean4.zulipchat.com");
        assert_eq!(typed("http://intranet"), "http://intranet");
        assert_eq!(typed("intranet:8443"), "https://intranet:8443");
    }

    #[test]
    fn localhost_defaults_to_http() {
        assert_eq!(typed("localhost:9991"), "http://localhost:9991");
        assert_eq!(typed("localhost"), "http://localhost");
        assert_eq!(
            typed("localhost.example.com"),
            "https://localhost.example.com"
        );
    }

    #[test]
    fn different_ways_to_write_an_address_are_equal() {
        let expected = ServerUrl::from_user_input("https://chat.zulip.org").unwrap();
        for input in [
            "https://chat.zulip.org/",
            "HTTPS://Chat.Zulip.org",
            "https://chat.zulip.org:443",
            "https://chat.zulip.org/login/?next=/#narrow/channel/16-desktop",
        ] {
            assert_eq!(
                ServerUrl::from_user_input(input).unwrap(),
                expected,
                "{input}"
            );
        }
    }

    #[test]
    fn addresses_that_cannot_be_a_server_are_refused() {
        for (input, error) in [
            ("", ServerUrlError::Invalid),
            ("   ", ServerUrlError::Invalid),
            ("https://", ServerUrlError::Invalid),
            ("not a host", ServerUrlError::Invalid),
            ("https://*", ServerUrlError::Invalid),
            ("https://*.example.com", ServerUrlError::Invalid),
            ("http://a(b.localhost:9991", ServerUrlError::Invalid),
            ("https://a{b.example.com", ServerUrlError::Invalid),
            ("file:///etc/passwd", ServerUrlError::UnsupportedScheme),
            ("ftp://zulip.example.com", ServerUrlError::UnsupportedScheme),
            (
                "https://iago:secret@zulip.example.com",
                ServerUrlError::HasCredentials,
            ),
        ] {
            assert_eq!(ServerUrl::from_user_input(input), Err(error), "{input}");
        }
    }

    #[test]
    fn only_urls_on_the_same_origin_belong_to_an_organization() {
        let server = ServerUrl::from_user_input("https://zulip.example.com").unwrap();
        let contains = |url: &str| server.contains(&Url::parse(url).unwrap());

        assert!(contains(
            "https://zulip.example.com/user_uploads/2/ab/file.png"
        ));
        assert!(!contains("http://zulip.example.com/"));
        assert!(!contains("https://zulip.example.com:8443/"));
        assert!(!contains("https://zulip.example.com.evil.test/"));
        assert!(!contains("https://evil.test/https://zulip.example.com"));
    }

    #[test]
    fn it_is_saved_as_text() {
        let server = ServerUrl::from_user_input("chat.zulip.org").unwrap();
        let json = serde_json::to_string(&server).unwrap();

        assert_eq!(json, r#""https://chat.zulip.org""#);
        assert_eq!(serde_json::from_str::<ServerUrl>(&json).unwrap(), server);
        assert!(serde_json::from_str::<ServerUrl>(r#""javascript:alert(1)""#).is_err());
    }
}
