use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{ImportRecord, JsonFile, JsonFileError, OrganizationId, SavedOrganizations};

#[derive(Debug, Error)]
pub enum ResetError {
    #[error(transparent)]
    File(#[from] JsonFileError),
    #[error("could not delete the request: {0}")]
    Request(#[from] io::Error),
    /// The log says which ones.
    #[error("some files could not be deleted ({0})")]
    Incomplete(usize),
}

/// The app may have been stopped before it was done, so it tries again. But a
/// reset must not repeat forever.
const MOST_STARTS: u32 = 3;
/// How often to try to delete what is left.
const MOST_PASSES: u32 = 10;

#[derive(Debug, Default, Deserialize, Serialize)]
struct Request {
    organization_ids: Option<Vec<OrganizationId>>,
    /// How often the app has started to delete everything.
    starts: u32,
    /// Whether everything is over, except that this file is still there.
    #[serde(default)]
    is_done: bool,
}

/// Deletes everything that the app saved, so that it starts as if it were new.
///
/// Web views write to their files until the app stops. So the app only leaves
/// a request, and deletes the files when it starts again.
#[derive(Debug)]
pub struct Reset<'a> {
    /// Where `State` keeps its files.
    config: &'a Path,
}

impl<'a> Reset<'a> {
    #[must_use]
    pub const fn new(config: &'a Path) -> Self {
        Self { config }
    }

    fn request_file(&self) -> JsonFile {
        JsonFile::new(self.config.join("reset.json"))
    }

    /// Makes the next start of the app delete everything.
    ///
    /// # Errors
    ///
    /// Returns an error if the request can't be saved. Nothing happens then.
    pub fn request(&self, organization_ids: &[OrganizationId]) -> Result<(), JsonFileError> {
        self.request_file().write(&Request {
            organization_ids: Some(organization_ids.to_vec()),
            starts: 0,
            is_done: false,
        })
    }

