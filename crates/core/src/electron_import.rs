//! Reads the organizations and settings of zulip-desktop, the Electron app.
//!
//! Its files are only read, so that a user can go back to it.

use std::{
    collections::BTreeSet,
    fs, mem,
    path::{Path, PathBuf},
    time::SystemTime,
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use url::Url;

use crate::{
    JsonFile, JsonFileError, SavedOrganizations, ServerInfo, ServerUrl, Settings,
    server_info::{read_name, read_text},
    settings::{ELECTRON_NAMES, read_electron_settings},
};

/// What zulip-desktop saves with the settings, but isn't one.
const NOT_SETTINGS: [&str; 3] = ["dndPreviousSettings", "lastActiveTab", "windowState"];

/// What was imported already.
///
/// A file can be damaged when the user starts the app for the first time, and
/// a later version can have a setting that this one lacks. With this, the app
/// can import the rest later.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct ImportRecord {
    organizations: bool,
    settings: BTreeSet<String>,
    /// Whether the user knows that some organizations are missing.
    #[serde(default)]
    is_problem_known: bool,
    /// Whether the user knows that their settings are lost.
    #[serde(default)]
    is_settings_problem_known: bool,
}

impl ImportRecord {
    pub(crate) const FILE_NAME: &str = "import.json";

    pub(crate) fn complete() -> Self {
        Self {
            organizations: true,
            settings: electron_setting_names(),
            is_problem_known: true,
            is_settings_problem_known: true,
        }
    }

    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.organizations && self.settings.is_superset(&electron_setting_names())
    }
}

