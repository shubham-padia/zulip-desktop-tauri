use std::{fmt, net::IpAddr, str::FromStr};

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use url::{Host, Url};

use crate::{ProxyError, proxy_server::saved_as_string};

/// Hosts such as `localhost` skip the proxy server, unless this is there.
const NOT_LOOPBACK: &str = "<-loopback>";
/// Every host without a dot in its name.
const LOCAL: &str = "<local>";

/// The addresses that skip the proxy server, in the syntax of Chromium, such
/// as `*.example.com;10.0.0.0/8;<local>`.
///
/// See <https://chromium.googlesource.com/chromium/src/+/HEAD/net/docs/proxy.md#Bypass-rules>.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, TS)]
#[serde(try_from = "String", into = "String")]
#[ts(export, type = "string")]
pub struct ProxyBypass(Vec<String>);

impl ProxyBypass {
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether an address skips the proxy server.
    #[must_use]
    pub fn contains(&self, url: &Url) -> bool {
        (is_loopback(url) && !self.0.iter().any(|entry| entry == NOT_LOOPBACK))
            || self.0.iter().any(|entry| matches(entry, url))
    }

    /// The entries that `WebKitGTK` can follow, and then the rest.
    ///
    /// There, the name of a host also stands for its subdomains. They would go
    /// around the proxy server, so such a name is not for `WebKitGTK`. It also
    /// skips the proxy for `a.test` if the entry is `*.a.test`. This is allowed,
    /// because someone who trusts all subdomains trusts the domain too.
    #[must_use]
    pub fn for_webkitgtk(&self) -> (Vec<&str>, Vec<&str>) {
        self.0
            .iter()
            .map(String::as_str)
            .partition(|entry| is_for_webkitgtk(entry))
    }
}

fn is_for_webkitgtk(entry: &str) -> bool {
    let subdomains = entry
        .strip_prefix("*.")
        .or_else(|| entry.strip_prefix('.'))
        .filter(|domain| !domain.contains(['*', '<', '/']));
    let host = without_brackets(entry.split_once('/').map_or(entry, |(network, _)| network));
    let host = without_brackets(split_port(host).0);
    // Here, the subdomains of `localhost` are this computer too.
    subdomains.is_some() || host == "localhost" || host.parse::<IpAddr>().is_ok()
}

/// Whether the address is on this computer, or of a network without a server
/// that gives out addresses.
fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(name)) => name == "localhost" || name.ends_with(".localhost"),
        Some(Host::Ipv4(address)) => address.is_loopback() || address.is_link_local(),
        Some(Host::Ipv6(address)) => address.is_loopback() || address.is_unicast_link_local(),
        None => false,
    }
}

fn matches(entry: &str, url: &Url) -> bool {
    let address = match url.host() {
        Some(Host::Domain(name)) if entry == LOCAL => return !name.contains('.'),
        Some(Host::Domain(_)) => None,
        Some(Host::Ipv4(address)) => Some(IpAddr::V4(address)),
        Some(Host::Ipv6(address)) => Some(IpAddr::V6(address)),
        None => return false,
    };
    let entry = match entry.split_once("://") {
        Some((scheme, _)) if !scheme.eq_ignore_ascii_case(url.scheme()) => return false,
        Some((_, entry)) => entry,
        None => entry,
    };
    if let Some((network, length)) = entry.split_once('/') {
        let network = without_brackets(network).parse().ok();
        return match (address, network, length.parse().ok()) {
            (Some(address), Some(network), Some(length)) => is_in(address, network, length),
            _ => false,
        };
    }

    let (host, port) = split_port(entry);
    if port.is_some_and(|port| Some(port) != url.port_or_known_default()) {
        return false;
    }
    if let Ok(host) = without_brackets(host).parse::<IpAddr>() {
        return address == Some(host);
    }
    let pattern = host.to_ascii_lowercase();
    let pattern = if pattern.starts_with('.') {
        format!("*{pattern}")
    } else {
        pattern
    };
    matches_pattern(&pattern, url.host_str().unwrap_or_default())
}

fn without_brackets(host: &str) -> &str {
    host.trim_start_matches('[').trim_end_matches(']')
}

/// An IPv6 address without brackets has no port.
fn split_port(entry: &str) -> (&str, Option<u16>) {
    if entry.parse::<IpAddr>().is_err()
        && let Some((host, port)) = entry.rsplit_once(':')
        && let Ok(port) = port.parse()
    {
        (host, Some(port))
    } else {
        (entry, None)
    }
}

/// Whether the first `length` bits of the two addresses are the same.
fn is_in(address: IpAddr, network: IpAddr, length: u32) -> bool {
    let (difference, size) = match (address, network) {
        (IpAddr::V4(address), IpAddr::V4(network)) => {
            (u128::from(address.to_bits() ^ network.to_bits()), 32)
        }
        (IpAddr::V6(address), IpAddr::V6(network)) => (address.to_bits() ^ network.to_bits(), 128),
        _ => return false,
    };
    length <= size && difference.checked_shr(size - length).unwrap_or(0) == 0
}

