use serde::{Deserialize, Serialize};
use thiserror::Error;
use ts_rs::TS;
use url::Url;

use crate::ServerUrl;

/// Zulip allows 40 characters. The app saves names and shows them, so a server
/// must not choose how long they are.
const LONGEST_TEXT: usize = 100;

/// What a server says about an organization, from `GET /api/v1/server_settings`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct ServerInfo {
    /// The canonical address, which can differ from the one that was asked.
    pub url: ServerUrl,
    pub name: String,
    pub icon_url: Option<Url>,
    pub zulip_version: Option<String>,
    pub zulip_feature_level: u32,
}

#[derive(Debug, Error)]
pub enum ServerInfoError {
    #[error("the response is not from a Zulip server: {0}")]
    NotZulip(#[from] serde_json::Error),
    /// The root of a server that hosts several organizations, each of which
    /// has its own address.
    #[error("the server has no organization at this address")]
    NoOrganization,
}

#[derive(Deserialize)]
struct Response {
    // Every version of Zulip sends this, so it tells Zulip from other servers.
    #[expect(dead_code, reason = "only its presence matters")]
    authentication_methods: serde_json::Value,
    #[serde(alias = "realm_uri")]
    realm_url: Option<ServerUrl>,
    realm_name: Option<String>,
    realm_icon: Option<String>,
    zulip_version: Option<String>,
    // Missing before Zulip Server 3.0.
    #[serde(default)]
    zulip_feature_level: u32,
}

impl ServerInfo {
    /// Stands in for an organization until its server can be asked.
    #[must_use]
    pub fn not_yet_known(url: ServerUrl) -> Self {
        Self {
            name: read_name("", &url),
            url,
            icon_url: None,
            zulip_version: None,
            zulip_feature_level: 0,
        }
    }

