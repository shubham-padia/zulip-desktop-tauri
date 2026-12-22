use serde::Serialize;
use serde_json::{Map, Value, json};
use ts_rs::TS;

use crate::{
    ProxyMode, ServerUrl, Settings,
    settings::{ELECTRON_NAMES, read_electron_settings},
};

/// What a system administrator set for everyone who uses this computer.
///
/// The file is the one that zulip-desktop reads, with the names it uses. Like
/// there, it can set every setting.
/// See <https://github.com/zulip/zulip-desktop/blob/main/docs/Enterprise.md>.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EnterpriseConfig {
    /// Organizations that are added for the user and that can't be removed.
    pub preset_organizations: Vec<ServerUrl>,
    /// Values that replace the user's own, by the name of the setting.
    values: Map<String, Value>,
    /// Problems to log, since only the administrator can fix them. They don't
    /// repeat the values, because the address of a proxy can have a password.
    pub problems: Vec<String>,
}

/// The settings that apply, and which of them the user can't change.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct EffectiveSettings {
    pub settings: Settings,
    #[ts(type = "Array<keyof Settings>")]
    pub locked: Vec<&'static str>,
}

impl EnterpriseConfig {
    #[must_use]
    pub fn from_json(json: &Value) -> Self {
        let mut config = Self::default();
        let Some(fields) = json.as_object() else {
            config
                .problems
                .push("the file does not contain a JSON object".to_owned());
            return config;
        };

        let mut fields = fields.clone();
        read_electron_settings(&mut fields);
        for (name, value) in &fields {
            if name == "presetOrganizations" {
                config.read_preset_organizations(value);
            } else if let Some((_, name)) = ELECTRON_NAMES.iter().find(|(old, _)| old == name) {
                config.set(name, value);
            } else {
                config.problems.push(format!("{name} is not supported"));
            }
        }
        config.complete_proxy();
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
        let locked = Settings::NAMES
            .iter()
            .copied()
            .filter(|name| self.values.contains_key(*name))
            .collect();
        EffectiveSettings { settings, locked }
    }

    fn read_preset_organizations(&mut self, value: &Value) {
        let Some(addresses) = value.as_array() else {
            self.problems
                .push("presetOrganizations is not a list".to_owned());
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
                    self.problems
                        .push(format!("presetOrganizations: item {index} is not text"));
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

    fn set(&mut self, name: &'static str, value: &Value) {
        let values = Map::from_iter([(name.to_owned(), value.clone())]);
        let is_valid = Settings::default().apply(&values).is_empty();
        if !is_valid {
            self.problems
                .push(format!("the value of {name} is not valid"));
        }
        // `Settings::apply` makes sure that nothing takes the place of a proxy
        // that can't be read.
        if is_valid || ["proxy_mode", "proxy_pac_url", "proxy_rules"].contains(&name) {
            self.values.extend(values);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{Proxy, ProxyBypass};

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
            effective.settings.proxy(),
            Proxy::Servers {
                rules: "proxy.test:3128".parse().unwrap(),
                bypass: ProxyBypass::default(),
            }
        );
    }

    #[test]
    fn nothing_replaces_a_proxy_of_the_administrator_that_cannot_be_read() {
        let config = EnterpriseConfig::from_json(
            &json!({"useManualProxy": true, "proxyRules": "http://iago:secret@a.test:3128"}),
        );

        let effective = config.apply(Settings {
            proxy_rules: Some("users.test:3128".parse().unwrap()),
            ..Settings::default()
        });

        // The log doesn't get the password.
        assert_eq!(config.problems, ["the value of proxy_rules is not valid"]);
        assert_eq!(effective.settings.proxy(), Proxy::Missing);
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
    fn mistakes_are_reported_and_the_rest_is_used() {
        let config = EnterpriseConfig::from_json(&json!({
            "presetOrganizations": ["chat.zulip.org", "chat.zulip.org", "ftp://a.test", 7],
            "autoUpdate": "no",
            "trayColor": "green",
        }));

        assert_eq!(config.preset_organizations, [url("chat.zulip.org")]);
        assert_eq!(config.apply(Settings::default()).locked, [] as [&str; 0]);
        assert_eq!(
            config.problems,
            [
                "the value of update_automatically is not valid",
                "presetOrganizations: item 2: the address must start with http:// or https://",
                "presetOrganizations: item 3 is not text",
                "trayColor is not supported",
            ]
        );
    }

    #[test]
    fn a_file_that_is_not_an_object_sets_nothing() {
        for json in [json!([]), json!(null), json!("https://chat.zulip.org")] {
            let config = EnterpriseConfig::from_json(&json);
            assert_eq!(config.preset_organizations, []);
            assert_eq!(config.problems.len(), 1);
        }
    }
}
