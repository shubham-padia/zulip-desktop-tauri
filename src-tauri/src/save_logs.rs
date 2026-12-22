//! Saves everything that helps to find a problem in one file.

use std::{
    env::consts::ARCH,
    error::Error,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde_json::to_vec_pretty;
use tauri::{AppHandle, Manager, async_runtime};
use tauri_plugin_opener::reveal_item_in_dir;
use zip::{ZipWriter, write::SimpleFileOptions};

use crate::{
    app_state::{AppState, lock},
    dialogs, downloads,
    i18n::tr,
    platform,
};

/// The last file that was saved.
#[derive(Default)]
pub(crate) struct SavedLogs(Mutex<Option<PathBuf>>);

/// Saves the file with the user's downloads. The user can look at it before
/// sending it to anyone.
pub(crate) async fn save(app: &AppHandle) -> Result<(), String> {
    let result = {
        let app = app.clone();
        // An error can't move to another thread.
        async_runtime::spawn_blocking(move || try_save(&app).map_err(|error| error.to_string()))
            .await
            .map_err(|error| error.to_string())
            .flatten()
    };
    if let Err(error) = &result {
        log::error!("Could not save the logs: {error}");
    }
    *lock(&app.state::<SavedLogs>().0) = Some(result?);
    Ok(())
}

/// Shows the last saved file in its folder.
pub(crate) fn show(app: &AppHandle) {
    let file = lock(&app.state::<SavedLogs>().0).clone();
    if let Some(file) = file
        && let Err(error) = reveal_item_in_dir(file)
    {
        log::error!("Could not show the logs in their folder: {error}");
    }
}

/// Does both for the menu, which has no place for the result.
pub(crate) fn save_and_show(app: &AppHandle) {
    let app = app.clone();
    async_runtime::spawn(async move {
        match save(&app).await {
            Ok(()) => show(&app),
            // The log says why.
            Err(_) => dialogs::show_error(&app, &tr("Couldn't save the logs.")).await,
        }
    });
}

fn try_save(app: &AppHandle) -> Result<PathBuf, Box<dyn Error>> {
    let settings = app
        .state::<AppState>()
        .read(|state| state.settings().settings.without_proxy());
    let file = downloads::unused_path(app, "Zulip logs.zip")?;
    let about = format!(
        "Zulip {}\n{} ({ARCH})\n",
        app.package_info().version,
        platform::user_agent(),
    );
    let logs = app.path().app_log_dir()?;
    let texts = [
        ("about.txt", about.into_bytes()),
        ("settings.json", to_vec_pretty(&settings)?),
    ];
    if let Err(error) = write_zip(File::create_new(&file)?, &texts, &logs) {
        // This can fail too, for example if the disk is gone.
        let _ = fs::remove_file(&file);
        return Err(error.into());
    }
    Ok(file)
}

/// Writes the texts, and all files that are directly in `logs`.
fn write_zip(file: File, texts: &[(&str, Vec<u8>)], logs: &Path) -> io::Result<()> {
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();
    for (name, content) in texts {
        zip.start_file(*name, options)?;
        zip.write_all(content)?;
    }
    for entry in fs::read_dir(logs)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            zip.start_file(entry.file_name().to_string_lossy(), options)?;
            io::copy(&mut File::open(entry.path())?, &mut zip)?;
        }
    }
    zip.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use tempfile::TempDir;
    use zip::ZipArchive;

    use super::*;

    #[test]
    fn the_file_has_the_logs_and_what_the_app_adds() {
        let folder = TempDir::new().unwrap();
        let logs = folder.path().join("logs");
        fs::create_dir_all(logs.join("not a log")).unwrap();
        fs::write(logs.join("Zulip.log"), "It broke.").unwrap();
        let path = folder.path().join("logs.zip");

        let texts = [("about.txt", b"Zulip 6".to_vec())];
        write_zip(File::create_new(&path).unwrap(), &texts, &logs).unwrap();

        let mut zip = ZipArchive::new(File::open(path).unwrap()).unwrap();
        assert_eq!(zip.len(), 2);
        for (name, expected) in [("about.txt", "Zulip 6"), ("Zulip.log", "It broke.")] {
            let mut content = String::new();
            let mut file = zip.by_name(name).unwrap();
            file.read_to_string(&mut content).unwrap();
            assert_eq!(content, expected);
        }
    }
}