    /// Deletes what is in `folders` if there is a request, except for `kept`.
    /// Call this before anything reads the files.
    ///
    /// Some systems keep the browsing data of organizations elsewhere. So their
    /// IDs stay in `SavedOrganizations`, and the app deletes that data later.
    ///
    /// Something else can still use a file for a moment, so this calls `pause`
    /// and tries again if anything is left.
    ///
    /// # Errors
    ///
    /// Returns an error if the request can't be changed, because the app would
    /// do this again at every start. It also does if it can't write what has to
    /// stay. No file is deleted then. After any other problem, it deletes what
    /// it can.
    pub fn finish(
        &self,
        folders: &[PathBuf],
        kept: &Path,
        mut pause: impl FnMut(),
    ) -> Result<(), ResetError> {
        let file = self.request_file();
        let mut request = match file.read() {
            Ok(None) => return Ok(()),
            Ok(Some(json)) => Request::deserialize(json).unwrap_or_default(),
            Err(error) => {
                log::error!("{error}");
                Request::default()
            }
        };
        if request.is_done {
            return Ok(delete_request(&file, &mut request)?);
        }
        let organizations_file = JsonFile::new(self.config.join(SavedOrganizations::FILE_NAME));
        // The request can be damaged, and no login may be forgotten.
        let organization_ids = request
            .organization_ids
            .get_or_insert_with(|| saved_organization_ids(&organizations_file))
            .clone();
        request.starts += 1;
        let is_last_start = request.starts >= MOST_STARTS;
        if is_last_start {
            fs::remove_file(file.path())?;
        } else {
            file.write(&request)?;
        }
        // What zulip-desktop saved would come back otherwise, even if the app
        // stops before the end of this.
        let import_file = JsonFile::new(self.config.join(ImportRecord::FILE_NAME));
        import_file.write(&ImportRecord::complete())?;
        organizations_file.write(&SavedOrganizations::after_reset(organization_ids))?;
        log::info!("Deleting everything that the app saved");
        let kept = [
            kept,
            organizations_file.path(),
            import_file.path(),
            file.path(),
        ];
        let mut problems = delete_contents(folders, kept);
        for _ in 1..MOST_PASSES {
            if problems.is_empty() {
                break;
            }
            pause();
            problems = delete_contents(folders, kept);
        }
        if !is_last_start {
            delete_request(&file, &mut request)?;
        }
        if problems.is_empty() {
            return Ok(());
        }
        for problem in &problems {
            log::error!("{problem}");
        }
        Err(ResetError::Incomplete(problems.len()))
    }
}

/// From now on, the user can save something new. So the request must not count
/// any more, even if something else uses the file and it can't be deleted.
fn delete_request(file: &JsonFile, request: &mut Request) -> Result<(), JsonFileError> {
    if let Err(error) = fs::remove_file(file.path()) {
        log::warn!("Could not delete the request to reset the app: {error}");
        request.is_done = true;
        file.write(request)?;
    }
    Ok(())
}

fn saved_organization_ids(organizations_file: &JsonFile) -> Vec<OrganizationId> {
    let Ok(Some(json)) = organizations_file.read() else {
        return Vec::new();
    };
    let (saved, _) = SavedOrganizations::from_json(&json);
    let organizations = saved.organizations.iter();
    organizations
        .map(|organization| organization.organization_id)
        .chain(saved.removed_organization_ids)
        .collect()
}

fn delete_contents(folders: &[PathBuf], kept: [&Path; 4]) -> Vec<String> {
    folders
        .iter()
        .flat_map(|folder| delete_content(folder, kept))
        .collect()
}

/// Goes on after an error, because deleting the rest is better than nothing.
/// Returns a problem for each thing that is still there.
fn delete_content(folder: &Path, kept: [&Path; 4]) -> Vec<String> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => return vec![format!("Could not read {}: {error}", folder.display())],
    };
    let mut problems = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if kept.contains(&path.as_path()) {
            continue;
        }
        // This doesn't follow links, so what they lead to stays.
        let result = match entry.file_type() {
            Ok(file_type) if file_type.is_dir() => fs::remove_dir_all(&path),
            Ok(_) => fs::remove_file(&path),
            Err(error) => Err(error),
        };
        if let Err(error) = result {
            problems.push(format!("Could not delete {}: {error}", path.display()));
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use std::panic;

    use tempfile::TempDir;

    use super::*;

    fn no_pause() {}

    #[test]
    fn a_request_deletes_everything_once() {
        let folder = TempDir::new().unwrap();
        let [config, data, logs] = ["config", "data", "data/logs"].map(|name| {
            let path = folder.path().join(name);
            fs::create_dir_all(path.join("folder")).unwrap();
            fs::write(path.join("folder/file"), "").unwrap();
            fs::write(path.join("settings.json"), "{}").unwrap();
            path
        });
        let folders = [config.clone(), data.clone(), folder.path().join("missing")];
        let reset = Reset::new(&config);
        let organization_id = OrganizationId::generate();

        reset.finish(&folders, &logs, no_pause).unwrap();
        assert!(config.join("settings.json").exists());

        reset.request(&[organization_id]).unwrap();
        reset.finish(&folders, &logs, no_pause).unwrap();
        assert_eq!(names(&config), ["import.json", "organizations.json"]);
        // Otherwise, everything from zulip-desktop would come back.
        let import = JsonFile::new(config.join("import.json")).read();
        let import = ImportRecord::deserialize(import.unwrap().unwrap()).unwrap();
        assert!(import.is_complete());
        let saved = JsonFile::new(config.join("organizations.json")).read();
        let (saved, problems) = SavedOrganizations::from_json(&saved.unwrap().unwrap());
        assert_eq!(saved.removed_organization_ids, [organization_id]);
        assert_eq!(problems, [""; 0]);
        assert_eq!(names(&data), ["logs"]);
        assert!(logs.join("folder/file").exists());

        fs::write(config.join("settings.json"), "{}").unwrap();
        reset.finish(&folders, &logs, no_pause).unwrap();
        assert!(config.join("settings.json").exists());
    }

    #[test]
    fn a_damaged_request_forgets_no_login() {
        let folder = TempDir::new().unwrap();
        let config = folder.path().to_owned();
        let organization_id = OrganizationId::generate();
        let file = JsonFile::new(config.join("organizations.json"));
        file.write(&SavedOrganizations::after_reset(vec![organization_id]))
            .unwrap();
        fs::write(config.join("reset.json"), "{").unwrap();

        Reset::new(&config)
            .finish(std::slice::from_ref(&config), Path::new(""), no_pause)
            .unwrap();

        assert_eq!(names(&config), ["import.json", "organizations.json"]);
        assert_eq!(saved_organization_ids(&file), [organization_id]);
    }

    #[test]
    fn nothing_changes_if_the_request_cannot_be_changed() {
        let folder = TempDir::new().unwrap();
        let config = folder.path().to_owned();
        // A file can't replace a folder.
        fs::create_dir(config.join("reset.json")).unwrap();
        fs::write(config.join("organizations.json"), "mine").unwrap();

        Reset::new(&config)
            .finish(std::slice::from_ref(&config), Path::new(""), no_pause)
            .unwrap_err();

        let content = fs::read_to_string(config.join("organizations.json")).unwrap();
        assert_eq!(content, "mine");
    }

    #[test]
    fn it_tells_if_something_is_left() {
        let folder = TempDir::new().unwrap();
        let config = folder.path().join("config");
        // The app can't list what is in a file.
        let unreadable = folder.path().join("file");
        fs::write(&unreadable, "").unwrap();
        let reset = Reset::new(&config);
        reset.request(&[]).unwrap();
        fs::write(config.join("settings.json"), "{}").unwrap();

        let mut pauses = 0;
        let result = reset.finish(&[unreadable, config.clone()], Path::new(""), || pauses += 1);

        assert!(matches!(result, Err(ResetError::Incomplete(1))));
        assert_eq!(pauses, MOST_PASSES - 1);
        assert_eq!(names(&config), ["import.json", "organizations.json"]);
    }

    #[test]
    fn it_waits_until_a_file_can_be_deleted() {
        let folder = TempDir::new().unwrap();
        let config = folder.path().join("config");
        let busy = folder.path().join("busy");
        fs::write(&busy, "").unwrap();
        let reset = Reset::new(&config);
        reset.request(&[]).unwrap();

        reset
            .finish(std::slice::from_ref(&busy), Path::new(""), || {
                fs::remove_file(&busy).unwrap();
            })
            .unwrap();
    }

    #[test]
    fn a_reset_that_was_interrupted_goes_on_but_not_forever() {
        let folder = TempDir::new().unwrap();
        let config = folder.path().join("config");
        let busy = folder.path().join("busy");
        fs::write(&busy, "").unwrap();
        let reset = Reset::new(&config);
        let organization_id = OrganizationId::generate();
        reset.request(&[organization_id]).unwrap();
        let start_and_stop = || {
            let stop = panic::catch_unwind(|| {
                reset.finish(&[config.clone(), busy.clone()], Path::new(""), || {
                    panic::resume_unwind(Box::new("the app stops"));
                })
            });
            assert!(stop.is_err());
        };

        for start in 1..=MOST_STARTS {
            fs::write(config.join("settings.json"), "{}").unwrap();
            start_and_stop();
            assert!(!config.join("settings.json").exists());
            let is_over = start == MOST_STARTS;
            assert_eq!(config.join("reset.json").exists(), !is_over, "{start}");
        }
        let organizations_file = JsonFile::new(config.join("organizations.json"));
        assert_eq!(
            saved_organization_ids(&organizations_file),
            [organization_id]
        );
    }

    #[test]
    fn a_reset_that_is_over_deletes_nothing_more() {
        let folder = TempDir::new().unwrap();
        let settings = folder.path().join("settings.json");
        fs::write(&settings, "{}").unwrap();
        let reset = Reset::new(folder.path());
        let request = Request {
            is_done: true,
            ..Request::default()
        };
        reset.request_file().write(&request).unwrap();

        let folders = [folder.path().to_owned()];
        reset.finish(&folders, Path::new(""), no_pause).unwrap();

        assert_eq!(names(folder.path()), ["settings.json"]);
    }

    #[cfg(unix)]
    #[test]
    fn what_a_link_leads_to_stays() {
        let folder = TempDir::new().unwrap();
        let [config, other] = ["config", "other"].map(|name| {
            let path = folder.path().join(name);
            fs::create_dir(&path).unwrap();
            path
        });
        fs::write(other.join("file"), "").unwrap();
        std::os::unix::fs::symlink(&other, config.join("link")).unwrap();
        let reset = Reset::new(&config);

        reset.request(&[]).unwrap();
        reset
            .finish(std::slice::from_ref(&config), Path::new(""), no_pause)
            .unwrap();

        assert!(!config.join("link").exists());
        assert!(other.join("file").exists());
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}