/// In a pattern, `*` stands for any text.
fn matches_pattern(pattern: &str, text: &str) -> bool {
    let Some((start, mut rest_of_pattern)) = pattern.split_once('*') else {
        return pattern == text;
    };
    let Some(mut rest) = text.strip_prefix(start) else {
        return false;
    };
    while let Some((part, next)) = rest_of_pattern.split_once('*') {
        let Some(index) = rest.find(part) else {
            return false;
        };
        rest = &rest[index + part.len()..];
        rest_of_pattern = next;
    }
    rest.ends_with(rest_of_pattern)
}

impl FromStr for ProxyBypass {
    type Err = ProxyError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        // These become a part of a command line.
        if text.contains(['"', '\\']) {
            return Err(ProxyError::InvalidBypass);
        }
        Ok(Self(
            text.split(|character: char| character.is_whitespace() || ",;".contains(character))
                .filter(|entry| !entry.is_empty())
                .map(str::to_owned)
                .collect(),
        ))
    }
}

impl fmt::Display for ProxyBypass {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0.join(";"))
    }
}

saved_as_string!(ProxyBypass);

#[cfg(test)]
mod tests {
    use super::*;

    fn skips(bypass: &str, url: &str) -> bool {
        bypass
            .parse::<ProxyBypass>()
            .unwrap()
            .contains(&url.parse().unwrap())
    }

    #[test]
    fn the_addresses_are_read_from_any_list() {
        let bypass: ProxyBypass = "xn--a.test, *.b.test;10.0.0.0/8 <local>;c*.test"
            .parse()
            .unwrap();

        assert_eq!(
            bypass.to_string(),
            "xn--a.test;*.b.test;10.0.0.0/8;<local>;c*.test"
        );
        assert_eq!(
            bypass.for_webkitgtk(),
            (
                vec!["*.b.test", "10.0.0.0/8"],
                vec!["xn--a.test", "<local>", "c*.test"]
            )
        );
        assert!("a.test\" --other".parse::<ProxyBypass>().is_err());
    }

    #[test]
    fn webkitgtk_gets_no_entry_that_would_skip_the_proxy_for_other_hosts() {
        let entries = [
            (".a.test", true),
            ("*.a.test:8080", true),
            ("localhost:9991", true),
            ("10.1.2.3:80", true),
            ("[fd12::1]:80", true),
            ("fd00::/8", true),
            ("a.test", false),
            ("a.test:8080", false),
            ("https://10.1.2.3", false),
            ("*", false),
            ("*.a*.test", false),
        ];
        for (entry, expected) in entries {
            assert_eq!(is_for_webkitgtk(entry), expected, "{entry}");
        }
    }

    #[test]
    fn the_addresses_mean_the_same_as_in_chromium() {
        for (bypass, url) in [
            ("a.test", "https://a.test"),
            ("A.test", "https://a.test"),
            ("other.test;a.test", "https://a.test"),
            ("*.a.test", "https://b.a.test"),
            (".a.test", "https://b.a.test"),
            ("a*.te*", "https://a.b.test"),
            ("*", "https://a.test"),
            ("a.test:8080", "https://a.test:8080"),
            ("a.test:443", "https://a.test"),
            ("https://a.test", "https://a.test"),
            ("<local>", "http://intranet"),
            ("10.1.*", "http://10.1.2.3"),
            ("10.1.2.3", "http://10.1.2.3"),
            ("10.0.0.0/8", "http://10.1.2.3"),
            ("0.0.0.0/0", "http://10.1.2.3"),
            ("fd00::/8", "http://[fd12::1]"),
            ("[fd12::1]:80", "http://[fd12::1]"),
            ("fd12::1", "http://[fd12::1]"),
        ] {
            assert!(skips(bypass, url), "{bypass} {url}");
        }
        for (bypass, url) in [
            ("", "https://a.test"),
            ("a.test", "https://b.a.test"),
            ("a.test", "https://ba.test"),
            ("*.a.test", "https://a.test"),
            ("a*b.test", "https://ab.testing"),
            ("a*b*b.test", "https://ab.test"),
            ("a.test:8080", "https://a.test"),
            ("http://a.test", "https://a.test"),
            ("<local>", "https://a.test"),
            ("<local>", "http://10.1.2.3"),
            ("10.0.0.0/8", "http://11.1.2.3"),
            ("10.0.0.0/8", "https://10.test"),
            ("10.0.0.0/33", "http://10.0.0.0"),
            ("fd00::/8", "http://10.1.2.3"),
        ] {
            assert!(!skips(bypass, url), "{bypass} {url}");
        }
    }

    #[test]
    fn this_computer_skips_the_proxy_unless_the_user_says_otherwise() {
        for url in [
            "http://localhost:9991",
            "http://zulip.localhost",
            "http://127.0.0.1:9991",
            "http://[::1]",
            "http://169.254.1.1",
        ] {
            assert!(skips("", url), "{url}");
            assert!(!skips("<-loopback>", url), "{url}");
        }
    }
}
