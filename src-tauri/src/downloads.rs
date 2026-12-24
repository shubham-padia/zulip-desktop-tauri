//! Saves the files that the user downloads.

use std::{
    collections::HashMap,
    ffi::OsStr,
    fs, future, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde::Serialize;
use serde_json::json;
use tauri::{AppHandle, Manager, async_runtime, webview::DownloadEvent};
use tauri_plugin_dialog::FileDialogBuilder;
use tauri_plugin_opener::reveal_item_in_dir;
use tempfile::{NamedTempFile, TempPath};
use tokio::sync::OwnedMutexGuard;
use ts_rs::TS;
use zulip_desktop_core::{
    Destination, DownloadSource, Downloads, EndedDownload, OrganizationId, RateLimit, Settings,
    StateError, asks_where_to_save, is_uploaded_file, rename_file, reserve_path, safe_file_name,
    upload_behind_login,
};

use crate::{
    app_state::{self, AppState, lock},
    dialogs,
    i18n::{tr, tr_with},
    notifications::{self, Notification, Outcome, Topic},
    opener,
    pages::PageLayout,
    questioned_downloads, temporary, unsaved,
};

const PAUSE_AFTER_REFUSAL: Duration = Duration::from_secs(3);
/// How many files a page can save in this time without a question. Otherwise a
/// server could fill the folder with files, such as programs.
const MAXIMUM_UNASKED: usize = 10;
const UNASKED_SECONDS: u64 = 60;

#[derive(Default)]
pub(crate) struct DownloadsState {
    downloads: Mutex<Downloads>,
    /// An organization that has a dialog open keeps its lock until the user
    /// closes it. So a page can't cover the screen with dialogs.
    dialogs: Mutex<HashMap<OrganizationId, Arc<DialogLock>>>,
    /// When pages last saved a file without a question.
    unasked: Mutex<RateLimit<MAXIMUM_UNASKED, UNASKED_SECONDS>>,
    /// When the user was last told that a download failed.
    last_notices: Mutex<HashMap<OrganizationId, Instant>>,
}

type DialogLock = tokio::sync::Mutex<LastRefusal>;

/// When the user last didn't want a file.
#[derive(Default)]
struct LastRefusal(Option<Instant>);

impl LastRefusal {
    /// Whether a page may ask about another file. Without a pause, a page that
    /// asks again and again would leave the user no time to go elsewhere.
    fn may_ask(&self, now: Instant) -> bool {
        self.0
            .is_none_or(|last| now.duration_since(last) >= PAUSE_AFTER_REFUSAL)
    }
}

fn dialog_lock(app: &AppHandle, organization_id: OrganizationId) -> Arc<DialogLock> {
    let state = app.state::<DownloadsState>();
    Arc::clone(lock(&state.dialogs).entry(organization_id).or_default())
}

/// Waits until no other dialog of an organization is open.
async fn wait_for_turn(
    app: &AppHandle,
    organization_id: OrganizationId,
) -> OwnedMutexGuard<LastRefusal> {
    dialog_lock(app, organization_id).lock_owned().await
}

/// Returns `None` if a page may not ask where to save a file now.
fn take_turn(
    app: &AppHandle,
    organization_id: OrganizationId,
) -> Option<OwnedMutexGuard<LastRefusal>> {
    let turn = dialog_lock(app, organization_id).try_lock_owned().ok()?;
    turn.may_ask(Instant::now()).then_some(turn)
}

/// Where downloads go, for the settings page.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, TS)]
#[ts(export)]
pub(crate) struct DownloadsFolder {
    path: PathBuf,
    /// Whether nothing can be saved there now. Downloads then go to the
    /// system's folder.
    is_missing: bool,
}

/// Returns `None` if the user has no home folder, and has not chosen another
/// one.
pub(crate) fn find_folder(app: &AppHandle) -> Option<DownloadsFolder> {
    let chosen = app.state::<AppState>().settings().downloads_folder;
    let path = chosen.or_else(|| system_folder(app).ok())?;
    let is_missing = !is_usable(&path);
    Some(DownloadsFolder { path, is_missing })
}

/// Asks for another folder. Nothing changes if the user cancels.
pub(crate) async fn choose_folder(app: &AppHandle) -> Result<(), StateError> {
    let folder = find_folder(app);
    let answer = dialogs::choose_path(
        app,
        |dialog| match folder {
            Some(folder) => dialog.set_directory(folder.path),
            None => dialog,
        },
        FileDialogBuilder::pick_folder,
    );
    let Some(folder) = answer.await else {
        return Ok(());
    };
    unsaved::attempt(app, move |app| {
        app_state::change(app, |state| {
            state.change_setting("downloads_folder", json!(folder))
        })
    })
}

/// Handles a download in the page of an organization. Returns whether the web
/// view may go on with it.
pub(crate) fn handle_in_page(
    app: &AppHandle,
    organization_id: OrganizationId,
    event: DownloadEvent<'_>,
) -> bool {
    if let DownloadEvent::Requested { url, destination } = &event
        && app
            .state::<PageLayout>()
            .is_or_was_just_shown(organization_id, Instant::now())
    {
        let source = DownloadSource {
            organization_id,
            url: url.clone(),
        };
        if questioned_downloads::take_over(app, &source, &file_name(destination)) {
            lock(&app.state::<DownloadsState>().downloads).refuse(source);
            return false;
        }
    }
    handle(app, organization_id, event)
}

/// Handles a download with the login of an organization.
pub(crate) fn handle(
    app: &AppHandle,
    organization_id: OrganizationId,
    event: DownloadEvent<'_>,
) -> bool {
    let source = |url| DownloadSource {
        organization_id,
        url,
    };
    match event {
        DownloadEvent::Requested { url, destination } => {
            let source = source(url);
            let mut name = file_name(destination);
            let upload = find_upload_behind_login(app, &source, &name);
            let result = if let Some(upload) = upload {
                log::warn!("Ignored a login page that came instead of a file");
                name = upload;
                Ok(false)
            } else {
                start(app, source.clone(), destination)
            };
            if let Err(error) = &result {
                log::error!("Could not start a download: {error}");
                report_failure(app, organization_id, &name);
            } else if let Ok(false) = result {
                explain_refusal(app, &source, &name);
            }
            let is_accepted = result.unwrap_or_default();
            if !is_accepted {
                lock(&app.state::<DownloadsState>().downloads).refuse(source);
            }
            is_accepted
        }
        DownloadEvent::Finished { url, path, success } => {
            end(app, &source(url), path.as_deref(), success);
            true
        }
        _ => true,
    }
}

/// Whether the web view should go on with a file.
#[cfg(target_os = "linux")]
pub(crate) fn is_wanted(app: &AppHandle, file: &Path) -> bool {
    lock(&app.state::<DownloadsState>().downloads).is_wanted(file)
}

fn find_upload_behind_login(
    app: &AppHandle,
    source: &DownloadSource,
    suggested_name: &str,
) -> Option<String> {
    app.state::<AppState>().read(|state| {
        let organization = state.organizations().get(source.organization_id)?;
        upload_behind_login(&organization.url, &source.url, suggested_name)
    })
}

/// Takes note of how long a file is that a web view started to write.
#[cfg(target_os = "linux")]
pub(crate) fn expect_size(app: &AppHandle, file: &Path, size: u64) {
    lock(&app.state::<DownloadsState>().downloads).expect_size(file, size);
}

/// Tells the user that a file which they probably clicked doesn't come. The user
/// can have switched to another organization before the server answered.
fn explain_refusal(app: &AppHandle, source: &DownloadSource, file_name: &str) {
    let organization_id = source.organization_id;
    let may_notify = app.state::<AppState>().settings().may_notify();
    if !may_notify {
        return;
    }
    let is_upload = app.state::<AppState>().read(|state| {
        let organization = state.organizations().get(organization_id);
        organization.is_some_and(|organization| is_uploaded_file(&organization.url, &source.url))
    });
    let state = app.state::<DownloadsState>();
    if is_upload && !lock(&state.downloads).has(source) {
        report_failure(app, organization_id, file_name);
    }
}

/// Tells the user that a download failed. If many fail at once, the user only
/// hears of the first, because a page can make them fail.
///
/// A page can cause this at any time, also while the user is elsewhere. So this
/// is no dialog, which would cover the screen.
pub(crate) fn report_failure(app: &AppHandle, organization_id: OrganizationId, file_name: &str) {
    let state = app.state::<DownloadsState>();
    let now = Instant::now();
    let last = lock(&state.last_notices).insert(organization_id, now);
    if last.is_some_and(|last| now.duration_since(last) < PAUSE_AFTER_REFUSAL) {
        return;
    }
    let notification = Notification {
        title: tr("Download failed"),
        // The user reads this as the name of the file, as they do in a folder.
        body: safe_file_name(file_name),
        topic: Topic::Download,
        picture: None,
    };
    let app = app.clone();
    async_runtime::spawn(async move {
        notifications::show(&app, notification, future::pending()).await;
    });
}

/// Returns whether the page may download this now.
///
/// `file` holds the name that the server suggests, and receives the path to
/// write to. If the system's folder has a file with that name, wry has added a
/// number to it, which stays because it could also be from the server.
fn start(app: &AppHandle, source: DownloadSource, file: &mut PathBuf) -> tauri::Result<bool> {
    let name = file_name(file);
    let organization_id = source.organization_id;
    let is_expected = app
        .state::<PageLayout>()
        .is_or_was_just_shown(organization_id, Instant::now());
    let found = app.state::<AppState>().read(|state| {
        let organization = state.organizations().get(organization_id)?;
        let settings = state.settings().settings;
        let asks = asks_where_to_save(&settings, &organization.url, &source.url);
        is_expected.then_some((settings, asks))
    });
    let Some((settings, asks)) = found else {
        log::warn!("Ignored a download of a page that the user doesn't see");
        return Ok(false);
    };
    let folder = folder(app, &settings)?;
    let asks = asks
        || !is_usable(&folder)
        || !lock(&app.state::<DownloadsState>().unasked).allows(organization_id, Instant::now());
    let turn = if asks {
        let Some(turn) = take_turn(app, organization_id) else {
            log::warn!("Ignored a download, because the page asks for too many");
            return Ok(false);
        };
        Some(turn)
    } else {
        None
    };

    // The file stays here until it is complete and the user has said where to
    // save it. A page can close, or the app can stop, before that.
    let folder_for_now = temporary::folder(app, "downloads")?;

    let suggestion = {
        let state = app.state::<DownloadsState>();
        let mut downloads = lock(&state.downloads);
        *file = downloads.unused_path(&folder_for_now, &name);
        let destination = if turn.is_some() {
            Destination::Unknown
        } else {
            Destination::Folder {
                folder: folder.clone(),
                name: name.clone(),
            }
        };
        downloads.start(source, file.clone(), destination);
        downloads.unused_path(&folder, &name)
    };
    if let Some(turn) = turn {
        let app = app.clone();
        let file = file.clone();
        async_runtime::spawn(async move {
            ask_for_destination(&app, organization_id, turn, &file, &suggestion).await;
        });
    }
    Ok(true)
}

/// Where to save files now.
fn folder(app: &AppHandle, settings: &Settings) -> tauri::Result<PathBuf> {
    match &settings.downloads_folder {
        // It can be on a disk that isn't connected.
        Some(folder) if is_usable(folder) => Ok(folder.clone()),
        _ => system_folder(app),
    }
}

/// A small Linux system often has no folder for downloads, or doesn't say which
/// one it is. Browsers then use this one too.
fn system_folder(app: &AppHandle) -> tauri::Result<PathBuf> {
    let paths = app.path();
    let folder = paths
        .download_dir()
        .or_else(|_| paths.home_dir().map(|home| home.join("Downloads")))?;
    if let Err(error) = fs::create_dir_all(&folder) {
        log::warn!("Could not create the folder for downloads: {error}");
    }
    Ok(folder)
}

/// Where to save a file that the app itself makes.
pub(crate) fn unused_path(app: &AppHandle, name: &str) -> tauri::Result<PathBuf> {
    let settings = app.state::<AppState>().settings();
    let folder = folder(app, &settings)?;
    let state = app.state::<DownloadsState>();
    Ok(lock(&state.downloads).unused_path(&folder, name))
}

fn is_usable(folder: &Path) -> bool {
    NamedTempFile::new_in(folder).is_ok()
}

async fn ask_for_destination(
    app: &AppHandle,
    organization_id: OrganizationId,
    mut turn: OwnedMutexGuard<LastRefusal>,
    file: &Path,
    suggestion: &Path,
) {
    let destination = if let Some(path) = ask(app, suggestion).await {
        Destination::Path(path)
    } else {
        *turn = LastRefusal(Some(Instant::now()));
        Destination::Nowhere
    };
    drop(turn);
    let state = app.state::<DownloadsState>();
    let download = lock(&state.downloads).choose(file, destination);
    if let Some(download) = download {
        settle(app, organization_id, download).await;
    }
}

/// Asks where to save a file, and suggests a path. Returns `None` if the user
/// doesn't want the file.
async fn ask(app: &AppHandle, suggestion: &Path) -> Option<PathBuf> {
    let name = file_name(suggestion);
    let folder = suggestion.parent();
    dialogs::choose_path(
        app,
        |dialog| {
            let dialog = dialog.set_file_name(name);
            match folder {
                Some(folder) => dialog.set_directory(folder),
                None => dialog,
            }
        },
        FileDialogBuilder::save_file,
    )
    .await
}

fn end(app: &AppHandle, source: &DownloadSource, file: Option<&Path>, is_success: bool) {
    let organization_id = source.organization_id;
    let downloads = lock(&app.state::<DownloadsState>().downloads).end(source, file, is_success);
    for download in downloads {
        let app = app.clone();
        async_runtime::spawn(async move { settle(&app, organization_id, download).await });
    }
}

/// Finishes a download, and tells the user how it ended.
async fn settle(app: &AppHandle, organization_id: OrganizationId, download: EndedDownload) {
    match download {
        EndedDownload::Save { file, destination } => {
            save(app, organization_id, file, destination).await;
        }
        EndedDownload::SaveIn { file, folder, name } => {
            let suggestion = folder.join(&name);
            let from = file.clone();
            match run_blocking(move || move_into(&from, &folder, &name)).await {
                Ok(destination) => notify(app, destination).await,
                Err(error) => match ask_again(app, organization_id, &suggestion, &error).await {
                    Some(destination) => save(app, organization_id, file, destination).await,
                    None => delete(&file),
                },
            }
        }
        EndedDownload::Unwanted { file } => delete(&file),
        EndedDownload::Failed { file, destination } => {
            log::warn!("A download failed");
            delete(&file);
            report_failure(app, organization_id, &file_name(&destination));
        }
    }
}

/// Moves a file to where the user wants it. If that fails, asks for another
/// place, because the user would have to download the file again.
async fn save(
    app: &AppHandle,
    organization_id: OrganizationId,
    file: PathBuf,
    mut destination: PathBuf,
) {
    loop {
        let paths = (file.clone(), destination.clone());
        let result = run_blocking(move || move_file(&paths.0, &paths.1)).await;
        let Err(error) = result else {
            return notify(app, destination).await;
        };
        match ask_again(app, organization_id, &destination, &error).await {
            Some(path) => destination = path,
            None => return delete(&file),
        }
    }
}

/// Asks for another place after `destination` didn't work.
async fn ask_again(
    app: &AppHandle,
    organization_id: OrganizationId,
    destination: &Path,
    error: &io::Error,
) -> Option<PathBuf> {
    log::error!("Could not save a download: {error}");
    let _turn = wait_for_turn(app, organization_id).await;
    dialogs::show_error(
        app,
        &tr_with(
            "Couldn't save {file_name}: {error}. Choose another place.",
            &[
                ("file_name", &file_name(destination)),
                ("error", &error.to_string()),
            ],
        ),
    )
    .await;
    ask(app, destination).await
}

async fn notify(app: &AppHandle, file: PathBuf) {
    let notification = Notification {
        title: tr("Download complete"),
        body: tr_with(
            "Click to show {file_name} in its folder.",
            &[("file_name", &file_name(&file))],
        ),
        topic: Topic::Download,
        picture: None,
    };
    let outcome = notifications::show(app, notification, future::pending()).await;
    if matches!(outcome, Outcome::Clicked { .. }) {
        show_in_folder(&file);
    }
}

/// Selects the file in the user's file manager. Not every one on Linux can do
/// that, but each can open the folder.
pub(crate) fn show_in_folder(file: &Path) {
    let Err(error) = reveal_item_in_dir(file) else {
        return;
    };
    log::warn!("Could not select a file in its folder: {error}");
    if let Some(folder) = file.parent()
        && let Err(error) = opener::open(folder)
    {
        log::error!("Could not open the folder of a file: {error}");
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_default(OsStr::to_string_lossy)
        .into_owned()
}

/// Runs work on files, because copying a large one to another disk takes a
/// while.
async fn run_blocking<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    async_runtime::spawn_blocking(work)
        .await
        .unwrap_or_else(|error| Err(io::Error::other(error)))
}

fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    if rename_file(from, to).is_ok() {
        return Ok(());
    }
    let copy = copy_to_disk_of(to.parent().unwrap_or(Path::new(".")), from)?;
    rename_file(&copy, to)?;
    delete(from);
    Ok(())
}

