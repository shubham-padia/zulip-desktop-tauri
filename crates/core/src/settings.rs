use std::path::PathBuf;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use ts_rs::TS;

use crate::{PacUrl, Proxy, ProxyBypass, ProxyMode, ProxyRules};

/// Defines the settings once: each one's name, type and default.
macro_rules! settings {
    ($($(#[$attribute:meta])* $name:ident: $type:ty = $default:expr,)*) => {
        /// What the user chose in the app's settings.
        #[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TS)]
        #[ts(export)]
        pub struct Settings {
            $($(#[$attribute])* pub $name: $type,)*
        }

        impl Default for Settings {
            fn default() -> Self {
                Self { $($name: $default,)* }
            }
        }

        impl Settings {
            /// The name of every setting, as saved.
            pub const NAMES: &[&str] = &[$(stringify!($name)),*];

            /// Replaces the settings that are present in `values`. Returns the
            /// names of those whose value was not valid.
            ///
            /// One bad value must not cost the user their other settings, so
            /// each is read on its own.
            pub fn apply(&mut self, values: &Map<String, Value>) -> Vec<&'static str> {
                let mut invalid = Vec::new();
                $(read(values, stringify!($name), &mut self.$name, &mut invalid);)*
                self.forget_unclear_proxy(&invalid);
                invalid
            }
        }
    };
}

/// zulip-desktop's names for the settings that it has too, and their names
/// here.
pub(crate) const ELECTRON_NAMES: [(&str, &str); 23] = [
    ("appLanguage", "language"),
    ("autoHideMenubar", "hide_menu_bar"),
    ("autoUpdate", "update_automatically"),
    ("badgeOption", "show_unread_badge"),
    ("betaUpdate", "install_beta_updates"),
    ("customCSS", "custom_css_file"),
    ("dnd", "do_not_disturb"),
    ("downloadsPath", "downloads_folder"),
    ("enableSpellchecker", "check_spelling"),
    ("flashTaskbarOnMessage", "flash_taskbar"),
    ("promptDownload", "ask_where_to_save"),
    ("proxyBypass", "proxy_bypass"),
    (ELECTRON_PROXY_MODE, "proxy_mode"),
    ("proxyPAC", "proxy_pac_url"),
    ("proxyRules", "proxy_rules"),
    ("quitOnClose", "quit_on_close"),
    ("showNotification", "show_notifications"),
    ("showSidebar", "show_sidebar"),
    ("silent", "mute_sounds"),
    ("spellcheckerLanguages", "spelling_languages"),
    ("startAtLogin", "start_at_login"),
    ("startMinimized", "start_minimized"),
    ("trayIcon", "show_tray_icon"),
];

/// This one is not a name of zulip-desktop. See `read_electron_proxy`.
pub(crate) const ELECTRON_PROXY_MODE: &str = "proxyMode";

/// Changes zulip-desktop's settings to fit ours, but keeps its names.
pub(crate) fn read_electron_settings(values: &mut Map<String, Value>) {
    read_electron_proxy(values);
    if let Some(file) = values.get_mut("customCSS")
        && (file == &json!(false) || file == &json!(""))
    {
        *file = Value::Null;
    }
    if let Some(Value::String(language)) = values.get_mut("appLanguage") {
        *language = match language.as_str() {
            "no" => "nb".to_owned(),
            other => other.replace('_', "-"),
        };
    }
}

/// Turns zulip-desktop's settings for a proxy into ours.
///
/// It has two switches in place of our mode, and saves an empty text for what
/// the user left out. Spaces mean the same. Without a server, it doesn't matter
/// that the second switch is on.
fn read_electron_proxy(values: &mut Map<String, Value>) {
    let [uses_system, is_manual] =
        ["useSystemProxy", "useManualProxy"].map(|name| values.remove(name));
    for name in ["proxyPAC", "proxyRules"] {
        let text = values.get(name).and_then(Value::as_str);
        if text.is_some_and(|text| text.trim().is_empty()) {
            values.insert(name.to_owned(), Value::Null);
        }
    }
    let has_server = ["proxyPAC", "proxyRules"]
        .iter()
        .any(|name| values.get(*name).is_some_and(|value| !value.is_null()));
    let switches = [&uses_system, &is_manual];
    if switches.iter().all(|switch| switch.is_none()) {
        return;
    }
    let is_on = Some(Value::Bool(true));
    let mode = if switches
        .iter()
        .any(|switch| switch.as_ref().is_some_and(|value| !value.is_boolean()))
    {
        // No mode is valid here, because it isn't clear what the user wants.
        Value::Null
    } else if uses_system == is_on {
        json!(ProxyMode::System)
    } else if has_server && is_manual == is_on {
        json!(ProxyMode::Manual)
    } else {
        json!(ProxyMode::default())
    };
    values.insert(ELECTRON_PROXY_MODE.to_owned(), mode);
}

/// The colors of the app's own page. Each organization has a setting of its own.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Theme {
    /// The theme of the system.
    #[default]
    Automatic,
    Light,
    Dark,
}

settings! {
    /// Show notifications for new messages.
    show_notifications: bool = true,
    /// Mute the sounds of every organization.
    mute_sounds: bool = false,
    /// Hide notifications and mute sounds until this is turned off, whatever
    /// the settings above say.
    do_not_disturb: bool = false,
    /// Show the number of unread messages on the app's icon.
    show_unread_badge: bool = true,
    /// Flash the button in the taskbar for new messages. Only on Windows.
    flash_taskbar: bool = true,
    show_tray_icon: bool = true,
    show_sidebar: bool = true,
    /// Only on Linux and Windows.
    hide_menu_bar: bool = false,
    start_at_login: bool = false,
    start_minimized: bool = false,
    quit_on_close: bool = false,
    update_automatically: bool = true,
    install_beta_updates: bool = false,
    /// A CSS file that changes how the pages of organizations look.
    custom_css_file: Option<PathBuf> = None,
    /// Mark words that are not spelled correctly.
    check_spelling: bool = true,
    /// The languages of those words, such as "pt-BR". `None` is the system's
    /// languages. Only on Linux: the other systems have a setting themselves.
    spelling_languages: Option<Vec<String>> = None,
    /// Ask where to save each download.
    ask_where_to_save: bool = false,
    /// `None` is the system's folder for downloads.
    downloads_folder: Option<PathBuf> = None,
    theme: Theme = Theme::Automatic,
    /// How the app connects to servers. A change to this or to the next three
    /// takes effect when the app starts again.
    proxy_mode: ProxyMode = ProxyMode::default(),
    /// The address of a PAC file, which replaces the rules. macOS and Linux
    /// support this only in the system's settings.
    proxy_pac_url: Option<PacUrl> = None,
    /// The proxy servers.
    proxy_rules: Option<ProxyRules> = None,
    /// The addresses that skip the proxy servers. Not on macOS.
    proxy_bypass: ProxyBypass = ProxyBypass::default(),
    /// `None` is the system's language.
    language: Option<String> = None,
}

/// The settings as they are in the file.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct SavedSettings {
    #[serde(flatten)]
    pub settings: Settings,
    /// The settings of a newer version. They stay in the file, for a user who
    /// goes back to that version.
    #[serde(flatten)]
    unknown: Map<String, Value>,
}

impl SavedSettings {
    pub(crate) const FILE_NAME: &str = "settings.json";
    /// The last settings that the app saved, in case the file is damaged.
    pub(crate) const COPY_NAME: &str = "settings.copy.json";

    /// Reads saved settings. Also returns a description of each part that was
    /// not valid.
    #[must_use]
    pub fn from_json(json: &Value) -> (Self, Vec<String>) {
        let Some(values) = json.as_object() else {
            let problem = "the settings are not a JSON object".to_owned();
            return (Self::default(), vec![problem]);
        };
        let mut settings = Settings::default();
        let problems = settings
            .apply(values)
            .iter()
            .map(|name| format!("the setting {name} is not valid"))
            .collect();
        let mut unknown = values.clone();
        unknown.retain(|name, _| !Settings::NAMES.contains(&name.as_str()));
        (Self { settings, unknown }, problems)
    }
}

impl Settings {
    /// The settings without the addresses for a proxy. Those can name computers
    /// in the network of a company.
    #[must_use]
    pub fn without_proxy(&self) -> Value {
        let mut values = json!(self);
        for name in ["proxy_pac_url", "proxy_rules", "proxy_bypass"] {
            values[name] = json!("(removed)");
        }
        values
    }

    /// The settings that differ from their default.
    pub(crate) fn changed_names(&self) -> Vec<&'static str> {
        let [values, defaults] = [self, &Self::default()].map(|settings| json!(settings));
        Self::NAMES
            .iter()
            .copied()
            .filter(|name| values[name] != defaults[name])
            .collect()
    }

    /// Leaves `Proxy::Missing` if what the user chose can't be read. Any other
    /// proxy, or none, would send their address where they don't want it.
    fn forget_unclear_proxy(&mut self, invalid: &[&str]) {
        let is_unclear = |name| invalid.contains(&name);
        let uses_servers = self.proxy_mode == ProxyMode::Manual;
        if is_unclear("proxy_mode")
            || uses_servers && (is_unclear("proxy_pac_url") || is_unclear("proxy_rules"))
        {
            self.proxy_mode = ProxyMode::Manual;
            self.proxy_pac_url = None;
            self.proxy_rules = None;
        }
    }

    #[must_use]
    pub fn proxy(&self) -> Proxy {
        match (self.proxy_mode, &self.proxy_pac_url, &self.proxy_rules) {
            (ProxyMode::Direct, ..) => Proxy::Direct,
            (ProxyMode::Manual, Some(url), _) => Proxy::Pac(url.clone()),
            (ProxyMode::Manual, None, Some(rules)) => Proxy::Servers {
                rules: rules.clone(),
                bypass: self.proxy_bypass.clone(),
            },
            (ProxyMode::Manual, None, None) => Proxy::Missing,
            (ProxyMode::System, ..) => Proxy::System,
        }
    }

    #[must_use]
    pub const fn may_notify(&self) -> bool {
        self.show_notifications && !self.do_not_disturb
    }

    #[must_use]
    pub const fn may_flash_taskbar(&self) -> bool {
        self.flash_taskbar && !self.do_not_disturb
    }

    #[must_use]
    pub const fn is_muted(&self) -> bool {
        self.mute_sounds || self.do_not_disturb
    }
}

