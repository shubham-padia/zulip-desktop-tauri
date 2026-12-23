use serde::Serialize;
use serde_json::{Map, Value, json};
use ts_rs::TS;

use crate::{
    Proxy, ProxyMode, ServerUrl, Settings,
    settings::{ELECTRON_NAMES, ELECTRON_PROXY_MODE, read_electron_settings},
};

/// What a system administrator set for everyone who uses this computer.
///
/// The file is the one that zulip-desktop reads, with the names it uses. Like
/// there, it can set every setting. Only the theme has no name in it, because
/// zulip-desktop has no themes.
/// See `docs/managed-installations.md`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EnterpriseConfig {
    /// Organizations that are added for the user and that can't be removed.
    pub preset_organizations: Vec<ServerUrl>,
    /// Values that replace the user's own, by the name of the setting.
    values: Map<String, Value>,
    /// Problems to log, since only the administrator can fix them. They don't
    /// repeat the values, because the address of a proxy can have a password.
    pub problems: Vec<String>,
    /// Whether the administrator has to repair the file. Until then, the app
    /// doesn't connect and doesn't update itself. The file could choose a proxy
    /// or turn updates off, in the part that can't be read.
    pub is_unusable: bool,
    /// Whether the administrator wants a proxy, but doesn't say which one.
    lacks_proxy_address: bool,
}

/// The settings that apply, and which of them the user can't change.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct EffectiveSettings {
    pub settings: Settings,
    #[ts(type = "Array<keyof Settings>")]
    pub locked: Vec<&'static str>,
    #[serde(skip)]
    may_lack_proxy_address: bool,
}

impl EffectiveSettings {
    /// What the proxy settings mean together. If the administrator leaves the
    /// address of the proxy to the user, there is no proxy until they set it.
    #[must_use]
    pub fn proxy(&self) -> Proxy {
        match self.settings.proxy() {
            Proxy::Missing if self.may_lack_proxy_address => Settings::default().proxy(),
            proxy => proxy,
        }
    }
}

impl EnterpriseConfig {
    /// What applies if the file is there, but can't be read.
    #[must_use]
    pub fn unusable(problem: String) -> Self {
        let mut config = Self::default();
        config.refuse(problem);
        config.stop_connections();
        config
    }

    #[must_use]
    pub fn from_json(json: &Value) -> Self {
        let mut config = Self::default();
        let Some(fields) = json.as_object() else {
            return Self::unusable("the file does not contain a JSON object".to_owned());
        };

        let mut fields = fields.clone();
        let wants_proxy = fields.get("useManualProxy") == Some(&json!(true))
            && fields.get("useSystemProxy") != Some(&json!(true));
        read_electron_settings(&mut fields);
        config.lacks_proxy_address =
            wants_proxy && fields.get(ELECTRON_PROXY_MODE) == Some(&json!(ProxyMode::default()));
        // Then it doesn't matter if the app can't use the servers.
        let ignores_servers = [ProxyMode::System, ProxyMode::Direct]
            .iter()
            .any(|mode| fields.get(ELECTRON_PROXY_MODE) == Some(&json!(mode)));
        for (name, value) in &fields {
            if name == "presetOrganizations" {
                config.read_preset_organizations(value);
            } else if let Some((old, name)) = ELECTRON_NAMES.iter().find(|(old, _)| old == name) {
                if config.set(name, value) {
                    continue;
                }
                let problem = format!("the value of {old} is not valid");
                if ignores_servers && name.starts_with("proxy_") {
                    config.problems.push(problem);
                } else {
                    config.refuse(problem);
                }
            } else {
                config.problems.push(format!("{name} is not supported"));
            }
        }
        config.complete_proxy();
        if config.is_unusable {
            config.stop_connections();
        }
        config
    }

    #[must_use]
    pub fn is_preset(&self, url: &ServerUrl) -> bool {
        self.preset_organizations.contains(url)
    }