    /// Reads the body of a response.
    ///
    /// # Errors
    ///
    /// Returns an error if the body doesn't describe a Zulip organization.
    pub fn from_json(body: &[u8]) -> Result<Self, ServerInfoError> {
        // Servers send `realm_uri` beside `realm_url`, which serde would refuse
        // as a duplicate field.
        let mut json: serde_json::Value = serde_json::from_slice(body)?;
        if let Some(fields) = json.as_object_mut()
            && fields.contains_key("realm_url")
        {
            fields.remove("realm_uri");
        }

        let response: Response = serde_json::from_value(json)?;
        let (Some(url), Some(name)) = (response.realm_url, response.realm_name) else {
            return Err(ServerInfoError::NoOrganization);
        };
        let icon_url = response.realm_icon.and_then(|icon| url.icon_url(&icon));
        Ok(Self {
            name: read_name(&name, &url),
            url,
            icon_url,
            zulip_version: response.zulip_version.as_deref().and_then(read_text),
            zulip_feature_level: response.zulip_feature_level,
        })
    }
}

/// Reads the name of an organization from a server or an import. Without one,
/// the organization gets the name of its server.
pub(crate) fn read_name(name: &str, url: &ServerUrl) -> String {
    read_text(name).unwrap_or_else(|| url.as_url().host_str().unwrap_or_default().to_owned())
}

/// Makes a text that a server or an import gives safe to show on one line, or returns `None`
/// if there is nothing to see in it.
pub(crate) fn read_text(text: &str) -> Option<String> {
    let text = text.replace(changes_other_text, "");
    let text: String = text.trim().chars().take(LONGEST_TEXT).collect();
    (!text.chars().all(is_invisible)).then_some(text)
}

/// Whether a character can move or reverse the text after it.
fn changes_other_text(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}

/// Whether a character shows nothing by itself. Some have a use between others,
/// such as in Persian words and in emoji, so names keep them.
fn is_invisible(character: char) -> bool {
    character.is_whitespace()
        || matches!(
            character,
            '\u{ad}'
                | '\u{34f}'
                | '\u{61c}'
                | '\u{115f}'
                | '\u{1160}'
                | '\u{180b}'..='\u{180f}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2060}'..='\u{206f}'
                | '\u{2800}'
                | '\u{3164}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{e0000}'..='\u{e0fff}'
        )
}

/// Marks where a name starts and ends in a sentence, so that a name in Arabic,
/// for example, doesn't change the order of the words around it.
#[must_use]
pub fn isolate(name: &str) -> String {
    format!("\u{2068}{name}\u{2069}")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(json: &serde_json::Value) -> Result<ServerInfo, ServerInfoError> {
        ServerInfo::from_json(json.to_string().as_bytes())
    }

    #[test]
    fn it_reads_a_current_server() {
        let info = read(&json!({
            "result": "success",
            "authentication_methods": {"password": true},
            "realm_name": "Zulip Community",
            "realm_url": "https://chat.zulip.org",
            "realm_uri": "https://chat.zulip.org",
            "realm_icon": "/user_avatars/2/realm/icon.png?version=3",
            "zulip_version": "12.0",
            "zulip_feature_level": 450,
        }))
        .unwrap();

        assert_eq!(info.url.to_string(), "https://chat.zulip.org");
        assert_eq!(info.name, "Zulip Community");
        assert_eq!(
            info.icon_url.as_ref().unwrap().as_str(),
            "https://chat.zulip.org/user_avatars/2/realm/icon.png?version=3"
        );
        assert_eq!(info.zulip_version.as_deref(), Some("12.0"));
        assert_eq!(info.zulip_feature_level, 450);
    }

    #[test]
    fn a_server_cannot_send_very_long_values() {
        let info = read(&json!({
            "authentication_methods": {},
            "realm_name": "é".repeat(5000),
            "realm_url": "https://zulip.example.com",
            "realm_icon": format!("/{}.png", "a".repeat(5000)),
            "zulip_version": "1".repeat(5000),
        }))
        .unwrap();

        assert_eq!(info.name, "é".repeat(LONGEST_TEXT));
        assert_eq!(info.icon_url, None);
        assert_eq!(info.zulip_version.unwrap().len(), LONGEST_TEXT);
    }

    #[test]
    fn it_reads_an_old_server() {
        let info = read(&json!({
            "authentication_methods": {},
            "realm_name": "Old",
            "realm_uri": "https://old.example.com",
            "realm_icon": "https://secure.gravatar.com/avatar/1?d=identicon",
        }))
        .unwrap();

        assert_eq!(info.url.to_string(), "https://old.example.com");
        assert_eq!(
            info.icon_url.as_ref().unwrap().host_str(),
            Some("secure.gravatar.com")
        );
        assert_eq!(info.zulip_version, None);
        assert_eq!(info.zulip_feature_level, 0);
    }

    #[test]
    fn an_icon_that_is_not_on_the_web_is_ignored() {
        for icon in ["file:///etc/passwd", ""] {
            let info = read(&json!({
                "authentication_methods": {},
                "realm_name": "Zulip",
                "realm_url": "https://zulip.example.com",
                "realm_icon": icon,
            }))
            .unwrap();

            assert_eq!(info.icon_url, None, "{icon:?}");
        }
    }

    #[test]
    fn a_name_can_be_shown_in_a_sentence() {
        for (name, expected) in [
            ("  Zulip\n", "Zulip"),
            ("\u{202e}pilu\u{2069}Z", "piluZ"),
            ("زوليب", "زوليب"),
            ("", "zulip.example.com"),
            (" \u{202e} ", "zulip.example.com"),
            ("Zulip\u{2028}Two\u{2029}", "ZulipTwo"),
            ("\u{200b}", "zulip.example.com"),
            ("\u{3164} \u{feff}", "zulip.example.com"),
            // Persian needs an invisible character in this word, and the emoji
            // consists of three that it joins.
            ("می\u{200c}خواهم", "می\u{200c}خواهم"),
            ("👩\u{200d}👩\u{200d}👧", "👩\u{200d}👩\u{200d}👧"),
        ] {
            let info = read(&json!({
                "authentication_methods": {},
                "realm_name": name,
                "realm_url": "https://zulip.example.com",
            }))
            .unwrap();

            assert_eq!(info.name, expected, "{name:?}");
        }
    }

    #[test]
    fn a_version_can_be_shown_in_a_sentence() {
        for (version, expected) in [
            ("3.4\u{202e}\n", Some("3.4")),
            ("\u{200b}", None),
            ("", None),
        ] {
            let info = read(&json!({
                "authentication_methods": {},
                "realm_name": "Zulip",
                "realm_url": "https://zulip.example.com",
                "zulip_version": version,
            }))
            .unwrap();

            assert_eq!(info.zulip_version.as_deref(), expected, "{version:?}");
        }
    }

    #[test]
    fn the_root_of_a_server_with_several_organizations_is_refused() {
        let result = read(&json!({
            "authentication_methods": {},
            "zulip_version": "12.0",
            "zulip_feature_level": 450,
        }));

        assert!(matches!(result, Err(ServerInfoError::NoOrganization)));
    }

    #[test]
    fn other_servers_are_refused() {
        for body in [
            "",
            "<!doctype html>",
            "[]",
            "{}",
            r#"{"realm_name": "Not Zulip"}"#,
        ] {
            let result = ServerInfo::from_json(body.as_bytes());
            assert!(
                matches!(result, Err(ServerInfoError::NotZulip(_))),
                "{body}"
            );
        }
    }

    #[test]
    fn a_name_keeps_its_direction_to_itself() {
        assert_eq!(isolate("זוליפ"), "\u{2068}זוליפ\u{2069}");
    }
}
