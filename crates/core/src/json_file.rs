use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use serde::Serialize;
use serde_json::Value;
use tempfile::NamedTempFile;
use thiserror::Error;

use crate::replace_file;

const BYTE_ORDER_MARK: &[u8] = "\u{feff}".as_bytes();

/// A file of JSON that survives a crash while it is written, and that is never
/// deleted because it can't be read.
#[derive(Debug)]
pub struct JsonFile {
    path: PathBuf,
    /// Whether the file has content that the app could not understand, and there
    /// is no copy of it yet.
    needs_copy: AtomicBool,
}

#[derive(Debug, Error)]
pub enum JsonFileError {
    #[error("could not access {path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("{path} is not valid JSON: {source}")]
    Invalid {
        path: PathBuf,
        source: serde_json::Error,
    },
}

/// What was read from a file, and what could not be.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Loaded<T> {
    pub value: T,
    pub problems: Vec<String>,
    /// The copy that was made if there were problems. There is none if that
    /// failed, for example because the disk is full.
    pub backup: Option<PathBuf>,
}

impl JsonFile {
    #[must_use]
    pub const fn new(path: PathBuf) -> Self {
        Self {
            path,
            needs_copy: AtomicBool::new(false),
        }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reads the file. Returns `None` if there isn't one.
    ///
    /// # Errors
    ///
    /// Returns an error if the file exists and can't be read as JSON.
    pub fn read(&self) -> Result<Option<Value>, JsonFileError> {
        let text = match fs::read(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(self.io_error(error)),
        };
        // Some editors on Windows put this at the start, also in the file of an
        // administrator.
        let json = text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(&text);
        serde_json::from_slice(json)
            .map(Some)
            .map_err(|source| JsonFileError::Invalid {
                path: self.path.clone(),
                source,
            })
    }

    /// Reads the file with `parse`, which also returns what it could not
    /// understand. Returns `None` if there is no file.
    ///
    /// If anything was not understood, this makes a copy of the file, because
    /// the next write will replace it. If that fails, the next write tries again.
    ///
    /// # Errors
    ///
    /// Returns an error if the file can't be accessed. The app must not write to
    /// it then.
    pub fn load<T>(
        &self,
        parse: impl FnOnce(&Value) -> (T, Vec<String>),
    ) -> Result<Option<Loaded<T>>, JsonFileError> {
        let (json, damage) = match self.read() {
            Ok(None) => return Ok(None),
            Ok(Some(json)) => (json, None),
            Err(error @ JsonFileError::Invalid { .. }) => (Value::Null, Some(error.to_string())),
            Err(error) => return Err(error),
        };
        let (value, mut problems) = parse(&json);
        if let Some(damage) = damage {
            problems = vec![damage];
        }
        let backup = if problems.is_empty() {
            None
        } else {
            self.needs_copy.store(true, Ordering::Relaxed);
            // The app can start without a copy.
            self.back_up()
                .inspect_err(|error| log::error!("Could not make a copy: {error}"))
                .ok()
        };
        Ok(Some(Loaded {
            value,
            problems,
            backup,
        }))
    }

    /// Replaces the file, so that a reader sees either all of the old content
    /// or all of the new.
    ///
    /// # Errors
    ///
    /// Returns an error if the file can't be written. The old content stays.
    pub fn write(&self, value: &impl Serialize) -> Result<(), JsonFileError> {
        if self.needs_copy.load(Ordering::Relaxed) {
            self.back_up()?;
        }
        self.try_write(value).map_err(|error| self.io_error(error))
    }

    fn try_write(&self, value: &impl Serialize) -> io::Result<()> {
        // A rename is only atomic within one file system, so the temporary
        // file has to be beside the real one.
        let directory = self.path.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(directory)?;
        // On a network, each small write could take its own time.
        let mut json = serde_json::to_vec_pretty(value)?;
        json.push(b'\n');
        let mut file = NamedTempFile::new_in(directory)?;
        file.write_all(&json)?;
        file.as_file().sync_all()?;
        replace_file(file, &self.path)
    }

    /// Copies the file to a new name beside it, so that writing doesn't lose
    /// content that the app could not understand. Returns the path of the copy.
    ///
    /// # Errors
    ///
    /// Returns an error if the file can't be copied.
    pub fn back_up(&self) -> Result<PathBuf, JsonFileError> {
        let backup = self.try_back_up().map_err(|error| self.io_error(error))?;
        self.needs_copy.store(false, Ordering::Relaxed);
        Ok(backup)
    }

    fn try_back_up(&self) -> io::Result<PathBuf> {
        let mut source = File::open(&self.path)?;
        for number in 1_u32.. {
            let path = self.path.with_extension(format!("backup-{number}.json"));
            match File::create_new(&path) {
                Ok(mut backup) => {
                    if let Err(error) = io::copy(&mut source, &mut backup) {
                        // Otherwise, each start would leave a part of the file.
                        let _ = fs::remove_file(&path);
                        return Err(error);
                    }
                    return Ok(path);
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    fn io_error(&self, source: io::Error) -> JsonFileError {
        JsonFileError::Io {
            path: self.path.clone(),
            source,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tempfile::TempDir;

    use super::*;

    fn json_file() -> (TempDir, JsonFile) {
        let directory = TempDir::new().unwrap();
        let file = JsonFile::new(directory.path().join("config/settings.json"));
        (directory, file)
    }

    fn file_names(file: &JsonFile) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(file.path().parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_missing_file_is_not_an_error() {
        let (_directory, file) = json_file();

        assert!(file.read().unwrap().is_none());
    }

    #[test]
    fn it_reads_what_it_wrote() {
        let (_directory, file) = json_file();

        file.write(&json!({"silent": true})).unwrap();
        file.write(&json!({"silent": false})).unwrap();

        assert_eq!(file.read().unwrap(), Some(json!({"silent": false})));
        assert_eq!(file_names(&file), ["settings.json"]);
    }

    #[test]
    fn a_failed_write_keeps_the_old_content() {
        struct Unwritable;
        impl Serialize for Unwritable {
            fn serialize<S: serde::Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
                Err(serde::ser::Error::custom("cannot be written"))
            }
        }
        let (_directory, file) = json_file();
        file.write(&json!({"silent": true})).unwrap();

        assert!(matches!(
            file.write(&Unwritable),
            Err(JsonFileError::Io { .. })
        ));

        assert_eq!(file.read().unwrap(), Some(json!({"silent": true})));
        assert_eq!(file_names(&file), ["settings.json"]);
    }

    #[test]
    fn a_damaged_file_is_reported_and_kept() {
        let (_directory, file) = json_file();
        file.write(&json!({})).unwrap();
        fs::write(file.path(), r#"{"silent": tr"#).unwrap();

        assert!(matches!(file.read(), Err(JsonFileError::Invalid { .. })));

        assert_eq!(fs::read_to_string(file.path()).unwrap(), r#"{"silent": tr"#);
    }

    fn parse(json: &Value) -> (bool, Vec<String>) {
        match &json["silent"] {
            Value::Bool(silent) => (*silent, vec![]),
            _ => (false, vec!["silent is not valid".to_owned()]),
        }
    }

    #[test]
    fn loading_a_valid_file_makes_no_copy() {
        let (_directory, file) = json_file();
        assert_eq!(file.load(parse).unwrap(), None);

        file.write(&json!({"silent": true})).unwrap();

        assert_eq!(
            file.load(parse).unwrap(),
            Some(Loaded {
                value: true,
                problems: vec![],
                backup: None
            })
        );
        assert_eq!(file_names(&file), ["settings.json"]);
    }

    #[test]
    fn loading_an_invalid_value_makes_a_copy() {
        let (_directory, file) = json_file();
        file.write(&json!({"silent": "yes"})).unwrap();

        let loaded = file.load(parse).unwrap().unwrap();

        assert_eq!(loaded.problems, ["silent is not valid"]);
        assert!(
            fs::read_to_string(loaded.backup.unwrap())
                .unwrap()
                .contains("yes")
        );
    }

    #[test]
    fn loading_a_damaged_file_makes_a_copy() {
        let (_directory, file) = json_file();
        file.write(&json!({})).unwrap();
        fs::write(file.path(), r#"{"silent": tr"#).unwrap();

        let loaded = file.load(parse).unwrap().unwrap();

        assert!(!loaded.value);
        assert_eq!(loaded.problems.len(), 1);
        assert!(loaded.problems[0].contains("is not valid JSON"));
        assert_eq!(
            fs::read_to_string(loaded.backup.unwrap()).unwrap(),
            r#"{"silent": tr"#
        );
    }

    #[test]
    fn a_damaged_file_that_cannot_be_copied_is_not_replaced() {
        let directory = TempDir::new().unwrap();
        // The name of a copy is longer, which no system allows.
        let name = format!("{}.json", "a".repeat(250));
        let file = JsonFile::new(directory.path().join(name));
        fs::write(file.path(), r#"{"silent": tr"#).unwrap();

        let loaded = file.load(parse).unwrap().unwrap();
        assert!(!loaded.value);
        assert_eq!(loaded.problems.len(), 1);
        assert_eq!(loaded.backup, None);

        assert!(file.write(&json!({"silent": true})).is_err());
        assert_eq!(fs::read_to_string(file.path()).unwrap(), r#"{"silent": tr"#);
    }

    #[test]
    fn a_file_that_cannot_be_accessed_is_an_error() {
        let directory = TempDir::new().unwrap();
        let file = JsonFile::new(directory.path().to_owned());

        assert!(matches!(file.load(parse), Err(JsonFileError::Io { .. })));
    }

    #[test]
    fn a_backup_never_replaces_another() {
        let (_directory, file) = json_file();
        file.write(&json!({"silent": true})).unwrap();
        let first = file.back_up().unwrap();
        file.write(&json!({"silent": false})).unwrap();
        let second = file.back_up().unwrap();

        assert!(fs::read_to_string(first).unwrap().contains("true"));
        assert!(fs::read_to_string(second).unwrap().contains("false"));
        assert_eq!(
            file_names(&file),
            [
                "settings.backup-1.json",
                "settings.backup-2.json",
                "settings.json"
            ]
        );
    }
}