    /// Puts the administrator's values over the user's.
    #[must_use]
    pub fn apply(&self, mut settings: Settings) -> EffectiveSettings {
        settings.apply(&self.values);
        let may_lack_proxy_address = self.lacks_proxy_address && !self.is_unusable;
        if may_lack_proxy_address {
            // The user sees the fields for the address then.
            settings.proxy_mode = ProxyMode::Manual;
        }
        let locked = Settings::NAMES
            .iter()
            .copied()
            .filter(|name| self.values.contains_key(*name))
            .collect();
        EffectiveSettings {
            settings,
            locked,
            may_lack_proxy_address,
        }
    }

    fn read_preset_organizations(&mut self, value: &Value) {
        let Some(addresses) = value.as_array() else {
            self.refuse("presetOrganizations is not a list".to_owned());
            return;
        };
        for (index, address) in addresses.iter().enumerate() {
            // The name of a server in the company's network can look like that of
            // an organization in Zulip Cloud.
            match address.as_str().map(ServerUrl::from_address) {
                Some(Ok(url)) if self.is_preset(&url) => {}
                Some(Ok(url)) => self.preset_organizations.push(url),
                Some(Err(error)) => {
                    self.problems
                        .push(format!("presetOrganizations: item {index}: {error}"));
                }
                None => {
                    self.refuse(format!("presetOrganizations: item {index} is not text"));
                }
            }
        }
    }

    /// Keeps the user's own servers from being mixed with the administrator's.
    fn complete_proxy(&mut self) {
        if self.values.get("proxy_mode") != Some(&json!(ProxyMode::Manual)) {
            return;
        }
        for (name, nothing) in [
            ("proxy_pac_url", Value::Null),
            ("proxy_rules", Value::Null),
            ("proxy_bypass", json!("")),
        ] {
            self.values.entry(name).or_insert(nothing);
        }
    }

    /// Returns whether the value is valid. If not, this does nothing.
    fn set(&mut self, name: &'static str, value: &Value) -> bool {
        let values = Map::from_iter([(name.to_owned(), value.clone())]);
        let is_valid = Settings::default().apply(&values).is_empty();
        if is_valid {
            self.values.extend(values);
        }
        is_valid
    }

    fn refuse(&mut self, problem: String) {
        self.is_unusable = true;
        self.problems.push(problem);
    }