fn electron_setting_names() -> BTreeSet<String> {
    ELECTRON_NAMES
        .iter()
        .map(|(_, name)| (*name).to_owned())
        .collect()
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ElectronImport {
    /// `None` if they can't be read.
    organizations: Option<SavedOrganizations>,
    /// The settings by their names here, or `None` if they can't be read.
    settings: Option<Map<String, Value>>,
    /// Whether an organization can't be read.
    is_incomplete: bool,
    /// What could not be read, to be logged.
    pub problems: Vec<String>,
}

impl ElectronImport {
    /// Reads the data folder of zulip-desktop. Returns `None` if it has never
    /// been used.
    #[must_use]
    pub fn from_data_folder(folder: &Path) -> Option<Self> {
        let domains = read_file(folder, "domain.json");
        let settings = read_file(folder, "settings.json");
        if matches!((&domains, &settings), (Ok(None), Ok(None))) {
            return None;
        }

        let mut import = Self::default();
        let settings = import.report(settings);
        let domains = import.report(domains);
        let last_active_tab = settings
            .as_ref()
            .map_or(Value::Null, |json| json["lastActiveTab"].clone());
        import.settings = settings.map(|json| import.read_settings(&json));
        import.is_incomplete = domains.is_none();
        import.organizations = domains.map(|json| import.read_domains(&json, &last_active_tab));
        Some(import)
    }

    /// Returns whether to tell the user that some organizations are missing, and
    /// records it. Each start tries again to read a damaged file, but the user
    /// only has to hear of it once.
    pub(crate) const fn has_new_problem(&self, record: &mut ImportRecord) -> bool {
        self.is_incomplete
            && !record.organizations
            && !mem::replace(&mut record.is_problem_known, true)
    }

    /// The same for the settings.
    pub(crate) fn has_new_settings_problem(&self, record: &mut ImportRecord) -> bool {
        self.settings.is_none()
            && record.settings.is_empty()
            && !mem::replace(&mut record.is_settings_problem_known, true)
    }

    /// Adds what is not in `record` yet, and records it.
    ///
    /// The user can have used this app since the first attempt. What they did
    /// here stays.
    pub fn apply(
        self,
        organizations: &mut SavedOrganizations,
        settings: &mut Settings,
        record: &mut ImportRecord,
    ) -> Vec<String> {
        let mut problems = self.problems;
        if let Some(mut values) = self.settings {
            let choices = settings.changed_names();
            values.retain(|name, _| {
                !record.settings.contains(name) && !choices.contains(&name.as_str())
            });
            let invalid = settings.apply(&values);
            problems.extend(invalid.iter().map(|name| format!("{name} is not valid")));
            record.settings.extend(electron_setting_names());
        }
        if let Some(imported) = self.organizations
            && !record.organizations
        {
            organizations.add_missing(&imported);
            record.organizations = true;
        }
        problems
    }

    /// Returns the content of a file, or null if there is none.
    fn report(&mut self, content: Result<Option<Value>, JsonFileError>) -> Option<Value> {
        match content {
            Ok(Some(json)) if !json.is_object() => {
                self.problems
                    .push("a file does not contain a JSON object".to_owned());
                None
            }
            Ok(json) => Some(json.unwrap_or_default()),
            Err(error) => {
                self.problems.push(error.to_string());
                None
            }
        }
    }

    fn read_settings(&mut self, json: &Value) -> Map<String, Value> {
        let mut saved = json.as_object().cloned().unwrap_or_default();
        // zulip-desktop can save null for a setting without a value.
        saved.retain(|_, value| !value.is_null());
        // Do Not Disturb used to change other settings and keep their real
        // values here.
        if saved.get("dnd") == Some(&Value::Bool(true))
            && let Some(Value::Object(previous)) = saved.remove("dndPreviousSettings")
        {
            saved.extend(previous);
        }
        // zulip-desktop stays installed, and would start at login too. So the
        // user has to choose this again here.
        saved.remove("startAtLogin");
        // Versions before 2.3.3 had one switch for a proxy.
        if saved.remove("useProxy") == Some(Value::Bool(true)) {
            saved.insert("useManualProxy".to_owned(), Value::Bool(true));
        }
        self.drop_unused_proxy(&mut saved);
        read_electron_settings(&mut saved);
        // These were the defaults, so they don't tell who chose English.
        for (name, default) in [
            ("appLanguage", json!("en")),
            ("spellcheckerLanguages", json!(["en-US"])),
        ] {
            if saved.get(name) == Some(&default) {
                saved.remove(name);
            }
        }

        let settings = ELECTRON_NAMES
            .iter()
            .filter_map(|(old, new)| Some(((*new).to_owned(), saved.remove(*old)?)))
            .collect();
        for name in saved.keys() {
            if !NOT_SETTINGS.contains(&name.as_str()) {
                self.problems
                    .push(format!("{name} is not supported, and was not imported"));
            }
        }
        settings
    }

    /// Turns off a proxy that zulip-desktop did not use, because Chromium can't
    /// read an address for its PAC file. It connects directly then, and the user
    /// may never have noticed. With another mistake, it can't connect at all. An
    /// address that somebody sets in this app always has to be right.
    fn drop_unused_proxy(&mut self, saved: &mut Map<String, Value>) {
        // It replaces the rules, even if it is wrong.
        let is_wrong = saved
            .get("proxyPAC")
            .and_then(Value::as_str)
            .is_some_and(|address| !address.is_empty() && Url::parse(address).is_err());
        if is_wrong && saved.get("useManualProxy") == Some(&Value::Bool(true)) {
            saved.remove("proxyPAC");
            saved.insert("useManualProxy".to_owned(), Value::Bool(false));
            self.problems
                .push("proxyPAC is not an address, so zulip-desktop did not use it".to_owned());
        }
    }

    fn read_domains(&mut self, json: &Value, last_active_tab: &Value) -> SavedOrganizations {
        let mut saved = SavedOrganizations::default();
        // The oldest versions had one organization.
        let only_domain = json["domain"]
            .as_str()
            .map(|url| vec![json!({"url": url, "alias": "Zulip"})]);
        if json.get("domains").is_some_and(|list| !list.is_array()) {
            self.is_incomplete = true;
            self.problems
                .push("the organizations are not a list".to_owned());
        }
        let domains = json["domains"].as_array().or(only_domain.as_ref());
        for (index, domain) in domains.into_iter().flatten().enumerate() {
            let Some(info) = read_domain(domain) else {
                self.is_incomplete = true;
                self.problems
                    .push(format!("organization {index} is not valid"));
                continue;
            };
            // zulip-desktop could save one organization twice.
            let organization_id = match saved.organizations.with_url(&info.url) {
                Some(existing) => existing.organization_id,
                None => saved.organizations.add(info),
            };
            if last_active_tab.as_u64() == u64::try_from(index).ok() {
                saved.active_organization_id = Some(organization_id);
            }
        }
        saved
    }
}

/// Chooses which data folder of zulip-desktop to import, if the user has had it
/// from more than one source. This is the one that it used last. But one without
/// organizations only counts if they all are, because zulip-desktop also writes
/// files there if somebody just looks at it.
#[must_use]
pub fn last_used_folder(folders: Vec<PathBuf>) -> Option<PathBuf> {
    let mut best = None;
    for folder in folders {
        let rank = (has_organizations(&folder), last_change(&folder));
        // The first of two equal ones stays.
        if best.as_ref().is_none_or(|(best_rank, _)| rank > *best_rank) {
            best = Some((rank, folder));
        }
    }
    best.map(|(_, folder)| folder)
}

fn has_organizations(folder: &Path) -> bool {
    ElectronImport::from_data_folder(folder)
        .and_then(|import| import.organizations)
        .is_some_and(|saved| !saved.organizations.is_empty())
}

fn last_change(folder: &Path) -> Option<SystemTime> {
    [
        "config/domain.json",
        "config/settings.json",
        "domain.json",
        "settings.json",
    ]
    .iter()
    .filter_map(|name| fs::metadata(folder.join(name)).ok()?.modified().ok())
    .max()
}

fn read_file(folder: &Path, name: &str) -> Result<Option<Value>, JsonFileError> {
    // Old versions kept these files directly in the data folder.
    match JsonFile::new(folder.join("config").join(name)).read()? {
        Some(json) => Ok(Some(json)),
        None => JsonFile::new(folder.join(name)).read(),
    }
}

/// The icon is left out, because zulip-desktop saved the path of a copy. The
/// app gets its address from the server the next time it starts.
fn read_domain(json: &Value) -> Option<ServerInfo> {
    let url: ServerUrl = json["url"].as_str()?.parse().ok()?;
    Some(ServerInfo {
        name: json["alias"]
            .as_str()
            .map_or_else(|| url.to_string(), |alias| read_name(alias, &url)),
        icon_url: None,
        zulip_version: json["zulipVersion"]
            .as_str()
            .filter(|version| *version != "unknown")
            .and_then(read_text),
        zulip_feature_level: json["zulipFeatureLevel"]
            .as_u64()
            .and_then(|level| level.try_into().ok())
            .unwrap_or_default(),
        url,
    })
}

#[cfg(test)]
mod tests {
    use std::{fs::File, time::Duration};

    use serde_json::json;
    use tempfile::TempDir;

    use super::*;
    use crate::{Proxy, ProxyBypass, ProxyMode};

    /// What the app has after an import.
    #[derive(Debug, Default)]
    struct Imported {
        organizations: SavedOrganizations,
        settings: Settings,
        record: ImportRecord,
        problems: Vec<String>,
    }

    impl Imported {
        fn import(&mut self, files: &[(&str, &str)]) {
            let folder = TempDir::new().unwrap();
            fs::create_dir(folder.path().join("config")).unwrap();
            for (name, content) in files {
                fs::write(folder.path().join(name), content).unwrap();
            }
            self.problems = ElectronImport::from_data_folder(folder.path())
                .unwrap()
                .apply(
                    &mut self.organizations,
                    &mut self.settings,
                    &mut self.record,
                );
        }
    }

    fn import(files: &[(&str, &str)]) -> Imported {
        let mut imported = Imported::default();
        imported.import(files);
        imported
    }

    fn names(import: &Imported) -> Vec<&str> {
        let organizations = &import.organizations.organizations;
        organizations
            .iter()
            .map(|organization| organization.name.as_str())
            .collect()
    }

    fn active_name(import: &Imported) -> Option<&str> {
        let organization_id = import.organizations.active_organization_id?;
        Some(
            &import
                .organizations
                .organizations
                .get(organization_id)?
                .name,
        )
    }

    #[test]
    fn there_is_nothing_to_import_for_a_new_user() {
        let empty_folder = TempDir::new().unwrap();
        for folder in [empty_folder.path(), Path::new("/does/not/exist")] {
            assert_eq!(ElectronImport::from_data_folder(folder), None);
        }
    }

    #[test]
    fn it_reads_organizations_in_order() {
        let domains = json!({"domains": [
            {
                "url": "https://chat.zulip.org",
                "alias": "Zulip Community",
                "icon": "/home/iago/.config/Zulip/server-icons/a.png",
                "zulipVersion": "12.0-dev",
                "zulipFeatureLevel": 451,
            },
            {
                "url": "https://zulip.example.com/",
                "alias": "Example",
                "icon": "../renderer/img/icon.png",
            },
        ]});

        let import = import(&[
            ("config/domain.json", &domains.to_string()),
            ("config/settings.json", r#"{"lastActiveTab": 1}"#),
        ]);

        assert_eq!(names(&import), ["Zulip Community", "Example"]);
        assert_eq!(active_name(&import), Some("Example"));
        assert_eq!(import.problems, [] as [String; 0]);
        let first = import.organizations.organizations.iter().next().unwrap();
        assert_eq!(first.url.to_string(), "https://chat.zulip.org");
        assert_eq!(first.zulip_version.as_deref(), Some("12.0-dev"));
        assert_eq!(first.zulip_feature_level, 451);
    }

    #[test]
    fn a_damaged_entry_does_not_change_which_organization_is_active() {
        let domains = json!({"domains": [
            {"alias": "No address"},
            {"url": "https://a.test", "alias": "A"},
            {"url": "https://b.test", "alias": "B"},
        ]});

        let import = import(&[
            ("config/domain.json", &domains.to_string()),
            ("config/settings.json", r#"{"lastActiveTab": 1}"#),
        ]);

        assert_eq!(names(&import), ["A", "B"]);
        assert_eq!(active_name(&import), Some("A"));
        assert_eq!(import.problems, ["organization 0 is not valid"]);
    }

    #[test]
    fn it_reads_the_folder_that_was_used_last() {
        let root = TempDir::new().unwrap();
        let [unused, old, new] = ["unused", "old", "new"].map(|name| root.path().join(name));
        let folders = || vec![unused.clone(), new.clone(), old.clone()];
        assert_eq!(last_used_folder(folders()), Some(unused.clone()));

        for (folder, seconds) in [(&old, 1000), (&new, 2000)] {
            fs::create_dir_all(folder.join("config")).unwrap();
            let file = File::create(folder.join("config/domain.json")).unwrap();
            file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
                .unwrap();
        }
        assert_eq!(last_used_folder(folders()), Some(new.clone()));

        // Somebody only looked at the newer one.
        let domains = json!({"domains": [{"url": "https://a.test", "alias": "A"}]});
        fs::write(old.join("config/domain.json"), domains.to_string()).unwrap();
        fs::write(new.join("config/domain.json"), r#"{"domains": []}"#).unwrap();
        assert_eq!(last_used_folder(folders()), Some(old.clone()));
    }

    #[test]
    fn an_organization_that_was_saved_twice_is_imported_once() {
        let domains = json!({"domains": [
            {"url": "https://a.test", "alias": "A"},
            {"url": "https://a.test/", "alias": "A again"},
        ]});

        let import = import(&[
            ("config/domain.json", &domains.to_string()),
            ("config/settings.json", r#"{"lastActiveTab": 1}"#),
        ]);

        assert_eq!(names(&import), ["A"]);
        assert_eq!(active_name(&import), Some("A"));
    }

    #[test]
    fn it_reads_settings() {
        let settings = json!({
            "silent": true,
            "autoUpdate": false,
            "downloadsPath": "/home/iago/zulip",
            "trayIcon": "no",
            "useManualProxy": true,
            "proxyRules": "proxy.test:3128",
            "proxyPAC": "",
            "spellcheckerLanguages": ["hr"],
            "errorReporting": true,
        });

        let import = import(&[("config/settings.json", &settings.to_string())]);

        assert_eq!(
            import.settings,
            Settings {
                mute_sounds: true,
                update_automatically: false,
                downloads_folder: Some("/home/iago/zulip".into()),
                proxy_mode: ProxyMode::Manual,
                proxy_rules: Some("proxy.test:3128".parse().unwrap()),
                spelling_languages: Some(vec!["hr".to_owned()]),
                ..Settings::default()
            }
        );
        assert_eq!(
            import.problems,
            [
                "errorReporting is not supported, and was not imported",
                "show_tray_icon is not valid",
            ]
        );
    }

    #[test]
    fn only_zulip_desktop_still_starts_at_login() {
        let settings = json!({"startAtLogin": true, "silent": true});

        let import = import(&[("config/settings.json", &settings.to_string())]);

        assert_eq!(
            import.settings,
            Settings {
                mute_sounds: true,
                ..Settings::default()
            }
        );
        assert_eq!(import.problems, [""; 0]);
    }

    #[test]
    fn a_custom_css_file_can_be_turned_off_in_two_ways() {
        for (saved, expected) in [
            (json!(false), None),
            (json!(""), None),
            (
                json!("/home/iago/zulip.css"),
                Some("/home/iago/zulip.css".into()),
            ),
        ] {
            let settings = json!({"customCSS": saved});

            let import = import(&[("config/settings.json", &settings.to_string())]);

            assert_eq!(import.settings.custom_css_file, expected);
            assert_eq!(import.problems, [""; 0]);
        }
    }

    #[test]
    fn the_language_gets_its_usual_code() {
        for (saved, expected) in [
            ("de", Some("de")),
            ("pt_PT", Some("pt-PT")),
            ("no", Some("nb")),
            ("en", None),
        ] {
            let settings = json!({"appLanguage": saved});

            let import = import(&[("config/settings.json", &settings.to_string())]);

            assert_eq!(import.settings.language.as_deref(), expected);
        }
    }

    #[test]
    fn the_default_languages_for_spelling_are_not_a_choice() {
        for (saved, expected) in [
            (json!(["en-US"]), None),
            (json!(["en-GB"]), Some(vec!["en-GB".to_owned()])),
        ] {
            let settings = json!({"spellcheckerLanguages": saved});

            let import = import(&[("config/settings.json", &settings.to_string())]);

            assert_eq!(import.settings.spelling_languages, expected);
        }
    }

    #[test]
    fn a_proxy_that_cannot_be_imported_is_never_replaced_by_another() {
        for (settings, problem) in [
            (
                json!({"useManualProxy": true, "proxyRules": "iago:secret@proxy.test:3128"}),
                "proxy_rules is not valid",
            ),
            // This is an address of the kind "proxy.test:".
            (
                json!({"useManualProxy": true, "proxyPAC": "proxy.test:8080/a.pac"}),
                "proxy_pac_url is not valid",
            ),
            (
                json!({"useManualProxy": true, "proxyPAC": "file:///home/iago/a.pac"}),
                "proxy_pac_url is not valid",
            ),
            (
                json!({"useManualProxy": "true", "proxyRules": "proxy.test:3128"}),
                "proxy_mode is not valid",
            ),
        ] {
            let import = import(&[("config/settings.json", &settings.to_string())]);

            assert_eq!(import.settings.proxy(), Proxy::Missing);
            assert_eq!(import.problems, [problem]);
        }
    }

    #[test]
    fn a_proxy_that_did_nothing_does_not_stop_the_connections() {
        for (pac_url, rules) in [
            ("", ""),
            ("", " "),
            ("proxy.test/a.pac", ""),
            ("proxy.test/a.pac", "proxy.test:3128"),
            (" ", "proxy.test:3128"),
        ] {
            let settings =
                json!({"useManualProxy": true, "proxyPAC": pac_url, "proxyRules": rules});

            let import = import(&[("config/settings.json", &settings.to_string())]);

            assert_eq!(
                import.settings.proxy(),
                Settings::default().proxy(),
                "{settings}"
            );
        }
    }

    #[test]
    fn it_reads_the_only_switch_for_a_proxy_of_old_versions() {
        for (is_on, expected) in [
            (
                true,
                Proxy::Servers {
                    rules: "proxy.test:3128".parse().unwrap(),
                    bypass: ProxyBypass::default(),
                },
            ),
            (false, Settings::default().proxy()),
        ] {
            let settings = json!({"useProxy": is_on, "proxyRules": "proxy.test:3128"});

            let import = import(&[("settings.json", &settings.to_string())]);

            assert_eq!(import.settings.proxy(), expected);
            assert_eq!(import.problems, [""; 0]);
        }
    }

    #[test]
    fn a_setting_without_a_value_has_the_default() {
        let settings = json!({
            "useSystemProxy": null,
            "useManualProxy": null,
            "flashTaskbarOnMessage": null,
            "appLanguage": null,
        });

        let import = import(&[("config/settings.json", &settings.to_string())]);

        assert_eq!(import.settings, Settings::default());
        assert_eq!(import.problems, [""; 0]);
    }

    #[test]
    fn a_space_before_the_address_of_a_pac_file_does_not_matter() {
        let settings = json!({"useManualProxy": true, "proxyPAC": " http://proxy.test/a.pac"});

        let import = import(&[("config/settings.json", &settings.to_string())]);

        let pac_url = "http://proxy.test/a.pac".parse().unwrap();
        assert_eq!(import.settings.proxy(), Proxy::Pac(pac_url));
    }

    #[test]
    fn it_reads_the_settings_that_do_not_disturb_replaced() {
        let settings = json!({
            "dnd": true,
            "showNotification": false,
            "silent": true,
            "dndPreviousSettings": {"showNotification": true, "silent": false},
        });

        let import = import(&[("config/settings.json", &settings.to_string())]);

        assert_eq!(
            import.settings,
            Settings {
                do_not_disturb: true,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn it_ignores_the_replaced_settings_without_do_not_disturb() {
        let settings = json!({
            "dnd": false,
            "silent": true,
            "dndPreviousSettings": {"showNotification": false, "silent": false},
        });

        let import = import(&[("config/settings.json", &settings.to_string())]);

        assert_eq!(
            import.settings,
            Settings {
                mute_sounds: true,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn it_finds_the_files_of_old_versions() {
        let import = import(&[(
            "domain.json",
            r#"{"domains": [{"url": "https://a.test", "alias": "A", "icon": ""}]}"#,
        )]);

        assert_eq!(names(&import), ["A"]);
    }

    #[test]
    fn a_damaged_file_does_not_affect_the_other() {
        let import = import(&[
            ("config/domain.json", r#"{"domains": ["#),
            ("config/settings.json", r#"{"silent": true}"#),
        ]);

        assert!(import.settings.mute_sounds);
        assert!(import.organizations.organizations.is_empty());
        assert_eq!(import.problems.len(), 1);
    }

    #[test]
    fn it_reads_the_only_organization_of_the_oldest_versions() {
        let import = import(&[("domain.json", r#"{"domain": "https://a.test"}"#)]);

        assert_eq!(names(&import), ["Zulip"]);
    }

    #[test]
    fn it_imports_a_repaired_file_later() {
        let settings = ("config/settings.json", r#"{"silent": true, "dnd": true}"#);
        let mut import = import(&[("config/domain.json", r#"{"domains": ["#), settings]);
        assert!(!import.record.is_complete());

        import.settings.mute_sounds = false;
        import.settings.quit_on_close = true;
        let domains = r#"{"domains": [{"url": "https://a.test", "alias": "A"}]}"#;
        import.import(&[("config/domain.json", domains), settings]);

        assert_eq!(names(&import), ["A"]);
        assert!(import.record.is_complete());
        assert_eq!(
            import.settings,
            Settings {
                do_not_disturb: true,
                quit_on_close: true,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn a_later_import_keeps_what_the_user_did_here() {
        let mut import = import(&[("config/settings.json", r#"{"silent": "#)]);
        import.settings.show_sidebar = false;
        import.record.organizations = false;
        let a = read_domain(&json!({"url": "https://a.test", "alias": "a.test"})).unwrap();
        import.organizations.organizations.add(a);

        import.import(&[
            (
                "config/domain.json",
                r#"{"domains": [{"url": "https://a.test"}, {"url": "https://b.test"}]}"#,
            ),
            (
                "config/settings.json",
                r#"{"silent": true, "showSidebar": true}"#,
            ),
        ]);

        assert_eq!(names(&import), ["a.test", "https://b.test"]);
        assert!(import.settings.mute_sounds);
        assert!(!import.settings.show_sidebar);
    }
}
