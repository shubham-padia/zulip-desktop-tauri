use std::{
    io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::{
    EffectiveSettings, ElectronImport, EnterpriseConfig, ImportRecord, JsonFile, JsonFileError,
    OrganizationId, SavedOrganizations, SavedSettings, ServerInfo,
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

/// Everything that the app knows, and the only place that changes it.
///
/// A change that the user asked for only takes effect if it can be saved.
#[derive(Debug)]
pub struct State {
    organizations_file: JsonFile,
    settings_file: JsonFile,
    saved: SavedOrganizations,
    settings: SavedSettings,
    enterprise: EnterpriseConfig,
}

#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum SaveError {
    #[error("the app is not allowed to write to {0}")]
    NotAllowed(PathBuf),
    /// The disk could be full, for example.
    #[error("the file could not be written")]
    Failed,
}

impl State {
    /// Loads what was saved.
    ///
    /// # Errors
    ///
    /// Returns an error if a file exists and can't be accessed. Going on would
    /// replace it.
    pub fn load(folders: &Folders) -> Result<Self, JsonFileError> {
        let organizations_file = JsonFile::new(folders.config.join("organizations.json"));
        let settings_file = JsonFile::new(folders.config.join("settings.json"));
        let organizations = load(&organizations_file, SavedOrganizations::from_json)?;
        let settings = load(&settings_file, SavedSettings::from_json)?;
        let is_first_run = organizations.is_none() && settings.is_none();

        let mut state = Self {
            organizations_file,
            settings_file,
            saved: organizations.unwrap_or_default(),
            settings: settings.unwrap_or_default(),
            enterprise: read_enterprise_config(&folders.enterprise_config),
        };
        if let Some(folder) = &folders.electron_data {
            let record_file = JsonFile::new(folders.config.join("import.json"));
            state.import(folder, &record_file, is_first_run);
        }
        state.add_preset_organizations();
        state.activate_an_organization();
        Ok(state)
    }

    #[must_use]
    pub fn settings(&self) -> EffectiveSettings {
        self.enterprise.apply(self.settings.settings.clone())
    }

    #[must_use]
    pub const fn organizations(&self) -> &crate::OrganizationList {
        &self.saved.organizations
    }

    #[must_use]
    pub const fn active_organization_id(&self) -> Option<OrganizationId> {
        self.saved.active_organization_id
    }

    /// Saves a change that the user asked for. If that fails, nothing changes,
    /// so that the user doesn't rely on something that is gone after a restart.
    fn save_organizations(&mut self, saved: SavedOrganizations) -> Result<(), SaveError> {
        save(&self.organizations_file, &saved)?;
        self.saved = saved;
        Ok(())
    }

    fn save_settings(&mut self, settings: SavedSettings) -> Result<(), SaveError> {
        save(&self.settings_file, &settings)?;
        self.settings = settings;
        Ok(())
    }

    /// Makes a change that is useful even if it can't be saved.
    fn keep_organizations(&mut self, saved: SavedOrganizations) {
        if saved != self.saved {
            // `save` has logged the error.
            let _ = save(&self.organizations_file, &saved);
            self.saved = saved;
        }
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
        // If the app stops before the end, the next start goes on.
        log_error(record_file.write(&record));
        let mut organizations = self.saved.clone();
        let mut settings = self.settings.clone();
        log_all(&import.apply(&mut organizations, &mut settings.settings, &mut record));
        if self.save_settings(settings).is_ok() && self.save_organizations(organizations).is_ok() {
            log_error(record_file.write(&record));
        }
    }

    /// Without this, the window would be empty until the user chooses one.
    fn activate_an_organization(&mut self) {
        if self.active_organization_id().is_none() {
            let mut saved = self.saved.clone();
            saved.active_organization_id = saved.organizations.id_at(0);
            self.keep_organizations(saved);
        }
    }

    fn add_preset_organizations(&mut self) {
        let mut saved = self.saved.clone();
        for url in &self.enterprise.preset_organizations {
            if saved.organizations.with_url(url).is_none() {
                saved
                    .organizations
                    .add(ServerInfo::not_yet_known(url.clone()));
            }
        }
        self.keep_organizations(saved);
    }
}

/// An administrator's mistake must not stop the app from starting.
fn read_enterprise_config(path: &Path) -> EnterpriseConfig {
    match JsonFile::new(path.to_owned()).read() {
        Ok(None) => EnterpriseConfig::default(),
        Ok(Some(json)) => {
            let config = EnterpriseConfig::from_json(&json);
            for problem in &config.problems {
                log::warn!("{}: {problem}", path.display());
            }
            config
        }
        Err(error) => {
            log::warn!("{error}");
            EnterpriseConfig::default()
        }
    }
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

fn save(file: &JsonFile, value: &impl Serialize) -> Result<(), SaveError> {
    file.write(value).map_err(|error| {
        log::error!("{error}");
        match (error, file.path().parent()) {
            (JsonFileError::Io { source, .. }, Some(folder)) if is_refused(&source) => {
                SaveError::NotAllowed(folder.to_owned())
            }
            _ => SaveError::Failed,
        }
    })
}

/// Whether the user has to change something about the folder.
fn is_refused(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem
    )
}

fn log_error(result: Result<(), JsonFileError>) {
    if let Err(error) = result {
        log::error!("{error}");
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::{Value, json};
    use tempfile::TempDir;

    use super::*;
    use crate::Settings;

    struct Fixture {
        folder: TempDir,
        folders: Folders,
    }

    impl Fixture {
        fn new() -> Self {
            let folder = TempDir::new().unwrap();
            let folders = Folders {
                config: folder.path().join("config"),
                electron_data: Some(folder.path().join("electron")),
                enterprise_config: folder.path().join("global_config.json"),
            };
            Self { folder, folders }
        }

        fn write(&self, name: &str, json: &Value) {
            let path = self.folder.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, json.to_string()).unwrap();
        }

        fn load(&self) -> State {
            State::load(&self.folders).unwrap()
        }
    }

    fn names(state: &State) -> Vec<&str> {
        state
            .organizations()
            .iter()
            .map(|organization| organization.name.as_str())
            .collect()
    }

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

        let state = fixture.load();
        assert_eq!(names(&state), ["A"]);
        assert!(state.settings().settings.mute_sounds);

        fixture.write("electron/config/domain.json", &json!({"domains": []}));
        assert_eq!(names(&fixture.load()), ["A"]);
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

        assert_eq!(names(&fixture.load()), ["A"]);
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
    fn a_damaged_enterprise_config_does_not_stop_the_app() {
        let fixture = Fixture::new();
        fs::write(&fixture.folders.enterprise_config, "{").unwrap();

        assert!(fixture.load().organizations().is_empty());
    }

    #[test]
    fn a_file_that_cannot_be_read_stops_the_app() {
        let fixture = Fixture::new();
        fs::create_dir_all(fixture.folders.config.join("settings.json")).unwrap();

        assert!(State::load(&fixture.folders).is_err());
    }
}
