use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use url::Url;

use crate::{
    ProxyError, ProxyServer,
    proxy_server::{ServerKind, saved_as_string},
};

/// Which proxy server is for which addresses, in the syntax of Chromium.
///
/// That is one server for everything, or `http=` and `https=` with a server
/// for each kind of address, separated by `;`. A list of servers to try in
/// turn is not supported, because only Chromium can do that.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TS)]
#[serde(try_from = "String", into = "String")]
#[ts(export, type = "string")]
pub struct ProxyRules {
    http: Option<ProxyServer>,
    https: Option<ProxyServer>,
    others: Option<ProxyServer>,
}

impl ProxyRules {
    /// The server for `http` addresses. Without one, the app connects directly.
    #[must_use]
    pub fn http(&self) -> Option<&ProxyServer> {
        self.http.as_ref().or(self.others.as_ref())
    }

    /// The server for `https` addresses.
    #[must_use]
    pub fn https(&self) -> Option<&ProxyServer> {
        self.https.as_ref().or(self.others.as_ref())
    }

    /// The one server for Tauri, or `None` if it doesn't support what is
    /// needed. Organizations have `https` addresses, so this is the one for
    /// those. It is then also used for `http`.
    #[must_use]
    pub fn tauri_url(&self) -> Option<Url> {
        self.https()?.tauri_url()
    }

    /// The server for addresses that have no server of their own.
    #[must_use]
    pub const fn others(&self) -> Option<&ProxyServer> {
        self.others.as_ref()
    }
}

impl FromStr for ProxyRules {
    type Err = ProxyError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut rules = Self {
            http: None,
            https: None,
            others: None,
        };
        let parts: Vec<&str> = text
            .split(';')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .collect();
        if parts.is_empty() || text.contains(',') {
            return Err(ProxyError::UnsupportedRules);
        }
        if let [server] = *parts
            && !server.contains('=')
        {
            rules.others = Some(ProxyServer::parse(server, ServerKind::Http)?);
            return Ok(rules);
        }
        for part in parts {
            let (scheme, server) = part.split_once('=').ok_or(ProxyError::UnsupportedRules)?;
            let (rule, kind) = match scheme.trim() {
                "http" => (&mut rules.http, ServerKind::Http),
                "https" => (&mut rules.https, ServerKind::Http),
                "socks" => (&mut rules.others, ServerKind::Socks4),
                // No web view loads these any more.
                "ftp" => continue,
                _ => return Err(ProxyError::UnsupportedRules),
            };
            *rule = Some(ProxyServer::parse(server.trim(), kind)?);
        }
        if rules.http().is_none() && rules.https().is_none() {
            return Err(ProxyError::UnsupportedRules);
        }
        Ok(rules)
    }
}

impl fmt::Display for ProxyRules {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let (None, None, Some(server)) = (&self.http, &self.https, &self.others) {
            return server.fmt(formatter);
        }
        let rules: Vec<String> = [
            ("http", &self.http),
            ("https", &self.https),
            ("socks", &self.others),
        ]
        .into_iter()
        .filter_map(|(scheme, server)| Some(format!("{scheme}={}", server.as_ref()?)))
        .collect();
        formatter.write_str(&rules.join(";"))
    }
}

saved_as_string!(ProxyRules);

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(text: &str) -> ProxyRules {
        text.parse().unwrap()
    }

    #[test]
    fn one_server_is_for_everything() {
        let rules = rules(" proxy.test:3128 ");

        assert_eq!(rules.to_string(), "http://proxy.test:3128");
        assert_eq!(rules.http(), rules.others());
        assert_eq!(rules.https(), rules.others());
    }

    #[test]
    fn each_scheme_can_have_its_own_server() {
        let some = rules("http=a.test:1; ftp=b.test:2");
        assert_eq!(some.to_string(), "http=http://a.test:1");
        assert_eq!(some.https(), None);

        let all = rules("https=a.test:1;socks=b.test");
        assert_eq!(
            all.to_string(),
            "https=http://a.test:1;socks=socks4://b.test:1080"
        );
        assert_eq!(all.http(), all.others());
        assert_eq!(rules(&all.to_string()), all);
    }

    #[test]
    fn other_rules_are_refused() {
        for (text, error) in [
            ("", ProxyError::UnsupportedRules),
            ("a.test:1,direct://", ProxyError::UnsupportedRules),
            ("a.test:1;http=b.test:2", ProxyError::UnsupportedRules),
            ("gopher=a.test:1", ProxyError::UnsupportedRules),
            ("ftp=a.test:1", ProxyError::UnsupportedRules),
            ("http=", ProxyError::InvalidServer),
        ] {
            assert_eq!(text.parse::<ProxyRules>(), Err(error), "{text}");
        }
    }
}
