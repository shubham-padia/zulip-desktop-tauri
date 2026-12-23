//! What the app reads when it starts, and what it could not read.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{AppInfo, State, View, log_error};
use crate::{
    ElectronImport, EnterpriseConfig, ImportRecord, JsonFile, JsonFileError, Proxy,
    SavedOrganizations, SavedSettings, ServerInfo, UnreadCounts, UpdateStatus,
    latest_file::LatestFile, organization_icons::OrganizationIcons,
};

/// Where the app finds its files.
#[derive(Clone, Debug)]
pub struct Folders {
    /// The app's own files.
    pub config: PathBuf,
    /// The data of zulip-desktop, to import from it.
    pub electron_data: Option<PathBuf>,
    /// The file that a system administrator can provide.
    pub enterprise_config: PathBuf,
}

/// Whether the app could read all of its settings at the start.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SettingsDamage {
    None,
    /// The app uses the last settings that it saved.
    Restored,
    /// The app uses the default for what it could not read.
    Lost,
}

impl State {
    /// Loads what was saved.
    ///
    /// # Errors
    ///
    /// Returns an error if a file exists and can't be accessed. Going on would
    /// replace it.
    pub fn load(folders: &Folders, app: AppInfo) -> Result<Self, JsonFileError> {
        let organizations_file = JsonFile::new(folders.config.join(SavedOrganizations::FILE_NAME));
        let organizations_copy = JsonFile::new(folders.config.join(SavedOrganizations::COPY_NAME));
        let settings_file = JsonFile::new(folders.config.join(SavedSettings::FILE_NAME));
        let settings_copy = JsonFile::new(folders.config.join(SavedSettings::COPY_NAME));
        let mut organizations = load(&organizations_file, SavedOrganizations::from_json)?;
        if let Some(saved) = organizations.as_mut().filter(|saved| saved.is_incomplete())
            && let Ok(Some(copy)) = organizations_copy.read()
        {
            saved.restore(&SavedOrganizations::from_json(&copy).0);
            log_error(organizations_file.write(saved));
        }
        let mut settings_damage = SettingsDamage::None;
        let mut settings = load(&settings_file, |json| {
            let (settings, problems) = SavedSettings::from_json(json);
            if !problems.is_empty() {
                settings_damage = SettingsDamage::Lost;
            }
            (settings, problems)
        })?;
        if settings_damage == SettingsDamage::Lost
            && let Some(copy) = read_settings_copy(&settings_copy)
        {
            settings_damage = SettingsDamage::Restored;
            log_error(settings_file.write(&copy));
            settings = Some(copy);
        }
        let is_first_run = organizations.is_none() && settings.is_none();

        let mut state = Self {
            app,
            organizations_file: Arc::new(LatestFile::new(organizations_file)),
            is_choice_unsaved: false,
            organizations_copy,
            settings_file,
            settings_copy,
            saved: organizations.unwrap_or_default(),
            icons: OrganizationIcons::default(),
            settings: settings.unwrap_or_default(),
            settings_damage,
            enterprise: read_enterprise_config(&folders.enterprise_config),
            unread_counts: UnreadCounts::default(),
            used_organization_ids: Vec::new(),
            pages: HashMap::new(),
            relocated: HashSet::new(),
            update: UpdateStatus::default(),
            proxy: Proxy::System,
            moved_organization_id: None,
            imported_organization_ids: Vec::new(),
            unimported_organizations_folder: None,
            unimported_settings_folder: None,
            view: View::default(),
            save_error: None,
            is_full_screen: false,
        };
        if let Some(folder) = &folders.electron_data {
            let record_file = JsonFile::new(folders.config.join(ImportRecord::FILE_NAME));
            state.import(folder, &record_file, is_first_run);
        }
        state.add_preset_organizations();
        state.activate_an_organization();
        state.remember_use();
        log_error(state.organizations_copy.write(&state.saved));
        log_error(state.settings_copy.write(&state.settings));
        state.proxy = state.settings().proxy();
        state.icons = OrganizationIcons::load(
            folders.config.join("organization-icons"),
            state
                .organizations()
                .iter()
                .filter_map(|organization| organization.icon_url.as_ref()),
        );
        Ok(state)
    }

