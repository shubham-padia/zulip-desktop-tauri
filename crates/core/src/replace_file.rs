use std::{fs, io, path::Path, thread, time::Duration};

use tempfile::{NamedTempFile, PersistError};

/// Together 630 milliseconds.
const PAUSES: [Duration; 6] = [
    Duration::from_millis(10),
    Duration::from_millis(20),
    Duration::from_millis(40),
    Duration::from_millis(80),
    Duration::from_millis(160),
    Duration::from_millis(320),
];

/// Moves a complete file to its place, where it can replace an older one.
///
/// On Windows, virus scanners and search tools open a file for a moment when it
/// changes, and nobody can move or replace it until they are done. So this
/// tries again for a while. It blocks the thread.
///
/// # Errors
///
/// Returns an error if the file can't be moved. The older one stays.
pub fn replace_file(file: NamedTempFile, path: &Path) -> io::Result<()> {
    move_with(
        file,
        |file| {
            let result = file.persist(path).map(drop);
            result.map_err(|PersistError { error, file }| (error, file))
        },
        is_locked,
    )
}

/// The same for any file. Its place can only be on the same disk.
///
/// # Errors
///
/// Returns an error if the file can't be moved. The older one stays.
pub fn rename_file(from: &Path, to: &Path) -> io::Result<()> {
    move_with(
        (),
        |()| fs::rename(from, to).map_err(|error| (error, ())),
        is_locked,
    )
}

/// Each attempt gets the file, and gives it back if it fails.
fn move_with<F>(
    mut file: F,
    mut move_file: impl FnMut(F) -> Result<(), (io::Error, F)>,
    is_locked: impl Fn(&io::Error) -> bool,
) -> io::Result<()> {
    for pause in PAUSES {
        match move_file(file) {
            Err((error, same_file)) if is_locked(&error) => file = same_file,
            result => return result.map_err(|(error, _)| error),
        }
        thread::sleep(pause);
    }
    move_file(file).map_err(|(error, _)| error)
}

fn is_locked(error: &io::Error) -> bool {
    cfg!(windows) && is_locked_on_windows(error)
}

/// What Windows answers while another program has one of the files open.
fn is_locked_on_windows(error: &io::Error) -> bool {
    const ERROR_ACCESS_DENIED: i32 = 5;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    const ERROR_LOCK_VIOLATION: i32 = 33;

    matches!(
        error.raw_os_error(),
        Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
    )
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    /// Fails with each of the codes of Windows before it moves the file. Returns
    /// the result, how often it was tried, and the content in the end.
    fn replace_after(codes: &[i32]) -> (io::Result<()>, usize, String) {
        let folder = TempDir::new().unwrap();
        let path = folder.path().join("settings.json");
        fs::write(&path, "old").unwrap();
        let file = NamedTempFile::new_in(folder.path()).unwrap();
        fs::write(file.path(), "new").unwrap();
        let mut codes = codes.iter();
        let mut try_count = 0;

        let result = move_with(
            file,
            |file| {
                try_count += 1;
                match codes.next() {
                    Some(code) => Err((io::Error::from_raw_os_error(*code), file)),
                    None => fs::rename(file.path(), &path).map_err(|error| (error, file)),
                }
            },
            is_locked_on_windows,
        );

        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
        (result, try_count, fs::read_to_string(path).unwrap())
    }

    #[test]
    fn it_waits_until_another_program_has_closed_the_file() {
        let (result, try_count, content) = replace_after(&[5, 32, 33]);

        result.unwrap();
        assert_eq!((try_count, content.as_str()), (4, "new"));
    }

    #[test]
    fn a_file_with_a_name_can_replace_another_one() {
        let folder = TempDir::new().unwrap();
        let [from, to] = ["a.pdf", "b.pdf"].map(|name| folder.path().join(name));
        fs::write(&from, "new").unwrap();
        fs::write(&to, "old").unwrap();

        rename_file(&from, &to).unwrap();
        assert_eq!(fs::read_to_string(&to).unwrap(), "new");
        assert!(!from.exists());

        let error = rename_file(&from, &to).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn it_gives_up_if_the_file_stays_locked() {
        let (result, _, content) = replace_after(&[5; 100]);

        assert_eq!(result.unwrap_err().raw_os_error(), Some(5));
        assert_eq!(content, "old");
    }

    #[test]
    fn it_does_not_wait_for_anything_else() {
        const ERROR_DISK_FULL: i32 = 112;

        let (result, try_count, content) = replace_after(&[ERROR_DISK_FULL]);

        assert_eq!(result.unwrap_err().raw_os_error(), Some(ERROR_DISK_FULL));
        assert_eq!((try_count, content.as_str()), (1, "old"));
    }

    #[cfg(windows)]
    #[test]
    fn it_replaces_a_file_that_was_open() {
        use std::os::windows::fs::OpenOptionsExt;

        const FILE_SHARE_READ: u32 = 1;

        let folder = TempDir::new().unwrap();
        let path = folder.path().join("settings.json");
        fs::write(&path, "old").unwrap();
        let file = NamedTempFile::new_in(folder.path()).unwrap();
        fs::write(file.path(), "new").unwrap();
        let reader = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&path)
            .unwrap();
        let scanner = thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            drop(reader);
        });

        replace_file(file, &path).unwrap();

        scanner.join().unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), "new");
    }
}