    fn stop_connections(&mut self) {
        for (name, value) in [
            // This has no server, so it can't be used.
            ("proxy_mode", json!(ProxyMode::Manual)),
            ("proxy_pac_url", Value::Null),
            ("proxy_rules", Value::Null),
            ("proxy_bypass", json!("")),
            ("update_automatically", json!(false)),
        ] {
            self.values.insert(name.to_owned(), value);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::ProxyBypass;

    fn url(address: &str) -> ServerUrl {
        ServerUrl::from_user_input(address).unwrap()
    }

    #[test]
    fn it_reads_the_documented_example() {
        let config = EnterpriseConfig::from_json(&json!({
            "presetOrganizations": ["https://chat.zulip.org"],
            "autoUpdate": false,
        }));

        assert_eq!(config.preset_organizations, [url("https://chat.zulip.org")]);
        assert_eq!(config.problems, [] as [String; 0]);

        let effective = config.apply(Settings::default());
        assert!(!effective.settings.update_automatically);
        assert_eq!(effective.locked, ["update_automatically"]);
    }

    #[test]
    fn an_administrator_can_set_any_setting() {
        let config = EnterpriseConfig::from_json(&json!({"silent": true, "trayIcon": false}));

        let effective = config.apply(Settings::default());

        assert!(effective.settings.mute_sounds);
        assert!(!effective.settings.show_tray_icon);
        assert_eq!(effective.locked, ["mute_sounds", "show_tray_icon"]);
    }

    #[test]
    fn an_administrator_can_set_the_proxy() {
        let config = EnterpriseConfig::from_json(
            &json!({"useManualProxy": true, "proxyRules": "proxy.test:3128"}),
        );

        // The user's own PAC file would replace the rules.
        let users_settings = Settings {
            proxy_pac_url: Some("https://a.test/proxy.pac".parse().unwrap()),
            ..Settings::default()
        };
        let effective = config.apply(users_settings);

        assert_eq!(
            effective.locked,
            ["proxy_mode", "proxy_pac_url", "proxy_rules", "proxy_bypass"]
        );
        assert_eq!(
            effective.proxy(),
            Proxy::Servers {
                rules: "proxy.test:3128".parse().unwrap(),
                bypass: ProxyBypass::default(),
            }
        );
    }

    #[test]
    fn only_a_manual_proxy_can_lack_its_address() {
        for (json, expected) in [
            (json!({"useManualProxy": true}), true),
            (
                json!({"useManualProxy": true, "useSystemProxy": true}),
                false,
            ),
            (
                json!({"useManualProxy": true, "proxyRules": "a.test:1"}),
                false,
            ),
            (
                json!({"useManualProxy": false, "useSystemProxy": false}),
                false,
            ),
            (json!({}), false),
        ] {
            let effective = EnterpriseConfig::from_json(&json).apply(Settings::default());
            assert_eq!(effective.may_lack_proxy_address, expected, "{json}");
        }
    }

    #[test]
    fn nothing_replaces_a_proxy_of_the_administrator_that_cannot_be_read() {
        let config = EnterpriseConfig::from_json(
            &json!({"useManualProxy": true, "proxyRules": "http://iago:secret@a.test:3128"}),
        );
        assert!(config.is_unusable);

        let effective = config.apply(Settings {
            proxy_rules: Some("users.test:3128".parse().unwrap()),
            ..Settings::default()
        });

        // The log doesn't get the password.
        assert_eq!(config.problems, ["the value of proxyRules is not valid"]);
        assert_eq!(effective.proxy(), Proxy::Missing);
    }

    #[test]
    fn a_manual_proxy_without_an_address_is_no_proxy() {
        for fields in [
            json!({"useManualProxy": true}),
            json!({"useManualProxy": true, "proxyPAC": "", "proxyRules": " "}),
        ] {
            let config = EnterpriseConfig::from_json(&fields);

            assert!(!config.is_unusable, "{fields}");
            let effective = config.apply(Settings::default());
            assert_eq!(effective.proxy(), Settings::default().proxy());
        }
    }

    #[test]
    fn an_administrator_can_leave_the_address_of_the_proxy_to_the_user() {
        let users_settings = Settings {
            proxy_rules: Some("users.test:3128".parse().unwrap()),
            ..Settings::default()
        };
        let users_proxy = Settings {
            proxy_mode: ProxyMode::Manual,
            ..users_settings.clone()
        }
        .proxy();
        for (fields, expected) in [
            (json!({"useManualProxy": true}), users_proxy),
            (
                json!({"useManualProxy": true, "proxyRules": ""}),
                Settings::default().proxy(),
            ),
            (
                json!({"useManualProxy": true, "presetOrganizations": 1}),
                Proxy::Missing,
            ),
        ] {
            let effective = EnterpriseConfig::from_json(&fields).apply(users_settings.clone());

            assert_eq!(effective.proxy(), expected, "{fields}");
            assert_eq!(effective.settings.proxy_mode, ProxyMode::Manual);
            assert!(effective.locked.contains(&"proxy_mode"));
        }
    }

    #[test]
    fn servers_that_are_not_used_do_not_have_to_be_valid() {
        let without_proxy = Settings::default().proxy();
        for (switch, is_on, expected) in [
            ("useSystemProxy", true, Proxy::System),
            ("useManualProxy", false, without_proxy),
        ] {
            let config = EnterpriseConfig::from_json(
                &json!({switch: is_on, "proxyRules": "http://iago:secret@a.test:3128"}),
            );

            assert!(!config.is_unusable, "{switch}");
            assert_eq!(config.problems, ["the value of proxyRules is not valid"]);
            assert_eq!(config.apply(Settings::default()).proxy(), expected);
        }
    }

    #[test]
    fn only_the_same_organization_is_preset() {
        let config =
            EnterpriseConfig::from_json(&json!({"presetOrganizations": ["zulip.example.com"]}));

        assert!(config.is_preset(&url("https://zulip.example.com/")));
        assert!(!config.is_preset(&url("https://not-zulip.example.com")));
        assert!(!config.is_preset(&url("http://zulip.example.com")));
    }

    #[test]
    fn a_short_name_is_not_an_organization_in_zulip_cloud() {
        let config = EnterpriseConfig::from_json(
            &json!({"presetOrganizations": ["zulip", "localhost:9991", "http://chat"]}),
        );

        assert_eq!(
            config.preset_organizations,
            ["https://zulip", "http://localhost:9991", "http://chat"].map(url)
        );
    }

    #[test]
    fn nothing_is_locked_without_a_config() {
        let settings = Settings {
            mute_sounds: true,
            ..Settings::default()
        };

        let effective = EnterpriseConfig::default().apply(settings.clone());

        assert_eq!(effective.settings, settings);
        assert_eq!(effective.locked, [] as [&str; 0]);
    }

    #[test]
    fn small_mistakes_are_reported_and_the_rest_is_used() {
        let config = EnterpriseConfig::from_json(&json!({
            "presetOrganizations": ["chat.zulip.org", "chat.zulip.org", "ftp://a.test"],
            "silent": true,
            "trayColor": "green",
        }));

        assert!(!config.is_unusable);
        assert_eq!(config.preset_organizations, [url("chat.zulip.org")]);
        assert_eq!(config.apply(Settings::default()).locked, ["mute_sounds"]);
        assert_eq!(
            config.problems,
            [
                "presetOrganizations: item 2: the address must start with http:// or https://",
                "trayColor is not supported",
            ]
        );
    }

    #[test]
    fn with_a_wrong_value_the_app_does_not_connect_or_update() {
        let users_settings = Settings {
            proxy_mode: ProxyMode::Direct,
            ..Settings::default()
        };
        for (name, value) in [
            ("useManualProxy", json!("true")),
            ("useSystemProxy", json!(1)),
            ("proxyRules", json!(["proxy.test:3128"])),
            ("autoUpdate", json!("false")),
            ("silent", json!(null)),
            ("presetOrganizations", json!("chat.zulip.org")),
            ("presetOrganizations", json!([7])),
        ] {
            let mut json = json!({"showSidebar": false, "proxyRules": "proxy.test:3128"});
            assert!(!EnterpriseConfig::from_json(&json).is_unusable);
            json[name] = value;

            let config = EnterpriseConfig::from_json(&json);

            assert!(config.is_unusable, "{json}");
            assert_eq!(config.problems.len(), 1, "{json}");
            let effective = config.apply(users_settings.clone());
            assert_eq!(effective.proxy(), Proxy::Missing, "{json}");
            assert!(!effective.settings.update_automatically, "{json}");
            // The rest still counts.
            assert!(!effective.settings.show_sidebar, "{json}");
        }
    }

    #[test]
    fn without_a_readable_file_the_app_does_not_connect_or_update() {
        let users_settings = Settings {
            proxy_mode: ProxyMode::Direct,
            proxy_rules: Some("users.test:3128".parse().unwrap()),
            update_automatically: true,
            ..Settings::default()
        };
        for json in [json!([]), json!(null), json!("https://chat.zulip.org")] {
            let config = EnterpriseConfig::from_json(&json);
            assert!(config.is_unusable);
            assert_eq!(config.preset_organizations, []);
            assert_eq!(config.problems.len(), 1);

            let effective = config.apply(users_settings.clone());
            assert_eq!(effective.proxy(), Proxy::Missing);
            assert!(!effective.settings.update_automatically);
        }
    }
}