    /// Imports from zulip-desktop what wasn't imported yet, if this app has
    /// ever started to do so.
    fn import(&mut self, folder: &Path, record_file: &JsonFile, is_first_run: bool) {
        let record = match record_file.read() {
            Ok(Some(json)) => ImportRecord::deserialize(&json).map_err(|error| error.to_string()),
            Ok(None) if is_first_run => Ok(ImportRecord::default()),
            Ok(None) => return,
            Err(error @ JsonFileError::Invalid { .. }) => Err(error.to_string()),
            Err(error) => return log::warn!("{error}"),
        };
        let mut record = match record {
            Ok(record) => record,
            Err(problem) => {
                log::warn!("{}: {problem}", record_file.path().display());
                // Starting again could bring back what the user has removed. But
                // without any organization, the import didn't come far.
                if !self.organizations().is_empty() {
                    return;
                }
                ImportRecord::default()
            }
        };
        if record.is_complete() {
            return;
        }
        let Some(import) = ElectronImport::from_data_folder(folder) else {
            return;
        };

        log::info!("Importing from {}", folder.display());
        if import.has_new_problem(&mut record) {
            self.unimported_organizations_folder = Some(folder.join("config"));
        }
        if import.has_new_settings_problem(&mut record) {
            self.unimported_settings_folder = Some(folder.join("config"));
        }
        // If the app stops before the end, the next start goes on.
        log_error(record_file.write(&record));
        let mut organizations = self.saved.clone();
        let mut settings = self.settings.clone();
        log_all(&import.apply(&mut organizations, &mut settings.settings, &mut record));
        self.imported_organization_ids = organizations
            .organizations
            .ids()
            .into_iter()
            .filter(|organization_id| self.organizations().get(*organization_id).is_none())
            .collect();
        if self.save_settings(settings).is_ok() && self.save_organizations(organizations).is_ok() {
            log_error(record_file.write(&record));
        }
    }

    fn add_preset_organizations(&mut self) {
        let mut saved = self.saved.clone();
        for url in &self.enterprise.preset_organizations {
            if saved.organizations.known_as(url).is_none() {
                saved
                    .organizations
                    .add(ServerInfo::not_yet_known(url.clone()));
            }
        }
        self.keep_organizations(saved);
    }

    /// Without this, the window would be empty until the user chooses one.
    fn activate_an_organization(&mut self) {
        if self.active_organization_id().is_none() {
            let mut saved = self.saved.clone();
            saved.active_organization_id = saved.organizations.id_at(0);
            self.keep_organizations(saved);
        }
    }

    /// The folder with a copy of the list of organizations, if the app could
    /// not read all of it. Only the user knows what is missing.
    #[must_use]
    pub fn damaged_organizations_folder(&self) -> Option<&Path> {
        self.organizations_file
            .path()
            .parent()
            .filter(|_| self.saved.is_incomplete())
    }

    /// The folder with the damaged settings, if the app could not read all of
    /// them. It uses the default for the others, and the user may rely on what
    /// they chose, such as a proxy.
    ///
    /// This is the folder of zulip-desktop if its settings could not be
    /// imported and the user doesn't know that yet.
    #[must_use]
    pub fn damaged_settings_folder(&self) -> Option<&Path> {
        let own_folder = self.settings_file.path().parent();
        self.unimported_settings_folder
            .as_deref()
            .or(own_folder.filter(|_| self.settings_damage == SettingsDamage::Lost))
    }

    /// The folder with the damaged settings, if the app uses the last ones that
    /// it saved. Somebody may have changed the file by hand since then.
    #[must_use]
    pub fn restored_settings_folder(&self) -> Option<&Path> {
        self.settings_file
            .path()
            .parent()
            .filter(|_| self.settings_damage == SettingsDamage::Restored)
    }

    /// The folder with the list of zulip-desktop, if this start of the app
    /// could not import all of it and the user doesn't know that yet.
    #[must_use]
    pub fn unimported_organizations_folder(&self) -> Option<&Path> {
        self.unimported_organizations_folder.as_deref()
    }
}

/// Returns `None` if the copy can't replace all of the settings.
fn read_settings_copy(copy: &JsonFile) -> Option<SavedSettings> {
    let (settings, problems) = SavedSettings::from_json(&copy.read().ok()??);
    problems.is_empty().then_some(settings)
}

/// An administrator's mistake must not stop the app from starting.
fn read_enterprise_config(path: &Path) -> EnterpriseConfig {
    let config = match JsonFile::new(path.to_owned()).read() {
        Ok(None) => EnterpriseConfig::default(),
        Ok(Some(json)) => EnterpriseConfig::from_json(&json),
        Err(error) => EnterpriseConfig::unusable(error.to_string()),
    };
    for problem in &config.problems {
        log::warn!("{}: {problem}", path.display());
    }
    config
}

