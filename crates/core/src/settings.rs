use std::path::PathBuf;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use ts_rs::TS;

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
                invalid
            }
        }
    };
}

/// zulip-desktop's names for the settings that it has too, and their names
/// here.
pub(crate) const ELECTRON_NAMES: [(&str, &str); 16] = [
    ("appLanguage", "language"),
    ("autoHideMenubar", "hide_menu_bar"),
    ("autoUpdate", "update_automatically"),
    ("badgeOption", "show_unread_badge"),
    ("betaUpdate", "install_beta_updates"),
    ("dnd", "do_not_disturb"),
    ("downloadsPath", "downloads_folder"),
    ("flashTaskbarOnMessage", "flash_taskbar"),
    ("promptDownload", "ask_where_to_save"),
    ("quitOnClose", "quit_on_close"),
    ("showNotification", "show_notifications"),
    ("showSidebar", "show_sidebar"),
    ("silent", "mute_sounds"),
    ("startAtLogin", "start_at_login"),
    ("startMinimized", "start_minimized"),
    ("trayIcon", "show_tray_icon"),
];

/// Changes zulip-desktop's settings to fit ours, but keeps its names.
pub(crate) fn read_electron_settings(values: &mut Map<String, Value>) {
    if let Some(Value::String(language)) = values.get_mut("appLanguage") {
        *language = match language.as_str() {
            "no" => "nb".to_owned(),
            other => other.replace('_', "-"),
        };
    }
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
    /// Ask where to save each download.
    ask_where_to_save: bool = false,
    /// `None` is the system's folder for downloads.
    downloads_folder: Option<PathBuf> = None,
    theme: Theme = Theme::Automatic,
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
    /// The settings that differ from their default.
    pub(crate) fn changed_names(&self) -> Vec<&'static str> {
        let [values, defaults] = [self, &Self::default()].map(|settings| json!(settings));
        Self::NAMES
            .iter()
            .copied()
            .filter(|name| values[name] != defaults[name])
            .collect()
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
    fn every_setting_is_read_back_as_it_was_saved() {
        let settings = Settings {
            show_notifications: false,
            downloads_folder: Some("/home/iago/zulip".into()),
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
