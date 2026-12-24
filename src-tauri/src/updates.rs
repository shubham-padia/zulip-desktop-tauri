//! Finds, downloads and installs new versions of the app.
//!
//! Only releases can update themselves. The release workflow adds the address
//! of the updates and the key that signs them to the app's configuration.

use std::{
    error::Error,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    str::FromStr,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use serde::Deserialize;
use tauri::{
    AppHandle, Config, Manager, RESTART_EXIT_CODE, Url,
    async_runtime::{self, Mutex as AsyncMutex},
};
use tauri_plugin_updater::{Update, UpdaterExt};
use tempfile::NamedTempFile;
use tokio::{sync::Notify, time};
use zulip_desktop_core::{
    ClientProxy, Installation, JsonFile, Settings, UpdateHistory, UpdateStatus, may_offer,
    replace_file, update_channel,
};

use crate::{
    app_state::{self, AppState, lock},
    installation, opener, restart, update_messages,
};

/// People leave the app open for weeks, so checking when it starts is not
/// enough.
const CHECK_INTERVAL: Duration = Duration::from_hours(6);
/// At login, the app often starts before there is a network. A computer can also
/// lose its network during a download.
const RETRY_INTERVAL: Duration = Duration::from_mins(15);
/// Without a limit, a server that stops answering would block every later check.
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_mins(30);
/// Far more than any package needs, and little enough for any computer.
const LARGEST_PACKAGE: usize = 512 * 1024 * 1024;
/// The name of the file with a downloaded update.
const PACKAGE: &str = "package";
/// `{{channel}}`, as it appears in an address.
const CHANNEL: &str = "%7B%7Bchannel%7D%7D";
const DOWNLOAD_PAGE: &str = "https://zulip.com/apps/";

#[derive(Default)]
pub(crate) struct Updates {
    /// Locked during a check or a download, so that two can't download the same update.
    check: AsyncMutex<()>,
    /// Ends the wait for the next check.
    is_check_wanted: Notify,
    found: Mutex<Option<Update>>,
    downloaded: Mutex<Option<Download>>,
    /// Whether the user chose to restart the app for the update.
    has_agreed: AtomicBool,
    /// Whether the app quits because someone asked it to.
    is_exit_requested: AtomicBool,
    /// Whether an update has to wait for the next time that the app runs.
    is_install_skipped: AtomicBool,
    /// Whether the app starts again after it quits.
    is_restarting: AtomicBool,
}

struct Download {
    update: Update,
    is_asked_by_user: bool,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Trigger {
    Schedule,
    User,
}

/// The part of the updater's configuration that this module uses itself.
#[derive(Deserialize)]
struct UpdaterConfig {
    endpoints: Vec<Url>,
}

impl UpdaterConfig {
    fn of(config: &Config) -> Result<Self, serde_json::Error> {
        let config = config.plugins.0.get("updater").cloned();
        Self::deserialize(config.unwrap_or_default())
    }

    /// The page about a version, where the updates come from.
    fn release_page(&self, version: &str) -> Option<String> {
        let (repository, _) = self
            .endpoints
            .first()?
            .as_str()
            .split_once("/releases/download/")?;
        Some(format!("{repository}/releases/tag/v{version}"))
    }
}

/// The page about this version, unless this copy of the app has no releases.
pub(crate) fn release_page(app: &AppHandle) -> Option<String> {
    let config = UpdaterConfig::of(app.config()).ok()?;
    config.release_page(&app.package_info().version.to_string())
}

/// Whether this copy of the app can look for updates.
pub(crate) fn is_configured(config: &Config) -> bool {
    config.plugins.0.contains_key("updater")
}

/// Checks for updates now, and then regularly.
pub(crate) fn start(app: &AppHandle) {
    app.manage(Updates::default());
    if !is_configured(app.config()) {
        return;
    }
    // The last run may have left this behind. A failure doesn't matter, because
    // the next download works anyway.
    let _ = download_folder(app).map(fs::remove_dir_all);
    set_status(app, UpdateStatus::Idle);
    update_messages::start(app);
    let app = app.clone();
    async_runtime::spawn(async move {
        loop {
            let mut interval = CHECK_INTERVAL;
            if app.state::<AppState>().settings().update_automatically {
                if check(&app, Trigger::Schedule).await.is_err() {
                    interval = RETRY_INTERVAL;
                }
                update_messages::announce(&app);
            }
            let updates = app.state::<Updates>();
            // It doesn't matter which of the two ends the wait.
            let _ = time::timeout(interval, updates.is_check_wanted.notified()).await;
        }
    });
}

/// Looks for an update, and starts to download it unless the user wants to
/// decide about that. The state says how it goes.
///
/// A scheduled check is silent unless it finds something.
///
/// # Errors
///
/// Returns an error if the check itself failed.
pub(crate) async fn check(
    app: &AppHandle,
    trigger: Trigger,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    if !is_configured(app.config()) {
        return Ok(());
    }
    let updates = app.state::<Updates>();
    let _guard = updates.check.lock().await;
    let is_asked = trigger == Trigger::User;
    let old_status = status(app);
    if is_asked && old_status.version().is_none() {
        set_status(app, UpdateStatus::Checking);
    }
    let result = find(app).await;
    let new_status = match &result {
        Ok(Some(update)) => act_on(app, update),
        // The version that an earlier check found may have had a problem.
        Ok(None) => {
            *lock(&updates.found) = None;
            *lock(&updates.downloaded) = None;
            if is_asked {
                UpdateStatus::UpToDate
            } else {
                UpdateStatus::Idle
            }
        }
        Err(error) => {
            log::error!("Could not check for updates: {error}");
            old_status.after_failed_check(is_asked, is_connection_problem(&**error))
        }
    };
    set_status(app, new_status);
    result.map(|_| ())
}

/// Decides what to do with an update that a check found. A download can take
/// long, so the check doesn't wait for it.
fn act_on(app: &AppHandle, update: &Update) -> UpdateStatus {
    let version = update.version.clone();
    *lock(&app.state::<Updates>().found) = Some(update.clone());
    if is_downloaded(app, &version) {
        return UpdateStatus::Ready { version };
    }
    let failed_version = failed_version(app);
    let downloads = installation::find(app).downloads_automatically(
        &app.state::<AppState>().settings(),
        &version,
        failed_version.as_deref(),
    );
    if !downloads {
        return UpdateStatus::Available { version };
    }
    let app = app.clone();
    async_runtime::spawn(async move {
        download_found(&app, Trigger::Schedule).await;
        update_messages::announce(&app);
        // Another try can't help if the package itself is the problem.
        if matches!(
            status(&app),
            UpdateStatus::DownloadFailed {
                is_offline: true,
                ..
            }
        ) {
            time::sleep(RETRY_INTERVAL).await;
            app.state::<Updates>().is_check_wanted.notify_one();
        }
    });
    UpdateStatus::Downloading { version }
}

/// Downloads the update that the last check found because the user asked for
/// that, or shows the website if the app can't be replaced.
pub(crate) async fn download_for_user(app: &AppHandle) {
    match installation::find(app) {
        Installation::PackageManager => {}
        Installation::Manual => open_download_page(),
        Installation::Automatic | Installation::WithPermission => {
            change_history(app, UpdateHistory::allow_attempt);
            download_found(app, Trigger::User).await;
        }
    }
}

async fn download_found(app: &AppHandle, trigger: Trigger) {
    let updates = app.state::<Updates>();
    let _guard = updates.check.lock().await;
    let Some(update) = lock(&updates.found).clone() else {
        return;
    };
    if is_downloaded(app, &update.version) {
        return;
    }
    let status = download(app, update, trigger).await;
    set_status(app, status);
    // They may have changed during the download.
    follow_settings(app);
}

pub(crate) fn open_download_page() {
    if let Err(error) = opener::open(DOWNLOAD_PAGE) {
        log::error!("Could not open the website: {error}");
    }
}

async fn find(app: &AppHandle) -> Result<Option<Update>, Box<dyn Error + Send + Sync>> {
    let config = UpdaterConfig::of(app.config())?;
    let settings = app.state::<AppState>().settings();
    let endpoints = endpoints(&config.endpoints, &settings)?;
    let proxy = proxy(app).ok_or("the updater can't use the proxy settings")?;
    let updater = app
        .updater_builder()
        .endpoints(endpoints)?
        .timeout(CHECK_TIMEOUT)
        .configure_client(move |client| proxy.apply(client))
        // The list of stable versions could have a beta by mistake.
        .version_comparator(move |current, release| {
            release.version > current && may_offer(&settings, &release.version.to_string())
        })
        .build()?;
    Ok(updater.check().await?)
}

/// Whether an error is about the connection, and not about what the server sent.
fn is_connection_problem(error: &(dyn Error + 'static)) -> bool {
    let Some(tauri_plugin_updater::Error::Reqwest(error)) = error.downcast_ref() else {
        return false;
    };
    // This is also how the updater says that a list of releases isn't JSON.
    let is_unreadable = error
        .source()
        .is_some_and(<dyn Error>::is::<serde_json::Error>);
    !error.is_builder() && !is_unreadable
}

/// The user's proxy, or `None` if the updater must not connect.
fn proxy(app: &AppHandle) -> Option<ClientProxy> {
    app.state::<AppState>()
        .read(|state| state.proxy().ok().and_then(ClientProxy::new))
}

async fn download(app: &AppHandle, mut update: Update, trigger: Trigger) -> UpdateStatus {
    let version = update.version.clone();
    set_status(
        app,
        UpdateStatus::Downloading {
            version: version.clone(),
        },
    );
    update.timeout = Some(DOWNLOAD_TIMEOUT);
    match save_package(app, &update).await {
        Ok(()) => {
            *lock(&app.state::<Updates>().downloaded) = Some(Download {
                update,
                is_asked_by_user: trigger == Trigger::User,
            });
            UpdateStatus::Ready { version }
        }
        Err(error) => {
            log::error!("Could not download version {version}: {error}");
            // An older one can still be installed.
            lock(&app.state::<Updates>().downloaded).as_ref().map_or(
                UpdateStatus::DownloadFailed {
                    version,
                    is_offline: is_connection_problem(&*error),
                },
                |download| UpdateStatus::Ready {
                    version: download.update.version.clone(),
                },
            )
        }
    }
}

/// Downloads an update into a file, because it can wait for weeks until the app
/// quits.
async fn save_package(
    app: &AppHandle,
    update: &Update,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let folder = download_folder(app)?;
    let mut size = 0;
    let is_too_large = Notify::new();
    let download = update.download(
        |length, _| {
            size += length;
            if size > LARGEST_PACKAGE {
                is_too_large.notify_one();
            }
        },
        || {},
    );
    let package = tokio::select! {
        package = download => package?,
        () = is_too_large.notified() => return Err("the package is too large".into()),
    };
    async_runtime::spawn_blocking(move || write_package(&folder, &package)).await??;
    Ok(())
}

/// Replaces an earlier package only when the new one is complete.
fn write_package(folder: &Path, package: &[u8]) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let mut file = NamedTempFile::new_in(folder)?;
    file.write_all(package)?;
    replace_file(file, &folder.join(PACKAGE))
}

/// Other programs of the user can change the package here. The updater checks its
/// signature again before it installs it.
fn download_folder(app: &AppHandle) -> tauri::Result<PathBuf> {
    Ok(app.path().app_cache_dir()?.join("update"))
}

fn is_downloaded(app: &AppHandle, version: &str) -> bool {
    lock(&app.state::<Updates>().downloaded)
        .as_ref()
        .is_some_and(|download| download.update.version == version)
}

/// Follows a setting that the user changed, if it is about updates.
pub(crate) fn setting_changed(app: &AppHandle, name: &str) {
    if matches!(name, "update_automatically" | "install_beta_updates") {
        follow_settings(app);
        app.state::<Updates>().is_check_wanted.notify_one();
    }
}

/// Drops an update that the user no longer wants.
fn follow_settings(app: &AppHandle) {
    let updates = app.state::<Updates>();
    let settings = app.state::<AppState>().settings();
    let mut downloaded = lock(&updates.downloaded);
    let is_asked_by_user = downloaded
        .as_ref()
        .is_some_and(|download| download.is_asked_by_user);
    let status = status(app).after_settings_change(&settings, is_asked_by_user);
    if !matches!(
        status,
        UpdateStatus::Ready { .. } | UpdateStatus::Downloading { .. }
    ) {
        *downloaded = None;
    }
    drop(downloaded);
    set_status(app, status);
}

/// Quits, installs the update that was downloaded, and starts the app again.
pub(crate) fn restart(app: &AppHandle) {
    if !installation::has_enough_space() {
        update_messages::explain_full_disk(app);
        return;
    }
    app.state::<Updates>()
        .has_agreed
        .store(true, Ordering::Relaxed);
    restart::restart(app);
}

/// Remembers why the app quits. Windows doesn't let the app know this if it
/// ends the app because the computer shuts down.
pub(crate) fn exit_requested(app: &AppHandle, code: Option<i32>) {
    if let Some(updates) = app.try_state::<Updates>() {
        updates.is_exit_requested.store(true, Ordering::Relaxed);
        updates
            .is_restarting
            .store(code == Some(RESTART_EXIT_CODE), Ordering::Relaxed);
    }
}

/// Installs the update that was downloaded, if there is one. The app has to be
/// quitting, because on Windows this ends it.
pub(crate) fn install(app: &AppHandle) {
    // The app can quit before it has started completely.
    let Some(updates) = app.try_state::<Updates>() else {
        return;
    };
    let Some(Download { update, .. }) = lock(&updates.downloaded).take() else {
        return;
    };
    if updates.is_install_skipped.load(Ordering::Relaxed) {
        return;
    }
    // Windows would stop the installer halfway. On macOS, a logout also ends the
    // app like this, but the updater replaces the app in one step.
    if cfg!(windows) && !updates.is_exit_requested.load(Ordering::Relaxed) {
        return;
    }
    if !installation::find(app).installs_at_exit(updates.has_agreed.load(Ordering::Relaxed)) {
        return;
    }
    if !installation::has_enough_space() {
        log::error!("Could not install the update: the disk is full");
        return;
    }
    let package = match download_folder(app).and_then(|folder| Ok(fs::read(folder.join(PACKAGE))?))
    {
        Ok(package) => package,
        Err(error) => {
            log::error!("Could not read the update: {error}");
            return;
        }
    };
    log::info!("Installing version {}", update.version);
    change_history(app, |history| history.attempt(&update.version));
    let result = update
        .restart_after_install(updates.is_restarting.load(Ordering::Relaxed))
        .install(package);
    if let Err(error) = result {
        log::error!("Could not install the update: {error}");
    }
}

/// Leaves the update for the next time that the app runs, even if its download
/// ends while the app quits.
#[cfg(unix)]
pub(crate) fn skip_install(app: &AppHandle) {
    if let Some(updates) = app.try_state::<Updates>() {
        updates.is_install_skipped.store(true, Ordering::Relaxed);
    }
}

/// The version that the app tried to install without success.
pub(crate) fn failed_version(app: &AppHandle) -> Option<String> {
    let app_version = app.package_info().version.to_string();
    let file = history_file(app).ok()?;
    read_history(&file)
        .failed_version(&app_version)
        .map(ToOwned::to_owned)
}

/// Changes what the app remembers about updates until it runs again.
pub(crate) fn change_history<T>(
    app: &AppHandle,
    change: impl FnOnce(&mut UpdateHistory) -> T,
) -> T {
    let file = history_file(app);
    let mut history = file.as_ref().map_or_default(read_history);
    let result = change(&mut history);
    if let Err(error) = file.and_then(|file| Ok(file.write(&history)?)) {
        log::error!("Could not save what happened to an update: {error}");
    }
    result
}

/// If the file is damaged, the user only hears about an update again.
fn read_history(file: &JsonFile) -> UpdateHistory {
    let json = file.read().ok().flatten();
    json.and_then(|json| UpdateHistory::deserialize(json).ok())
        .unwrap_or_default()
}

fn history_file(app: &AppHandle) -> Result<JsonFile, Box<dyn Error>> {
    Ok(JsonFile::new(
        app.path().app_config_dir()?.join("updates.json"),
    ))
}

fn endpoints(templates: &[Url], settings: &Settings) -> Result<Vec<Url>, <Url as FromStr>::Err> {
    templates
        .iter()
        .map(|template| {
            template
                .as_str()
                .replace(CHANNEL, update_channel(settings))
                .parse()
        })
        .collect()
}

pub(crate) fn status(app: &AppHandle) -> UpdateStatus {
    app.state::<AppState>().read(|state| state.update().clone())
}

fn set_status(app: &AppHandle, status: UpdateStatus) {
    app_state::change(app, |state| state.set_update(status));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_about_a_version_is_where_the_updates_are() {
        let config = |address: &str| UpdaterConfig {
            endpoints: vec![address.parse().unwrap()],
        };
        let version = "1.2.3-beta.1";

        let updates = "https://github.com/a/b/releases/download/updates/{{channel}}.json";
        assert_eq!(
            config(updates).release_page(version).as_deref(),
            Some("https://github.com/a/b/releases/tag/v1.2.3-beta.1")
        );
        let other = "https://example.com/stable.json";
        assert_eq!(config(other).release_page(version), None);
    }

    #[test]
    fn the_user_chooses_the_channel() {
        let template = "https://example.com/{{channel}}.json".parse().unwrap();
        let templates = [template];
        let mut settings = Settings::default();

        assert_eq!(
            endpoints(&templates, &settings).unwrap()[0].as_str(),
            "https://example.com/stable.json"
        );

        settings.install_beta_updates = true;
        assert_eq!(
            endpoints(&templates, &settings).unwrap()[0].as_str(),
            "https://example.com/beta.json"
        );
    }
}
