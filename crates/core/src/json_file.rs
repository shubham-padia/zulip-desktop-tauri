use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde::Serialize;
use serde_json::Value;
use tempfile::NamedTempFile;
use thiserror::Error;

const BYTE_ORDER_MARK: &[u8] = "\u{feff}".as_bytes();

/// A file of JSON that survives a crash while it is written, and that is never
/// deleted because it can't be read.
#[derive(Clone, Debug)]
pub struct JsonFile {
    path: PathBuf,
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

impl JsonFile {
    #[must_use]
    pub const fn new(path: PathBuf) -> Self {
        Self { path }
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

    /// Replaces the file, so that a reader sees either all of the old content
    /// or all of the new.
    ///
    /// # Errors
    ///
    /// Returns an error if the file can't be written. The old content stays.
    pub fn write(&self, value: &impl Serialize) -> Result<(), JsonFileError> {
        self.try_write(value).map_err(|error| self.io_error(error))
    }

    fn try_write(&self, value: &impl Serialize) -> io::Result<()> {
        // A rename is only atomic within one file system, so the temporary
        // file has to be beside the real one.
        let directory = self.path.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(directory)?;
        let mut file = NamedTempFile::new_in(directory)?;
        serde_json::to_writer_pretty(&mut file, value)?;
        file.write_all(b"\n")?;
        file.as_file().sync_all()?;
        file.persist(&self.path)?;
        Ok(())
    }

    /// Copies the file to a new name beside it, so that writing doesn't lose
    /// content that the app could not understand. Returns the path of the copy.
    ///
    /// # Errors
    ///
    /// Returns an error if the file can't be copied.
    pub fn back_up(&self) -> Result<PathBuf, JsonFileError> {
        self.try_back_up().map_err(|error| self.io_error(error))
    }

    fn try_back_up(&self) -> io::Result<PathBuf> {
        let mut source = File::open(&self.path)?;
        for number in 1_u32.. {
            let path = self.path.with_extension(format!("backup-{number}.json"));
            match File::create_new(&path) {
                Ok(mut backup) => {
                    io::copy(&mut source, &mut backup)?;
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
