use std::{
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

use crate::{JsonFile, JsonFileError, SavedOrganizations};

/// A file that also other threads write. The newest content stays, whichever
/// thread gets to the disk first.
#[derive(Debug)]
pub(crate) struct LatestFile {
    file: JsonFile,
    /// The number of the newest content.
    newest: AtomicU64,
    /// What the app has written last. Locked while a thread writes, which can take
    /// long on a slow disk.
    written: Mutex<Option<SavedOrganizations>>,
}

impl LatestFile {
    pub(crate) const fn new(file: JsonFile) -> Self {
        Self {
            file,
            newest: AtomicU64::new(0),
            written: Mutex::new(None),
        }
    }

    pub(crate) fn path(&self) -> &Path {
        self.file.path()
    }

    /// Lets `write` write something newer than all before, unless the file already
    /// has it.
    pub(crate) fn write<E>(
        &self,
        saved: &SavedOrganizations,
        write: impl FnOnce(&JsonFile) -> Result<(), E>,
    ) -> Result<(), E> {
        self.next_number();
        self.write_new(&mut self.lock(), saved, write)
    }

    fn write_new<E>(
        &self,
        written: &mut Option<SavedOrganizations>,
        saved: &SavedOrganizations,
        write: impl FnOnce(&JsonFile) -> Result<(), E>,
    ) -> Result<(), E> {
        if written.as_ref() != Some(saved) {
            write(&self.file)?;
            *written = Some(saved.clone());
        }
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, Option<SavedOrganizations>> {
        self.written.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn next_number(&self) -> u64 {
        self.newest.fetch_add(1, Ordering::Relaxed) + 1
    }
}

/// The choice of an organization, to save without waiting for the disk.
#[derive(Debug)]
pub struct UnsavedChoice {
    file: Arc<LatestFile>,
    number: u64,
    saved: SavedOrganizations,
}

impl UnsavedChoice {
    pub(crate) fn new(file: Arc<LatestFile>, saved: SavedOrganizations) -> Self {
        let number = file.next_number();
        Self {
            file,
            number,
            saved,
        }
    }

    /// Writes the choice, unless something newer is or will be in the file.
    ///
    /// # Errors
    ///
    /// Returns an error if it can't be written.
    pub fn save(&self) -> Result<(), JsonFileError> {
        let file = &self.file;
        let mut written = file.lock();
        if file.newest.load(Ordering::Relaxed) == self.number {
            file.write_new(&mut written, &self.saved, |file| file.write(&self.saved))
        } else {
            Ok(())
        }
    }
}