/// Moves a file under a name that isn't used yet, and returns its new path.
fn move_into(from: &Path, folder: &Path, name: &str) -> io::Result<PathBuf> {
    let destination = reserve_path(folder, name)?;
    if rename_file(from, &destination).is_ok() {
        return Ok(destination);
    }
    // The user must not see the empty file during the copy.
    delete(&destination);
    let copy = copy_to_disk_of(folder, from)?;
    let destination = reserve_path(folder, name)?;
    rename_file(&copy, &destination).inspect_err(|_| delete(&destination))?;
    delete(from);
    Ok(destination)
}

/// A file can't be renamed to a path on another disk. Under its own name, a
/// copy that stops halfway would look complete.
fn copy_to_disk_of(folder: &Path, file: &Path) -> io::Result<TempPath> {
    let copy = NamedTempFile::new_in(folder)?.into_temp_path();
    fs::copy(file, &copy)?;
    Ok(copy)
}

fn delete(file: &Path) {
    if let Err(error) = fs::remove_file(file)
        && error.kind() != io::ErrorKind::NotFound
    {
        log::error!("Could not delete a download: {error}");
    }
}

/// Stops the downloads of a page that closes.
pub(crate) fn cancel(app: &AppHandle, organization_id: OrganizationId) {
    let files = lock(&app.state::<DownloadsState>().downloads).cancel(organization_id);
    for file in files {
        delete(&file);
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn a_page_waits_before_it_asks_again() {
        let now = Instant::now();
        assert!(LastRefusal::default().may_ask(now));

        let refusal = LastRefusal(Some(now));
        assert!(!refusal.may_ask(now + Duration::from_secs(1)));
        assert!(refusal.may_ask(now + Duration::from_secs(3)));
    }

    #[test]
    fn a_file_moves_over_the_one_that_the_user_chose_to_replace() {
        let folder = TempDir::new().unwrap();
        let [from, to] = ["1", "report.pdf"].map(|name| folder.path().join(name));
        fs::write(&from, "new").unwrap();
        fs::write(&to, "old").unwrap();

        move_file(&from, &to).unwrap();
        move_file(&to, &to).unwrap();

        assert_eq!(fs::read_to_string(to).unwrap(), "new");
        assert!(!from.exists());
    }

    #[test]
    fn a_file_that_cannot_move_stays() {
        let folder = TempDir::new().unwrap();
        let file = folder.path().join("1");
        fs::write(&file, "new").unwrap();

        move_file(&file, &folder.path().join("missing/report.pdf")).unwrap_err();

        assert_eq!(fs::read_to_string(file).unwrap(), "new");
    }

    #[test]
    fn a_file_moves_without_replacing_another() {
        let folder = TempDir::new().unwrap();
        let from = folder.path().join("unfinished");
        for expected in ["a.pdf", "a (1).pdf"] {
            fs::write(&from, expected).unwrap();
            let destination = move_into(&from, folder.path(), "a.pdf").unwrap();
            assert_eq!(destination, folder.path().join(expected));
            assert_eq!(fs::read_to_string(destination).unwrap(), expected);
            assert!(!from.exists());
        }
    }

    #[test]
    fn a_file_that_cannot_move_leaves_nothing_behind() {
        let folder = TempDir::new().unwrap();

        assert!(move_into(Path::new("missing"), folder.path(), "a.pdf").is_err());

        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
    }
}