fn load<T: Default + Serialize>(
    file: &JsonFile,
    parse: impl FnOnce(&Value) -> (T, Vec<String>),
) -> Result<Option<T>, JsonFileError> {
    let Some(loaded) = file.load(parse)? else {
        return Ok(None);
    };
    log_all(&loaded.problems);
    if let Some(backup) = loaded.backup {
        log::warn!("The original file is saved as {}", backup.display());
        // Otherwise, each start would make another copy.
        log_error(file.write(&loaded.value));
    }
    Ok(Some(loaded.value))
}

fn log_all(problems: &[String]) {
    for problem in problems {
        log::warn!("{problem}");
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;

    use super::*;
    use crate::{
        Connection, ConnectionProblem, OrganizationId, ProxyProblem, Settings,
        state::tests::{Fixture, add, info, names},
    };

    #[test]
    fn a_new_user_starts_without_organizations() {
        let state = Fixture::new().load();

        assert!(state.organizations().is_empty());
        assert_eq!(state.settings().settings, Settings::default());
    }

    #[test]
    fn it_imports_from_zulip_desktop_once() {
        let fixture = Fixture::new();
        let domains = json!({"domains": [{"url": "https://a.test", "alias": "A"}]});
        fixture.write("electron/config/domain.json", &domains);
        fixture.write("electron/config/settings.json", &json!({"silent": true}));

        let mut state = fixture.load();
        assert_eq!(names(&state), ["A"]);
        assert!(state.settings().settings.mute_sounds);
        let imported = [state.active_organization_id().unwrap()];
        state.add_organization(info("b.test")).unwrap();
        // The user has to log in again only to the first one.
        assert_eq!(state.snapshot().imported_organization_ids, imported);

        fixture.write("electron/config/domain.json", &json!({"domains": []}));
        let state = fixture.load();
        assert_eq!(names(&state), ["A", "b.test"]);
        assert_eq!(state.snapshot().imported_organization_ids, []);
    }

    #[test]
    fn it_goes_on_with_an_import_once_a_file_is_repaired() {
        let fixture = Fixture::new();
        fixture.write("electron/config/settings.json", &json!({"silent": true}));
        fs::write(
            fixture.folder.path().join("electron/config/domain.json"),
            "{",
        )
        .unwrap();
        assert!(fixture.load().organizations().is_empty());

        let domains = json!({"domains": [{"url": "https://a.test", "alias": "A"}]});
        fixture.write("electron/config/domain.json", &domains);

        let mut state = fixture.load();
        assert_eq!(names(&state), ["A"]);
        let organization_id = state.active_organization_id().unwrap();
        state.remove_organization(organization_id).unwrap();
        assert!(fixture.load().organizations().is_empty());
    }

    #[test]
    fn it_tells_once_that_an_import_is_incomplete() {
        let good = json!({"url": "https://a.test", "alias": "A"});
        let all = json!({"domains": [good]}).to_string();
        let some = json!({"domains": [good, {"alias": "No address"}]}).to_string();
        for (content, is_incomplete) in [
            (all, false),
            ("{}".to_owned(), false),
            (some, true),
            (String::new(), true),
            ("{".to_owned(), true),
            ("[]".to_owned(), true),
            (r#"{"domains": {}}"#.to_owned(), true),
        ] {
            let fixture = Fixture::new();
            fixture.write("electron/config/domain.json", &json!({}));
            let folder = fixture.folder.path().join("electron/config");
            fs::write(folder.join("domain.json"), content).unwrap();

            assert_eq!(
                fixture.load().unimported_organizations_folder(),
                is_incomplete.then_some(folder.as_path())
            );
            assert_eq!(fixture.load().unimported_organizations_folder(), None);
        }
    }

    #[test]
    fn it_tells_once_that_settings_could_not_be_imported() {
        // zulip-desktop doesn't write its files in one step, so a power cut can
        // leave an empty one.
        for content in ["", "\0\0\0", r#"{"proxyRules": "proxy.te"#, "[]"] {
            let fixture = Fixture::new();
            fixture.write("electron/config/domain.json", &json!({}));
            let folder = fixture.folder.path().join("electron/config");
            fs::write(folder.join("settings.json"), content).unwrap();

            assert_eq!(
                fixture.load().damaged_settings_folder(),
                Some(folder.as_path())
            );
            assert_eq!(fixture.load().damaged_settings_folder(), None);
        }
    }

    #[test]
    fn it_does_not_miss_settings_that_it_has_imported() {
        let fixture = Fixture::new();
        let folder = fixture.folder.path().join("electron/config");
        fixture.write("electron/config/settings.json", &json!({"silent": true}));
        // With this, the app imports again at the next start.
        fs::write(folder.join("domain.json"), "{").unwrap();
        fixture.load();

        fs::write(folder.join("settings.json"), "{").unwrap();
        assert_eq!(fixture.load().damaged_settings_folder(), None);
    }

    #[test]
    fn it_tells_once_that_organizations_are_missing() {
        let fixture = Fixture::new();
        let good = json!({
            "organization_id": OrganizationId::generate(),
            "name": "A",
            "url": "https://a.test",
            "icon_url": null,
            "zulip_version": null,
            "zulip_feature_level": 0,
        });
        let damaged = json!({"organizations": [good, {"name": "B"}]});
        for (content, expected) in [(damaged.to_string(), vec!["A"]), ("{".to_owned(), vec![])] {
            fixture.write("config/settings.json", &json!({"mute_sounds": "yes"}));
            assert_eq!(fixture.load().damaged_organizations_folder(), None);

            let file = fixture.folders.config.join("organizations.json");
            fs::write(&file, content).unwrap();
            let state = fixture.load();
            assert_eq!(names(&state), expected);
            let folder = state.damaged_organizations_folder().unwrap();
            assert!(folder.join("organizations.backup-1.json").exists());

            assert_eq!(fixture.load().damaged_organizations_folder(), None);
            fs::remove_file(file).unwrap();
        }
    }

    #[test]
    fn a_damaged_list_comes_back_from_its_copy() {
        for is_all_damaged in [false, true] {
            let fixture = Fixture::new();
            let mut state = fixture.load();
            add(&mut state, &["a.test", "b.test", "c.test"]);
            let ids = state.organizations().ids();
            state.remove_organization(ids[0]).unwrap();
            state.activate_organization(ids[2]).unwrap();
            state.move_organization(ids[2], -1).unwrap();
            // The copy doesn't follow this, so that a switch is quick.
            state.activate_organization(ids[1]).unwrap();
            state.take_unsaved_choice().unwrap().save().unwrap();
            let list = state.organizations().clone();

            let file = fixture.folders.config.join("organizations.json");
            let mut json: Value =
                serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
            json["organizations"][0]["url"] = json!("damaged");
            let content = if is_all_damaged {
                "{".to_owned()
            } else {
                json.to_string()
            };
            fs::write(&file, content).unwrap();

            let state = fixture.load();
            assert_eq!(*state.organizations(), list);
            assert_eq!(state.removed_organization_ids(), [ids[0]]);
            let expected_id = if is_all_damaged { ids[2] } else { ids[1] };
            assert_eq!(state.active_organization_id(), Some(expected_id));
            assert_eq!(state.damaged_organizations_folder(), None);
            assert_eq!(*fixture.load().organizations(), list);
        }
    }

    #[test]
    fn it_tells_once_that_settings_are_damaged() {
        let fixture = Fixture::new();
        assert_eq!(fixture.load().damaged_settings_folder(), None);
        for content in ["{", "[]", r#"{"mute_sounds": "yes"}"#] {
            fs::write(fixture.folders.config.join("settings.json"), content).unwrap();
            // A damaged copy is of no use.
            fs::write(fixture.folders.config.join("settings.copy.json"), content).unwrap();

            let state = fixture.load();
            assert_eq!(
                state.damaged_settings_folder(),
                Some(fixture.folders.config.as_path())
            );
            assert_eq!(state.restored_settings_folder(), None);
            assert_eq!(state.damaged_organizations_folder(), None);

            assert_eq!(fixture.load().damaged_settings_folder(), None);
        }
    }

    #[test]
    fn damaged_settings_come_back_from_their_copy() {
        for content in ["", "{", "[]", r#"{"proxy_mode": 1}"#] {
            let fixture = Fixture::new();
            let changes = json!({"proxy_mode": "manual", "proxy_rules": "proxy.test:3128"});
            let mut state = fixture.load();
            state.change_settings(changes.as_object().unwrap()).unwrap();
            let settings = state.settings().settings;
            let proxy = fixture.load().proxy().cloned();
            let file = fixture.folders.config.join("settings.json");
            fs::write(&file, content).unwrap();

            let state = fixture.load();
            assert_eq!(state.settings().settings, settings);
            assert_eq!(state.proxy().cloned(), proxy);
            assert_eq!(
                state.restored_settings_folder(),
                Some(fixture.folders.config.as_path())
            );
            assert_eq!(state.damaged_settings_folder(), None);
            let damaged = file.with_file_name("settings.backup-1.json");
            assert_eq!(fs::read_to_string(damaged).unwrap(), content);

            let state = fixture.load();
            assert_eq!(state.settings().settings, settings);
            assert_eq!(state.restored_settings_folder(), None);
        }
    }

    #[test]
    fn a_damaged_file_is_copied_once() {
        let fixture = Fixture::new();
        fixture.write("config/settings.json", &json!({"mute_sounds": "yes"}));

        fixture.load();
        fixture.load();

        let files = fs::read_dir(&fixture.folders.config).unwrap();
        let backups = files.filter(|file| {
            let name = file.as_ref().unwrap().file_name();
            name.to_string_lossy().contains("backup")
        });
        assert_eq!(backups.count(), 1);
    }

    #[test]
    fn a_damaged_record_ends_no_import_that_did_not_come_far() {
        let fixture = Fixture::new();
        let domains = json!({"domains": [{"alias": "A", "url": "https://a.test"}]});
        fixture.write("electron/config/domain.json", &domains);
        fixture.write("config/settings.json", &json!({}));
        for damaged in ["{", "[]"] {
            fs::write(fixture.folder.path().join("config/import.json"), damaged).unwrap();
            fixture.write("config/organizations.json", &json!({"organizations": []}));

            assert_eq!(names(&fixture.load()), ["A"]);
        }

        // Nothing comes back that the user could have removed.
        let mut state = fixture.load();
        add(&mut state, &["b.test"]);
        state
            .remove_organization(state.organizations().id_at(0).unwrap())
            .unwrap();
        fs::write(fixture.folder.path().join("config/import.json"), "{").unwrap();
        assert_eq!(names(&fixture.load()), ["b.test"]);
    }

    #[test]
    fn it_adds_preset_organizations_once() {
        let fixture = Fixture::new();
        fixture.write(
            "global_config.json",
            &json!({"presetOrganizations": ["a.test", "b.test"]}),
        );

        let state = fixture.load();
        assert_eq!(names(&state), ["a.test", "b.test"]);
        assert_eq!(
            state.active_organization_id(),
            state.organizations().id_at(0)
        );
        assert_eq!(names(&fixture.load()), ["a.test", "b.test"]);
    }

    #[test]
    fn an_administrator_can_use_an_editor_that_marks_the_encoding() {
        let fixture = Fixture::new();
        let content = "\u{feff}{\"presetOrganizations\": [\"a.test\"]}";
        fs::write(&fixture.folders.enterprise_config, content).unwrap();

        let state = fixture.load();
        assert!(!state.has_unusable_enterprise_config());
        assert_eq!(names(&state), ["a.test"]);
    }

    #[test]
    fn a_damaged_enterprise_config_does_not_stop_the_app() {
        let fixture = Fixture::new();
        fixture.load().add_organization(info("a.test")).unwrap();
        fs::write(&fixture.folders.enterprise_config, "{").unwrap();

        let state = fixture.load();

        // The user has to be told, and nothing may go around a proxy that the
        // file could have chosen.
        assert!(state.has_unusable_enterprise_config());
        assert_eq!(state.proxy(), Err(ProxyProblem::NoUsableServer));
        assert_eq!(
            state.snapshot().organizations[0].connection,
            Connection::Failed {
                problem: ConnectionProblem::UnusableEnterpriseConfig,
                next_attempt: None,
            }
        );
        assert!(!state.settings().settings.update_automatically);
    }

    #[test]
    fn a_missing_enterprise_config_changes_nothing() {
        let state = Fixture::new().load();

        assert!(!state.has_unusable_enterprise_config());
        assert_eq!(state.proxy(), Ok(&Settings::default().proxy()));
        assert!(state.settings().settings.update_automatically);
    }

    #[test]
    fn a_file_that_cannot_be_read_stops_the_app() {
        let fixture = Fixture::new();
        fs::create_dir_all(fixture.folders.config.join("settings.json")).unwrap();

        assert!(State::load(&fixture.folders, AppInfo::default()).is_err());
    }
}