fn read<T: DeserializeOwned>(
    values: &Map<String, Value>,
    name: &'static str,
    setting: &mut T,
    invalid: &mut Vec<&'static str>,
) {
    if let Some(value) = values.get(name) {
        match T::deserialize(value) {
            Ok(value) => *setting = value,
            Err(_) => invalid.push(name),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn apply(values: &Value) -> (Settings, Vec<&'static str>) {
        let mut settings = Settings::default();
        let invalid = settings.apply(values.as_object().unwrap());
        (settings, invalid)
    }

    #[test]
    fn settings_that_are_not_saved_keep_their_default() {
        let (settings, invalid) = apply(&json!({"mute_sounds": true}));

        assert_eq!(
            settings,
            Settings {
                mute_sounds: true,
                ..Settings::default()
            }
        );
        assert_eq!(invalid, [] as [&str; 0]);
    }

    #[test]
    fn an_invalid_value_does_not_affect_the_others() {
        let (settings, invalid) = apply(&json!({
            "mute_sounds": "yes",
            "quit_on_close": true,
            "a_setting_from_a_newer_version": 7,
        }));

        assert_eq!(
            settings,
            Settings {
                quit_on_close: true,
                ..Settings::default()
            }
        );
        assert_eq!(invalid, ["mute_sounds"]);
    }

    #[test]
    fn problems_in_a_file_are_described() {
        for (json, problem) in [
            (json!([]), "the settings are not a JSON object"),
            (
                json!({"mute_sounds": 1}),
                "the setting mute_sounds is not valid",
            ),
        ] {
            assert_eq!(
                SavedSettings::from_json(&json),
                (SavedSettings::default(), vec![problem.to_owned()])
            );
        }
    }

    #[test]
    fn the_settings_of_a_newer_version_are_saved_again() {
        let json = json!({"mute_sounds": true, "a_setting_from_a_newer_version": 7});

        let (saved, problems) = SavedSettings::from_json(&json);

        assert_eq!(problems, [] as [String; 0]);
        let saved = serde_json::to_value(&saved).unwrap();
        assert_eq!(saved["mute_sounds"], json!(true));
        assert_eq!(saved["a_setting_from_a_newer_version"], json!(7));
    }

    #[test]
    fn the_addresses_for_a_proxy_can_be_left_out() {
        let settings = Settings {
            proxy_rules: Some("proxy.test:3128".parse().unwrap()),
            proxy_bypass: "*.test".parse().unwrap(),
            proxy_pac_url: Some("https://proxy.test/pac".parse().unwrap()),
            ..Settings::default()
        };

        let values = settings.without_proxy();

        assert!(!values.to_string().contains(".test"), "{values}");
        assert_eq!(values["proxy_mode"], json!(ProxyMode::default()));
    }

    #[test]
    fn every_setting_is_read_back_as_it_was_saved() {
        let settings = Settings {
            show_notifications: false,
            downloads_folder: Some("/home/iago/zulip".into()),
            proxy_mode: ProxyMode::Manual,
            proxy_rules: Some("socks5://proxy.test:1080".parse().unwrap()),
            proxy_bypass: "*.test".parse().unwrap(),
            language: Some("hr".to_owned()),
            ..Settings::default()
        };
        let saved = serde_json::to_value(&settings).unwrap();

        assert_eq!(apply(&saved), (settings, vec![]));
        assert_eq!(saved.as_object().unwrap().len(), Settings::NAMES.len());
    }

    #[test]
    fn every_setting_of_zulip_desktop_has_a_name_here() {
        for (_, name) in ELECTRON_NAMES {
            assert!(Settings::NAMES.contains(&name), "{name}");
        }
    }

    #[test]
    fn the_guide_for_administrators_has_every_setting() {
        const GUIDE: &str = include_str!("../../../docs/managed-installations.md");
        let names = ELECTRON_NAMES.map(|(name, _)| name);
        for name in names.iter().chain(&["useManualProxy", "useSystemProxy"]) {
            let is_in_guide = GUIDE.contains(&format!("`{name}`"));
            assert_eq!(is_in_guide, *name != ELECTRON_PROXY_MODE, "{name}");
        }
    }

    #[test]
    fn the_proxy_settings_of_zulip_desktop_are_understood() {
        let without_proxy = if cfg!(target_os = "macos") {
            "system"
        } else {
            "direct"
        };
        for (values, expected) in [
            (
                json!({"useSystemProxy": false, "useManualProxy": true, "proxyRules": "a.test:1", "proxyPAC": ""}),
                json!({"proxyMode": "manual", "proxyRules": "a.test:1", "proxyPAC": null}),
            ),
            (
                json!({"useSystemProxy": true, "useManualProxy": true, "proxyRules": "a.test:1"}),
                json!({"proxyMode": "system", "proxyRules": "a.test:1"}),
            ),
            (
                json!({"useManualProxy": true, "proxyRules": ""}),
                json!({"proxyMode": without_proxy, "proxyRules": null}),
            ),
            (
                json!({"useSystemProxy": false, "useManualProxy": false}),
                json!({"proxyMode": without_proxy}),
            ),
            (
                json!({"useSystemProxy": false, "useManualProxy": "true"}),
                json!({"proxyMode": null}),
            ),
            (json!({"silent": true}), json!({"silent": true})),
        ] {
            let mut values = values.as_object().unwrap().clone();
            read_electron_proxy(&mut values);
            assert_eq!(Value::Object(values), expected);
        }
    }

    #[test]
    fn a_pac_file_replaces_the_proxy_rules() {
        let mut settings = Settings {
            proxy_mode: ProxyMode::Manual,
            ..Settings::default()
        };
        assert_eq!(settings.proxy(), Proxy::Missing);

        let rules: ProxyRules = "proxy.test:3128".parse().unwrap();
        settings.proxy_rules = Some(rules.clone());
        let bypass = ProxyBypass::default();
        assert_eq!(settings.proxy(), Proxy::Servers { rules, bypass });

        let url: PacUrl = "https://a.test/proxy.pac".parse().unwrap();
        settings.proxy_pac_url = Some(url.clone());
        assert_eq!(settings.proxy(), Proxy::Pac(url));

        settings.proxy_mode = ProxyMode::System;
        assert_eq!(settings.proxy(), Proxy::System);
    }

    #[test]
    fn a_proxy_that_cannot_be_read_is_never_replaced_by_another() {
        for values in [
            json!({"proxy_mode": "manual", "proxy_rules": "http://iago:secret@a.test:1"}),
            json!({"proxy_mode": "manual", "proxy_pac_url": "file:///a.pac", "proxy_rules": "a.test:1"}),
            json!({"proxy_mode": "unknown", "proxy_rules": "a.test:1"}),
        ] {
            assert_eq!(apply(&values).0.proxy(), Proxy::Missing, "{values}");
        }

        let values = json!({"proxy_mode": "system", "proxy_rules": "a.test:1,direct://"});
        assert_eq!(apply(&values).0.proxy(), Proxy::System);
    }

    #[test]
    fn do_not_disturb_overrides_the_other_settings_without_changing_them() {
        let mut settings = Settings::default();
        assert!(settings.may_notify());
        assert!(settings.may_flash_taskbar());
        assert!(!settings.is_muted());

        settings.do_not_disturb = true;
        assert!(!settings.may_notify());
        assert!(!settings.may_flash_taskbar());
        assert!(settings.is_muted());

        settings.do_not_disturb = false;
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn each_way_to_get_attention_can_be_turned_off_alone() {
        let muted = Settings {
            mute_sounds: true,
            ..Settings::default()
        };
        assert!(muted.may_notify());
        assert!(muted.is_muted());

        let hidden = Settings {
            show_notifications: false,
            ..Settings::default()
        };
        assert!(!hidden.may_notify());
        assert!(!hidden.is_muted());

        let still = Settings {
            flash_taskbar: false,
            ..Settings::default()
        };
        assert!(!still.may_flash_taskbar());
    }
}
