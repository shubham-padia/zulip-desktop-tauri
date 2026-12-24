mod loading;
mod relocation;
mod snapshot;

use std::{
    collections::{HashMap, HashSet},
    io, mem,
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;
use ts_rs::TS;
use url::Url;

use crate::{
    Account, Connection, EffectiveSettings, EnterpriseConfig, IconError, JsonFile, JsonFileError,
    Organization, OrganizationId, PageState, Platform, Proxy, ProxyProblem, SavedOrganizations,
    SavedSettings, ServerInfo, Settings, UnreadCounts, UnsavedChoice, UpdateStatus, User,
    latest_file::LatestFile, organization_icons::OrganizationIcons,
};

pub use loading::Folders;
use loading::SettingsDamage;
pub use snapshot::{OrganizationSnapshot, Snapshot};

/// What the app knows about itself.
#[derive(Clone, Debug, Default)]
pub struct AppInfo {
    pub version: String,
    /// Whether the system's package manager installs new versions of the app.
    pub updated_by_package_manager: bool,
}

/// Everything that the app knows, and the only place that changes it.
///
/// A change that the user asked for only takes effect if it can be saved.
#[derive(Debug)]
pub struct State {
    app: AppInfo,
    organizations_file: Arc<LatestFile>,
    /// Whether the disk doesn't have the active organization yet.
    is_choice_unsaved: bool,
    organizations_copy: JsonFile,
    settings_file: JsonFile,
    settings_copy: JsonFile,
    saved: SavedOrganizations,
    icons: OrganizationIcons,
    settings: SavedSettings,
    settings_damage: SettingsDamage,
    enterprise: EnterpriseConfig,
    unread_counts: UnreadCounts,
    /// The organizations that were active since the app started. The last one is
    /// at the end.
    used_organization_ids: Vec<OrganizationId>,
    pages: HashMap<OrganizationId, PageState>,
    /// The organizations whose server has moved since the app started.
    relocated: HashSet<OrganizationId>,
    update: UpdateStatus,
    /// The one that the app uses until it stops.
    proxy: Proxy,
    moved_organization_id: Option<OrganizationId>,
    imported_organization_ids: Vec<OrganizationId>,
    unimported_organizations_folder: Option<PathBuf>,
    unimported_settings_folder: Option<PathBuf>,
    view: View,
    save_error: Option<SaveError>,
    is_full_screen: bool,
}

/// What the window shows beside the list of organizations.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum View {
    /// The active organization.
    #[default]
    Organization,
    AddOrganization,
    Settings,
}

/// What the user sees in the window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WindowContent<'state> {
    /// The page of this organization.
    Organization(&'state Organization),
    /// Also shown if there is no organization.
    AddOrganization,
    Settings,
}

/// A change to what the app shows for an organization.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OrganizationUpdate {
    /// What its server says.
    Info(ServerInfo),
    /// The new name, from its page.
    Name(String),
    /// The new icon, from its page.
    IconUrl(Url),
    /// Who is logged in, from its page.
    User(User),
}

/// Why a change was refused. The app's own page explains it to the user.
#[derive(Clone, Debug, Eq, Error, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum StateError {
    #[error("this organization has already been added")]
    AlreadyAdded(OrganizationId),
    #[error("there is no such organization")]
    UnknownOrganization,
    #[error("the system administrator manages this")]
    Managed,
    #[error("the value of {0} is not valid")]
    InvalidSetting(String),
    #[error("the change could not be saved: {0}")]
    NotSaved(#[from] SaveError),
}

#[derive(Clone, Debug, Eq, Error, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SaveError {
    #[error("the app is not allowed to write to {0}")]
    NotAllowed(PathBuf),
    /// The disk could be full, for example.
    #[error("the file could not be written")]
    Failed,
}

impl State {
    /// Which account an organization is, if there are others on its server.
    #[must_use]
    pub fn account(&self, organization: &Organization) -> Option<Account> {
        let connection = self.page(organization.organization_id).connection();
        Account::of(
            organization,
            self.organizations(),
            connection == Connection::LoggedOut,
        )
    }

    /// The title of a notification from the page of an organization. The page
    /// doesn't learn what the app adds, because that tells about another account.
    #[must_use]
    pub fn notification_title(&self, organization_id: OrganizationId, title: String) -> String {
        let account = self
            .organizations()
            .get(organization_id)
            .and_then(|organization| self.account(organization));
        match account {
            Some(Account::User { name, .. }) => format!("{title} ({name})"),
            Some(Account::LoggedOut | Account::Unknown) | None => title,
        }
    }

    /// What the title of the window has to say.
    #[must_use]
    pub fn window_content(&self) -> WindowContent<'_> {
        let active = self
            .active_organization_id()
            .and_then(|organization_id| self.organizations().get(organization_id));
        match (self.view, active) {
            (View::Settings, _) => WindowContent::Settings,
            (View::Organization, Some(organization)) => WindowContent::Organization(organization),
            (View::Organization, None) | (View::AddOrganization, _) => {
                WindowContent::AddOrganization
            }
        }
    }

    #[must_use]
    pub fn settings(&self) -> EffectiveSettings {
        self.enterprise.apply(self.settings.settings.clone())
    }

    /// The proxy that the app uses until it stops, whatever the settings say
    /// by then.
    ///
    /// # Errors
    ///
    /// Returns an error if the app must not connect.
    pub fn proxy(&self) -> Result<&Proxy, ProxyProblem> {
        match self.proxy.problem(Platform::CURRENT) {
            Some(problem) if problem.prevents_connections() => Err(problem),
            _ => Ok(&self.proxy),
        }
    }

    #[must_use]
    pub const fn organizations(&self) -> &crate::OrganizationList {
        &self.saved.organizations
    }

    #[must_use]
    pub const fn active_organization_id(&self) -> Option<OrganizationId> {
        self.saved.active_organization_id
    }

    /// Every organization, in the order in which their pages should open. The
    /// user waits only for the active one.
    #[must_use]
    pub fn opening_order(&self) -> Vec<OrganizationId> {
        let mut organization_ids = self.organizations().ids();
        organization_ids
            .sort_by_key(|organization_id| Some(*organization_id) != self.active_organization_id());
        organization_ids
    }

    /// Whether the user looks at an organization whose page still loads.
    #[must_use]
    pub fn is_user_waiting_for(&self, organization_id: OrganizationId) -> bool {
        self.active_organization_id() == Some(organization_id)
            && self.page(organization_id).connection() == Connection::Loading
    }

    #[must_use]
    pub const fn unread_counts(&self) -> &UnreadCounts {
        &self.unread_counts
    }

    #[must_use]
    pub fn page(&self, organization_id: OrganizationId) -> PageState {
        self.pages
            .get(&organization_id)
            .cloned()
            .unwrap_or_default()
    }

    /// Whether an administrator added an organization.
    #[must_use]
    pub fn is_preset(&self, organization: &Organization) -> bool {
        self.enterprise
            .preset_organizations
            .iter()
            .any(|url| organization.is_known_as(url))
    }

    /// Whether the user may remove an organization. One account has to stay on
    /// each server that an administrator added, and the user chooses which.
    #[must_use]
    pub fn can_disconnect(&self, organization: &Organization) -> bool {
        self.enterprise
            .preset_organizations
            .iter()
            .filter(|url| organization.is_known_as(url))
            .all(|url| {
                self.organizations().iter().any(|other| {
                    other.organization_id != organization.organization_id && other.is_known_as(url)
                })
            })
    }

    /// Adds an organization and makes it the active one.
    ///
    /// # Errors
    ///
    /// Returns an error if the list has this address, or can't be saved. If there
    /// are several accounts with it, the error has the one that was used last.
    pub fn add_organization(&mut self, info: ServerInfo) -> Result<OrganizationId, StateError> {
        let existing = self
            .organizations_by_use()
            .into_iter()
            .find(|organization| organization.url == info.url);
        if let Some(existing) = existing {
            return Err(StateError::AlreadyAdded(existing.organization_id));
        }
        let mut saved = self.saved.clone();
        let organization_id = saved.organizations.add(info);
        saved.active_organization_id = Some(organization_id);
        self.save_organizations(saved)?;
        self.view = View::Organization;
        self.remember_use();
        Ok(organization_id)
    }

    /// Opens a new organization with the invitation in the address that the user
    /// typed, if it is one.
    pub fn invite_to(&mut self, organization_id: OrganizationId, address: &str) {
        let invitation = self
            .organizations()
            .get(organization_id)
            .and_then(|organization| organization.url.invitation(address));
        if let Some(invitation) = invitation {
            self.update_page(organization_id, |page| page.invite(invitation));
        }
    }

    /// Finds an organization that the user is invited to by an address that they
    /// typed, with the invitation, if its page has nothing to lose. Zulip's other
    /// pages can have a draft, or the form for a new account. A page that waits for
    /// the link in an email comes first.
    pub fn invited_organization(
        &self,
        address: &str,
        page_url: impl Fn(OrganizationId) -> Option<Url>,
    ) -> Option<(OrganizationId, Url)> {
        let invited = self.organizations().iter().filter_map(|organization| {
            let organization_id = organization.organization_id;
            let invitation = organization.url.invitation(address)?;
            let page = self.page(organization_id);
            let url = page_url(organization_id)?;
            let has_nothing_to_lose = page.connection() == Connection::LoggedOut
                && !page.is_loading
                && organization.url.contains(&url)
                && (matches!(url.path(), "/login/" | "/register/")
                    || organization.url.is_waiting_for_email(&url)
                    // These stay when an invitation has expired.
                    || organization.url.is_invitation(&url));
            let is_waiting = organization.url.is_waiting_for_email(&url);
            has_nothing_to_lose.then_some((!is_waiting, organization_id, invitation))
        });
        let (_, organization_id, invitation) = invited.min_by_key(|(is_later, ..)| *is_later)?;
        Some((organization_id, invitation))
    }

    /// Adds the server of an organization once more, so that the user can log in
    /// there with another account. It becomes the active one.
    ///
    /// # Errors
    ///
    /// Returns an error if there is no such organization, or the list can't be
    /// saved.
    pub fn add_account(
        &mut self,
        organization_id: OrganizationId,
    ) -> Result<OrganizationId, StateError> {
        let mut saved = self.saved.clone();
        let account_id = saved
            .organizations
            .add_account(organization_id)
            .ok_or(StateError::UnknownOrganization)?;
        saved.active_organization_id = Some(account_id);
        self.save_organizations(saved)?;
        self.view = View::Organization;
        self.remember_use();
        Ok(account_id)
    }

    /// Removes an organization. If it was the active one, the one that takes
    /// its place in the list becomes active, or the last one.
    ///
    /// # Errors
    ///
    /// Returns an error if an administrator doesn't allow that, or the list can't
    /// be saved.
    pub fn remove_organization(
        &mut self,
        organization_id: OrganizationId,
    ) -> Result<(), StateError> {
        let organization = self
            .organizations()
            .get(organization_id)
            .ok_or(StateError::UnknownOrganization)?;
        if !self.can_disconnect(organization) {
            return Err(StateError::Managed);
        }

        let mut saved = self.saved.clone();
        let position = saved.organizations.position(organization_id);
        saved.organizations.remove(organization_id);
        saved.removed_organization_ids.push(organization_id);
        if saved.active_organization_id == Some(organization_id) {
            saved.active_organization_id = position
                .and_then(|position| saved.organizations.id_at(position))
                .or_else(|| saved.organizations.previous(None));
        }
        self.save_organizations(saved)?;
        self.forget_page(organization_id);
        self.remember_use();
        Ok(())
    }

    /// Moves an organization down the list, or up if the number is negative. It
    /// stops at the end of the list.
    ///
    /// # Errors
    ///
    /// Returns an error if there is no such organization, or the list can't be
    /// saved.
    pub fn move_organization(
        &mut self,
        organization_id: OrganizationId,
        step_count: isize,
    ) -> Result<(), StateError> {
        let position = self
            .organizations()
            .position(organization_id)
            .ok_or(StateError::UnknownOrganization)?
            .saturating_add_signed(step_count);
        let mut saved = self.saved.clone();
        // Saving nothing would hide that an earlier change could not be saved.
        if saved.organizations.move_to(organization_id, position) {
            self.save_organizations(saved)?;
            self.moved_organization_id = Some(organization_id);
        }
        Ok(())
    }

    /// Whether there is a file from an administrator that can't be read.
    #[must_use]
    pub const fn has_unusable_enterprise_config(&self) -> bool {
        self.enterprise.is_unusable
    }

    /// Whether an administrator chose any setting or organization.
    #[must_use]
    pub fn is_managed(&self) -> bool {
        !self.settings().locked.is_empty()
            || self
                .organizations()
                .iter()
                .any(|organization| self.is_preset(organization))
    }

    /// The organizations whose browsing data still has to be deleted.
    #[must_use]
    pub fn removed_organization_ids(&self) -> &[OrganizationId] {
        &self.saved.removed_organization_ids
    }

    /// Notes that the browsing data of a removed organization is gone.
    pub fn browsing_data_deleted(&mut self, organization_id: OrganizationId) {
        let mut saved = self.saved.clone();
        saved
            .removed_organization_ids
            .retain(|removed_id| *removed_id != organization_id);
        self.keep_organizations(saved);
    }

    /// # Errors
    ///
    /// Returns an error if there is no such organization.
    pub fn activate_organization(
        &mut self,
        organization_id: OrganizationId,
    ) -> Result<(), StateError> {
        let mut saved = self.saved.clone();
        saved
            .organizations
            .get(organization_id)
            .ok_or(StateError::UnknownOrganization)?;
        saved.active_organization_id = Some(organization_id);
        if saved != self.saved {
            // The user waits for this, and a disk can take seconds. The copy needs
            // only the list, which stays the same.
            self.saved = saved;
            self.is_choice_unsaved = true;
        }
        self.view = View::Organization;
        self.remember_use();
        Ok(())
    }

    /// The active organization, if it still has to be saved. This can take long, so
    /// nothing should wait for it.
    pub fn take_unsaved_choice(&mut self) -> Option<UnsavedChoice> {
        mem::take(&mut self.is_choice_unsaved)
            .then(|| UnsavedChoice::new(self.organizations_file.clone(), self.saved.clone()))
    }

    fn remember_use(&mut self) {
        self.used_organization_ids
            .retain(|used_id| self.saved.organizations.get(*used_id).is_some());
        if let Some(active_id) = self.saved.active_organization_id {
            self.used_organization_ids
                .retain(|used_id| *used_id != active_id);
            self.used_organization_ids.push(active_id);
        }
    }

    /// The organizations that the user used last come first. The others follow in
    /// the order of the list.
    fn organizations_by_use(&self) -> Vec<&Organization> {
        let used_ids = &self.used_organization_ids;
        let unused = self
            .organizations()
            .iter()
            .filter(|organization| !used_ids.contains(&organization.organization_id));
        used_ids
            .iter()
            .rev()
            .filter_map(|used_id| self.organizations().get(*used_id))
            .chain(unused)
            .collect()
    }

    /// Like `organizations_by_use`, but the ones where the user is logged out come
    /// last. A link can't show its message there.
    #[must_use]
    pub fn organizations_for_links(&self) -> Vec<&Organization> {
        let mut organizations = self.organizations_by_use();
        organizations.sort_by_key(|organization| {
            self.page(organization.organization_id).connection() == Connection::LoggedOut
        });
        organizations
    }

    /// Whether the window covers the whole screen. The system decides that.
    #[must_use]
    pub const fn is_full_screen(&self) -> bool {
        self.is_full_screen
    }

    pub const fn set_full_screen(&mut self, is_full_screen: bool) {
        self.is_full_screen = is_full_screen;
    }

    /// Whether the user can see the page of this organization.
    #[must_use]
    pub fn is_on_screen(&self, organization_id: OrganizationId) -> bool {
        self.view == View::Organization && self.active_organization_id() == Some(organization_id)
    }

    #[must_use]
    pub const fn view(&self) -> View {
        self.view
    }

    pub const fn show_view(&mut self, view: View) {
        self.view = view;
    }

    /// Tells the user that a change was undone, until they dismiss that or
    /// another change is saved.
    pub fn show_save_error(&mut self, error: Option<SaveError>) {
        self.save_error = error;
    }

    /// What a page says isn't saved until something else is, or the app ends. A
    /// page could say it all the time, and the app asks again when it starts.
    pub fn update_organization(
        &mut self,
        organization_id: OrganizationId,
        update: OrganizationUpdate,
    ) {
        let organizations = &mut self.saved.organizations;
        match update {
            OrganizationUpdate::Info(info) => {
                let mut saved = self.saved.clone();
                saved.organizations.refresh(organization_id, info);
                self.keep_organizations(saved);
            }
            OrganizationUpdate::Name(name) => {
                organizations.rename(organization_id, &name);
            }
            OrganizationUpdate::IconUrl(url) => {
                organizations.set_icon_url(organization_id, url);
            }
            OrganizationUpdate::User(user) => {
                let is_first = organizations
                    .get(organization_id)
                    .is_some_and(|organization| organization.user.is_none());
                if is_first {
                    let mut saved = self.saved.clone();
                    saved.organizations.set_user(organization_id, user);
                    self.keep_organizations(saved);
                } else {
                    organizations.set_user(organization_id, user);
                }
            }
        }
    }

    /// The icons to load and save now. Each is only given again after a while.
    ///
    /// This also deletes the copies of icons that no organization has now. A page
    /// can give its organization any number of them.
    pub fn take_missing_icons(&mut self, now: Instant) -> Vec<Url> {
        let mut icon_urls = self.icon_urls();
        self.icons.keep_only(&icon_urls);
        if self.proxy().is_err() {
            return Vec::new();
        }
        icon_urls.retain(|url| self.icons.start_attempt(url, now));
        icon_urls
    }

    fn icon_urls(&self) -> Vec<Url> {
        let organizations = self.organizations().iter();
        organizations
            .filter_map(|organization| organization.icon_url.clone())
            .collect()
    }

    /// Makes the app load a missing icon at once, because the server is back.
    pub fn retry_icon(&mut self, organization_id: OrganizationId) {
        let organization = self.saved.organizations.get(organization_id);
        if let Some(url) = organization.and_then(|organization| organization.icon_url.as_ref()) {
            self.icons.forget_attempt(url);
        }
    }

    /// Keeps a copy of an icon, to show it while the server is down. The
    /// organization can have another one by now, and then this does nothing.
    ///
    /// # Errors
    ///
    /// Returns an error if this isn't a small PNG, or can't be written.
    pub fn save_icon(&mut self, icon_url: &Url, content: &[u8]) -> Result<(), IconError> {
        if self.icon_urls().contains(icon_url) {
            self.icons.save(icon_url, content)
        } else {
            Ok(())
        }
    }

    /// Reads the copy of an icon, a PNG, by its name in the snapshot.
    #[must_use]
    pub fn read_icon(&self, name: &str) -> Option<Vec<u8>> {
        self.icons.read(name)
    }

    /// Saves what pages have said, before the app ends.
    pub fn save_page_reports(&self) {
        // `save` logs the error.
        let _ = self
            .organizations_file
            .write(&self.saved, |file| save(file, &self.saved));
    }

    /// Forgets the page of an organization that is gone, or has moved.
    fn forget_page(&mut self, organization_id: OrganizationId) {
        self.unread_counts.remove(organization_id);
        self.pages.remove(&organization_id);
    }

    /// Returns whether the count changed.
    pub fn set_unread_count(&mut self, organization_id: OrganizationId, count: u32) -> bool {
        // A page can still send a message while it is being removed.
        self.organizations().get(organization_id).is_some()
            && self.unread_counts.set(organization_id, count)
    }

    /// Changes what is known about the page of an organization.
    ///
    /// Returns `None` if there is no such organization.
    pub fn update_page<T>(
        &mut self,
        organization_id: OrganizationId,
        update: impl FnOnce(&mut PageState) -> T,
    ) -> Option<T> {
        // A page can still load while it is being removed.
        self.organizations().get(organization_id)?;
        Some(update(self.pages.entry(organization_id).or_default()))
    }

    #[must_use]
    pub const fn update(&self) -> &UpdateStatus {
        &self.update
    }

    pub fn set_update(&mut self, update: UpdateStatus) {
        self.update = update;
    }

    /// Changes one setting, by its name.
    ///
    /// # Errors
    ///
    /// Returns an error if there is no such setting, the value isn't valid for
    /// it, an administrator set it, or it can't be saved.
    pub fn change_setting(&mut self, name: &str, value: Value) -> Result<(), StateError> {
        self.change_settings(&Map::from_iter([(name.to_owned(), value)]))
    }

    /// Changes all of these settings, or none of them.
    ///
    /// # Errors
    ///
    /// Returns an error if that isn't possible for one of them. See
    /// `change_setting`.
    pub fn change_settings(&mut self, values: &Map<String, Value>) -> Result<(), StateError> {
        let locked = self.settings().locked;
        for name in values.keys() {
            if !Settings::NAMES.contains(&name.as_str()) {
                return Err(StateError::InvalidSetting(name.clone()));
            }
            if locked.contains(&name.as_str()) {
                return Err(StateError::Managed);
            }
        }
        let mut settings = self.settings.clone();
        if let Some(name) = settings.settings.apply(values).first() {
            return Err(StateError::InvalidSetting((*name).to_owned()));
        }
        self.save_settings(settings)
    }

    /// Removes the setting for a custom CSS file that is gone. Returns whether
    /// the user has to know that.
    ///
    /// # Errors
    ///
    /// Returns an error if the change can't be saved.
    pub fn forget_custom_css_file(&mut self, file: &Path) -> Result<bool, StateError> {
        let settings = self.settings();
        // The user could have chosen another file, and only an administrator can
        // change what an administrator set.
        if settings.settings.custom_css_file.as_deref() != Some(file)
            || settings.locked.contains(&"custom_css_file")
        {
            return Ok(false);
        }
        self.change_setting("custom_css_file", Value::Null)?;
        Ok(true)
    }

    /// Saves a change that the user asked for. If that fails, nothing changes,
    /// so that the user doesn't rely on something that is gone after a restart.
    fn save_organizations(&mut self, saved: SavedOrganizations) -> Result<(), StateError> {
        self.write_organizations(&saved)?;
        self.saved = saved;
        self.save_error = None;
        Ok(())
    }

    fn write_organizations(&self, saved: &SavedOrganizations) -> Result<(), SaveError> {
        self.organizations_file
            .write(saved, |file| save(file, saved))?;
        log_error(self.organizations_copy.write(saved));
        Ok(())
    }

    fn save_settings(&mut self, settings: SavedSettings) -> Result<(), StateError> {
        save(&self.settings_file, &settings)?;
        log_error(self.settings_copy.write(&settings));
        self.settings = settings;
        self.save_error = None;
        Ok(())
    }

    /// Makes a change that is useful even if it can't be saved.
    fn keep_organizations(&mut self, saved: SavedOrganizations) {
        if saved != self.saved {
            // `save` has logged the error.
            let _ = self.write_organizations(&saved);
            self.saved = saved;
        }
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

    use serde_json::json;
    use tempfile::TempDir;

    use super::*;
    use crate::{ConnectionProblem, PageContent, ServerUrl, organization_icons::tests::PNG};

    pub(super) struct Fixture {
        pub(super) folder: TempDir,
        pub(super) folders: Folders,
    }

    impl Fixture {
        pub(super) fn new() -> Self {
            let folder = TempDir::new().unwrap();
            let folders = Folders {
                config: folder.path().join("config"),
                electron_data: Some(folder.path().join("electron")),
                enterprise_config: folder.path().join("global_config.json"),
            };
            Self { folder, folders }
        }

        pub(super) fn write(&self, name: &str, json: &Value) {
            let path = self.folder.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, json.to_string()).unwrap();
        }

        /// Nothing can be written if a file is in the place of the folder.
        fn break_config_folder(&self) {
            fs::remove_dir_all(&self.folders.config).unwrap();
            fs::write(&self.folders.config, "").unwrap();
        }

        pub(super) fn load(&self) -> State {
            State::load(&self.folders, AppInfo::default()).unwrap()
        }
    }

    pub(super) fn names(state: &State) -> Vec<&str> {
        state
            .organizations()
            .iter()
            .map(|organization| organization.name.as_str())
            .collect()
    }

    #[test]
    fn an_invitation_replaces_only_a_page_with_nothing_to_lose() {
        const INVITATION: &str = "https://a.test/join/abcdefghijklmnopqrstu234/";
        let mut state = Fixture::new().load();
        let organization_id = state.add_organization(info("a.test")).unwrap();
        let invited = |state: &State, address: &str, page_url: &str| {
            let page_url = Url::parse(page_url).unwrap();
            state.invited_organization(address, |_| Some(page_url.clone()))
        };
        let login = "https://a.test/login/?next=/";
        assert_eq!(invited(&state, INVITATION, login), None);

        state.update_page(organization_id, |page| {
            page.server_answered();
            page.page_loaded(PageContent::Login);
        });
        assert_eq!(
            invited(&state, INVITATION, login),
            Some((organization_id, INVITATION.parse().unwrap()))
        );
        for page_url in [
            "https://a.test/accounts/send_confirm/?email=new@a.test",
            "https://a.test/accounts/do_confirm/abcdefghijklmnopqrstu235",
            "https://a.test/join/abcdefghijklmnopqrstu235/",
            "https://a.test/register/",
        ] {
            assert!(
                invited(&state, INVITATION, page_url).is_some(),
                "{page_url}"
            );
        }
        assert_eq!(invited(&state, "https://a.test", login), None);
        let other = INVITATION.replace("a.test", "b.test");
        assert_eq!(invited(&state, &other, login), None);
        for page_url in [
            "https://a.test/accounts/register/",
            "https://a.test/accounts/password/reset/",
            "https://login.test/login/",
        ] {
            assert_eq!(invited(&state, INVITATION, page_url), None, "{page_url}");
        }

        state.update_page(organization_id, PageState::loading_started);
        assert_eq!(invited(&state, INVITATION, login), None);
        state.update_page(organization_id, |page| {
            page.page_loaded(PageContent::WebApp);
        });
        assert_eq!(invited(&state, INVITATION, login), None);
    }

    #[test]
    fn the_link_in_an_email_opens_where_the_user_signed_up() {
        const LINK: &str = "https://a.test/accounts/do_confirm/abcdefghijklmnopqrstu234";
        let mut state = Fixture::new().load();
        let first_id = state.add_organization(info("a.test")).unwrap();
        let second_id = state.add_account(first_id).unwrap();
        for organization_id in [first_id, second_id] {
            state.update_page(organization_id, |page| {
                page.server_answered();
                page.page_loaded(PageContent::Login);
            });
        }
        let invited_id = |waiting_id| {
            let page_url = |organization_id| {
                let is_waiting = Some(organization_id) == waiting_id;
                let path = if is_waiting {
                    "accounts/send_confirm"
                } else {
                    "login"
                };
                Some(Url::parse(&format!("https://a.test/{path}/")).unwrap())
            };
            Some(state.invited_organization(LINK, page_url)?.0)
        };

        assert_eq!(invited_id(Some(second_id)), Some(second_id));
        assert_eq!(invited_id(Some(first_id)), Some(first_id));
        assert_eq!(invited_id(None), Some(first_id));
    }

    #[test]
    fn an_invitation_opens_a_new_account() {
        const INVITATION: &str = "https://a.test/join/abcdefghijklmnopqrstu234/";
        let mut state = Fixture::new().load();
        let first_id = state.add_organization(info("a.test")).unwrap();
        state.invite_to(first_id, "https://a.test/login/");
        assert_eq!(state.page(first_id).invitation(), None);

        let second_id = state.add_account(first_id).unwrap();
        state.invite_to(second_id, INVITATION);

        assert_eq!(state.page(first_id).invitation(), None);
        let page = state.page(second_id);
        assert_eq!(page.invitation().map(Url::as_str), Some(INVITATION));
    }

    #[test]
    fn a_new_proxy_needs_a_restart() {
        let fixture = Fixture::new();
        let mut state = fixture.load();
        assert!(!state.snapshot().needs_restart);

        state
            .change_setting("proxy_rules", json!("socks5://a.test:1080"))
            .unwrap();
        assert!(!state.snapshot().needs_restart);
        state.change_setting("proxy_mode", json!("manual")).unwrap();
        assert!(state.snapshot().needs_restart);
        assert_eq!(state.proxy(), Ok(&Settings::default().proxy()));

        let state = fixture.load();
        assert!(!state.snapshot().needs_restart);
        assert_eq!(state.proxy(), Ok(&state.settings().proxy()));
    }

    #[test]
    fn only_the_page_that_the_user_sees_is_on_the_screen() {
        let mut state = Fixture::new().load();
        let first_id = state.add_organization(info("a.test")).unwrap();
        let second_id = state.add_organization(info("b.test")).unwrap();

        state.show_view(View::Organization);
        assert!(state.is_on_screen(second_id));
        assert!(!state.is_on_screen(first_id));

        state.show_view(View::Settings);
        assert!(!state.is_on_screen(second_id));
    }

    #[test]
    fn the_shell_learns_of_an_update_and_the_full_screen() {
        let mut state = Fixture::new().load();
        assert_eq!(state.update(), &UpdateStatus::Unavailable);
        assert!(!state.is_full_screen());

        state.set_update(UpdateStatus::Checking);
        state.set_full_screen(true);

        assert_eq!(state.update(), &UpdateStatus::Checking);
        assert!(state.is_full_screen());
        let snapshot = state.snapshot();
        assert_eq!(snapshot.update, UpdateStatus::Checking);
        assert!(snapshot.is_full_screen);
    }

    #[test]
    fn an_organization_can_change_its_icon() {
        let mut state = Fixture::new().load();
        let organization_id = state.add_organization(info("a.test")).unwrap();
        let icon_url: Url = "https://a.test/icon.png?version=2".parse().unwrap();

        state.update_organization(
            organization_id,
            OrganizationUpdate::IconUrl(icon_url.clone()),
        );

        let organization = state.organizations().get(organization_id).unwrap();
        assert_eq!(organization.icon_url, Some(icon_url));
    }

    #[test]
    fn an_icon_is_shown_from_its_copy() {
        let fixture = Fixture::new();
        let icon_url: Url = "https://a.test/icon.png".parse().unwrap();
        let mut state = fixture.load();
        let organization_id = state
            .add_organization(ServerInfo {
                icon_url: Some(icon_url.clone()),
                ..ServerInfo::not_yet_known("https://a.test".parse().unwrap())
            })
            .unwrap();
        let shown = |state: &State| state.snapshot().organizations[0].icon_url.clone();
        let now = Instant::now();
        let is_missing = |state: &mut State| !state.take_missing_icons(now).is_empty();
        assert_eq!(shown(&state), None);
        assert!(is_missing(&mut state));
        assert!(!is_missing(&mut state));

        state.retry_icon(organization_id);
        assert!(is_missing(&mut state));

        state.save_icon(&icon_url, PNG).unwrap();
        let mut state = fixture.load();
        let copy_url = shown(&state).unwrap();
        let name = copy_url.path().trim_start_matches('/');
        assert_eq!(state.read_icon(name), Some(PNG.to_vec()));
        assert!(!is_missing(&mut state));
    }

    #[test]
    fn only_a_web_view_can_load_an_icon_through_a_pac_script() {
        let fixture = Fixture::new();
        fixture.write(
            "config/settings.json",
            &json!({"proxy_mode": "manual", "proxy_pac_url": "https://a.test/proxy.pac"}),
        );
        let mut state = fixture.load();
        let organization_id = state.add_organization(info("a.test")).unwrap();
        let icon_url: Url = "https://a.test/icon.png".parse().unwrap();

        state.update_organization(
            organization_id,
            OrganizationUpdate::IconUrl(icon_url.clone()),
        );

        let shown = state.snapshot().organizations[0].icon_url.clone();
        // Only the web views of Windows can use such a script.
        assert_eq!(shown, cfg!(windows).then_some(icon_url));
    }

    #[test]
    fn an_icon_is_deleted_with_the_last_account_that_uses_it() {
        let fixture = Fixture::new();
        let icon_url: Url = "https://a.test/icon.png".parse().unwrap();
        let mut state = fixture.load();
        let info = ServerInfo {
            icon_url: Some(icon_url.clone()),
            ..ServerInfo::not_yet_known("https://a.test".parse().unwrap())
        };
        let organization_id = state.add_organization(info.clone()).unwrap();
        let account_id = state.add_account(organization_id).unwrap();
        let now = Instant::now();
        state.take_missing_icons(now);
        state.save_icon(&icon_url, PNG).unwrap();
        let copy_url = state.snapshot().organizations[0].icon_url.clone().unwrap();
        let name = copy_url.path().trim_start_matches('/');
        let copy = fixture.folders.config.join("organization-icons").join(name);

        state.remove_organization(organization_id).unwrap();
        state.take_missing_icons(now);
        assert!(copy.exists());
        state.remove_organization(account_id).unwrap();
        state.take_missing_icons(now);
        assert!(!copy.exists());
        assert_eq!(state.read_icon(name), None);

        // It is needed at once if the user connects again.
        state.add_organization(info).unwrap();
        assert_eq!(state.take_missing_icons(now), [icon_url]);
    }

    #[test]
    fn an_organization_has_one_copy_however_often_its_icon_changes() {
        let fixture = Fixture::new();
        let mut state = fixture.load();
        let organization_id = state.add_organization(info("a.test")).unwrap();
        let [first, second] = [1, 2].map(|version| {
            let url = format!("https://a.test/icon.png?version={version}");
            url.parse::<Url>().unwrap()
        });
        let mut change_icon = |url: &Url| {
            state.update_organization(organization_id, OrganizationUpdate::IconUrl(url.clone()));
            state.take_missing_icons(Instant::now());
            // The first one can still arrive after the change.
            state.save_icon(&first, PNG).unwrap();
            state.save_icon(url, PNG).unwrap();
        };
        change_icon(&first);
        change_icon(&second);

        let folder = fixture.folders.config.join("organization-icons");
        assert_eq!(fs::read_dir(folder).unwrap().count(), 1);
        assert!(state.snapshot().organizations[0].icon_url.is_some());
    }

    #[test]
    fn nothing_connects_around_a_proxy_that_the_app_cannot_use() {
        let fixture = Fixture::new();
        let info = ServerInfo {
            url: "https://a.test".parse().unwrap(),
            name: "A".to_owned(),
            icon_url: Some("https://a.test/icon.png".parse().unwrap()),
            zulip_version: None,
            zulip_feature_level: 1,
        };
        let mut state = fixture.load();
        state.add_organization(info).unwrap();
        assert_eq!(state.take_missing_icons(Instant::now()).len(), 1);
        let organization = &state.snapshot().organizations[0];
        assert_eq!(organization.connection, Connection::Loading);

        state.change_setting("proxy_mode", json!("manual")).unwrap();
        assert_eq!(
            state.snapshot().proxy_problem,
            Some(ProxyProblem::NoUsableServer)
        );

        let mut state = fixture.load();
        assert_eq!(state.proxy(), Err(ProxyProblem::NoUsableServer));
        assert_eq!(state.take_missing_icons(Instant::now()).len(), 0);
        let organization = &state.snapshot().organizations[0];
        assert_eq!(organization.icon_url, None);
        assert_eq!(
            organization.connection,
            Connection::Failed {
                problem: ConnectionProblem::ProxyUnsupported,
                next_attempt: None,
            }
        );
    }

    #[test]
    fn a_proxy_that_some_addresses_cannot_skip_is_used() {
        let fixture = Fixture::new();
        let settings = json!({
            "proxy_mode": "manual",
            "proxy_rules": "http://a.test:3128",
            "proxy_bypass": "b.test",
        });
        fixture.write("config/settings.json", &settings);
        let state = fixture.load();

        let expected = (!cfg!(windows)).then_some(ProxyProblem::BypassUnsupported);
        assert_eq!(state.snapshot().proxy_problem, expected);
        assert!(matches!(state.proxy(), Ok(Proxy::Servers { .. })));
    }

    pub(super) fn info(address: &str) -> ServerInfo {
        ServerInfo {
            zulip_version: Some("12.0".to_owned()),
            zulip_feature_level: 450,
            ..ServerInfo::not_yet_known(ServerUrl::from_user_input(address).unwrap())
        }
    }

    pub(super) fn add(state: &mut State, addresses: &[&str]) -> Vec<OrganizationId> {
        addresses
            .iter()
            .map(|address| state.add_organization(info(address)).unwrap())
            .collect()
    }

    /// Adds another account on the server of an organization.
    pub(super) fn add_account(
        state: &mut State,
        organization_id: OrganizationId,
    ) -> OrganizationId {
        let organization = state.organizations().get(organization_id).unwrap().clone();
        add_copy(state, organization)
    }

    fn add_copy(state: &mut State, mut organization: Organization) -> OrganizationId {
        organization.organization_id = OrganizationId::generate();
        let organization_id = organization.organization_id;
        let mut saved = state.saved.clone();
        saved.organizations.push(organization).unwrap();
        state.save_organizations(saved).unwrap();
        organization_id
    }

    #[test]
    fn a_new_organization_is_active_and_saved() {
        let fixture = Fixture::new();
        let mut state = fixture.load();

        let ids = add(&mut state, &["a.test", "b.test"]);

        let loaded = fixture.load();
        assert_eq!(names(&loaded), ["a.test", "b.test"]);
        assert_eq!(loaded.active_organization_id(), Some(ids[1]));
    }

    #[test]
    fn an_address_is_added_only_once() {
        let mut state = Fixture::new().load();
        let ids = add(&mut state, &["a.test"]);

        assert_eq!(
            state.add_organization(info("a.test")),
            Err(StateError::AlreadyAdded(ids[0]))
        );
        assert_eq!(state.organizations().len(), 1);
    }

    #[test]
    fn the_active_organization_opens_first() {
        let mut state = Fixture::new().load();
        let ids = add(&mut state, &["a.test", "b.test", "c.test"]);
        state.activate_organization(ids[1]).unwrap();

        assert_eq!(state.opening_order(), [ids[1], ids[0], ids[2]]);
    }

    #[test]
    fn the_user_waits_only_for_the_active_organization_and_until_it_loads_or_fails() {
        let mut state = Fixture::new().load();
        let ids = add(&mut state, &["a.test", "b.test"]);
        state.activate_organization(ids[0]).unwrap();
        assert!(state.is_user_waiting_for(ids[0]));
        assert!(!state.is_user_waiting_for(ids[1]));

        state.activate_organization(ids[1]).unwrap();
        assert!(!state.is_user_waiting_for(ids[0]));

        state.update_page(ids[1], |page| {
            page.server_answered();
            page.page_loaded(PageContent::WebApp);
        });
        assert!(!state.is_user_waiting_for(ids[1]));

        state.activate_organization(ids[0]).unwrap();
        state.update_page(ids[0], |page| {
            page.attempt_failed(ConnectionProblem::Unreachable, 0);
        });
        assert!(!state.is_user_waiting_for(ids[0]));
    }

    #[test]
    fn the_newest_choice_is_saved() {
        let fixture = Fixture::new();
        let mut state = fixture.load();
        let ids = add(&mut state, &["a.test", "b.test", "c.test"]);
        let active_id = || fixture.load().active_organization_id();
        assert!(state.take_unsaved_choice().is_none());

        // The first one gets to the disk last.
        state.activate_organization(ids[0]).unwrap();
        let first = state.take_unsaved_choice().unwrap();
        state.activate_organization(ids[1]).unwrap();
        state.take_unsaved_choice().unwrap().save().unwrap();
        first.save().unwrap();
        assert!(state.take_unsaved_choice().is_none());
        assert_eq!(active_id(), Some(ids[1]));

        state.activate_organization(ids[2]).unwrap();
        let choice = state.take_unsaved_choice().unwrap();
        state.remove_organization(ids[0]).unwrap();
        choice.save().unwrap();
        assert_eq!(fixture.load().organizations().ids(), ids[1..]);
        assert_eq!(active_id(), Some(ids[2]));

        // Without a thread that saves, the end of the app does it.
        state.activate_organization(ids[1]).unwrap();
        state.save_page_reports();
        assert_eq!(active_id(), Some(ids[1]));

        // It doesn't make a slow disk write the same again.
        fs::remove_dir_all(&fixture.folders.config).unwrap();
        state.save_page_reports();
        assert!(!fixture.folders.config.exists());
    }

    #[test]
    fn removing_the_active_organization_activates_the_next() {
        let fixture = Fixture::new();
        let mut state = fixture.load();
        let ids = add(&mut state, &["a.test", "b.test", "c.test"]);
        state.activate_organization(ids[1]).unwrap();

        state.remove_organization(ids[1]).unwrap();
        assert_eq!(state.active_organization_id(), Some(ids[2]));
        state.remove_organization(ids[2]).unwrap();
        assert_eq!(state.active_organization_id(), Some(ids[0]));
        state.remove_organization(ids[0]).unwrap();
        assert_eq!(state.active_organization_id(), None);

        assert!(fixture.load().organizations().is_empty());
        assert_eq!(
            state.remove_organization(ids[2]),
            Err(StateError::UnknownOrganization)
        );
        assert_eq!(
            state.activate_organization(ids[2]),
            Err(StateError::UnknownOrganization)
        );
    }

    #[test]
    fn a_preset_organization_cannot_be_removed() {
        let fixture = Fixture::new();
        fixture.write(
            "global_config.json",
            &json!({"presetOrganizations": ["a.test"]}),
        );
        let mut state = fixture.load();
        let organization_id = state.organizations().id_at(0).unwrap();

        assert_eq!(
            state.remove_organization(organization_id),
            Err(StateError::Managed)
        );
        assert_eq!(names(&state), ["a.test"]);
    }

    #[test]
    fn one_account_stays_on_the_server_of_an_administrator() {
        for has_moved in [false, true] {
            for is_first_removed in [false, true] {
                let fixture = Fixture::new();
                fixture.write(
                    "global_config.json",
                    &json!({"presetOrganizations": ["a.test"]}),
                );
                let mut state = fixture.load();
                let first = state.organizations().id_at(0).unwrap();
                if has_moved {
                    assert!(state.relocate_organization(first, info("moved.test")));
                }
                let second = add_account(&mut state, first);
                let (removed, kept) = if is_first_removed {
                    (first, second)
                } else {
                    (second, first)
                };

                state.remove_organization(removed).unwrap();

                assert_eq!(state.remove_organization(kept), Err(StateError::Managed));
                // The next start doesn't add it again.
                assert_eq!(fixture.load().organizations().ids(), [kept]);
            }
        }
    }

    #[test]
    fn an_administrator_can_choose_settings_or_organizations() {
        for (config, is_managed) in [
            (json!({}), false),
            (json!({"autoUpdate": false}), true),
            (json!({"presetOrganizations": ["a.test"]}), true),
        ] {
            let fixture = Fixture::new();
            fixture.write("global_config.json", &config);
            let mut state = fixture.load();
            state.add_organization(info("b.test")).unwrap();
            assert_eq!(state.is_managed(), is_managed, "{config}");
        }
    }

    #[test]
    fn the_browsing_data_to_delete_is_known_after_a_restart() {
        let fixture = Fixture::new();
        let mut state = fixture.load();
        let ids = add(&mut state, &["a.test", "b.test"]);
        state.remove_organization(ids[0]).unwrap();

        let mut state = fixture.load();
        assert_eq!(state.removed_organization_ids(), [ids[0]]);

        state.browsing_data_deleted(ids[0]);
        assert_eq!(fixture.load().removed_organization_ids(), []);
    }

    #[test]
    fn what_a_server_says_is_saved() {
        let fixture = Fixture::new();
        let mut state = fixture.load();
        let ids = add(&mut state, &["a.test", "b.test"]);
        let info = ServerInfo {
            name: "A".to_owned(),
            ..ServerInfo::not_yet_known("https://a.test".parse().unwrap())
        };

        state.update_organization(ids[0], OrganizationUpdate::Info(info));

        assert_eq!(names(&fixture.load()), ["A", "b.test"]);
    }

    #[test]
    fn what_a_page_says_is_saved_with_the_next_change() {
        let fixture = Fixture::new();
        let mut state = fixture.load();
        let ids = add(&mut state, &["a.test", "b.test"]);

        state.update_organization(ids[0], OrganizationUpdate::Name("A".to_owned()));
        assert_eq!(names(&state), ["A", "b.test"]);
        assert_eq!(names(&fixture.load()), ["a.test", "b.test"]);

        state.activate_organization(ids[0]).unwrap();
        state.take_unsaved_choice().unwrap().save().unwrap();
        assert_eq!(names(&fixture.load()), ["A", "b.test"]);
    }

    #[test]
    fn the_app_remembers_who_is_logged_in() {
        fn user_in(state: &State) -> Option<User> {
            state.organizations().iter().next().unwrap().user.clone()
        }
        let fixture = Fixture::new();
        let mut state = fixture.load();
        let organization_id = add(&mut state, &["a.test"])[0];
        assert_eq!(user_in(&state), None);

        let ada = User::new("Ada", &["ada@example.com"]);
        state.update_organization(
            organization_id,
            OrganizationUpdate::User(ada.clone().unwrap()),
        );
        assert_eq!(user_in(&state), ada);
        assert_eq!(user_in(&fixture.load()), ada);

        // A page could say another name all the time, so this isn't saved yet.
        let bob = User::new("Bob", &["bob@example.com"]);
        state.update_organization(
            organization_id,
            OrganizationUpdate::User(bob.clone().unwrap()),
        );
        assert_eq!(user_in(&state), bob);
        assert_eq!(user_in(&fixture.load()), ada);

        state.save_page_reports();
        assert_eq!(user_in(&fixture.load()), bob);
    }

    #[test]
    fn two_accounts_on_one_server_have_the_name_of_the_user() {
        fn log_in(state: &mut State, organization_id: OrganizationId, name: &str, email: &str) {
            let user = User::new(name, &[email]).unwrap();
            state.update_organization(organization_id, OrganizationUpdate::User(user));
        }
        fn accounts(state: &State) -> Vec<Option<Account>> {
            let snapshot = state.snapshot();
            snapshot
                .organizations
                .into_iter()
                .map(|organization| organization.account)
                .collect()
        }
        let user = |name: &str, email: &str, mark: &str| {
            Some(Account::User {
                name: name.to_owned(),
                email: email.to_owned(),
                mark: mark.to_owned(),
            })
        };
        let mut state = Fixture::new().load();
        let [first, elsewhere] = add(&mut state, &["a.test", "b.test"])[..] else {
            panic!("there are two organizations");
        };
        log_in(&mut state, first, "Ada", "ada@a.test");
        log_in(&mut state, elsewhere, "Ada", "ada@b.test");
        assert_eq!(accounts(&state), [None, None]);

        let mut organization = state.organizations().get(first).unwrap().clone();
        organization.user = None;
        let second = add_copy(&mut state, organization);
        let ada = user("Ada", "ada@a.test", "A");
        assert_eq!(
            accounts(&state),
            [ada.clone(), None, Some(Account::Unknown)]
        );

        // The page shows the login.
        state.update_page(second, |page| {
            page.server_answered();
            page.page_loaded(PageContent::Login);
        });
        assert_eq!(
            accounts(&state),
            [ada.clone(), None, Some(Account::LoggedOut)]
        );

        // The user stays known after that.
        log_in(&mut state, second, "Bob", "bob@a.test");
        let bob = user("Bob", "bob@a.test", "B");
        assert_eq!(accounts(&state), [ada, None, bob.clone()]);

        // Only one of them has moved yet.
        assert!(state.relocate_organization(first, info("moved.test")));
        assert_eq!(accounts(&state)[2], bob);

        log_in(&mut state, second, "Ada", "bob@a.test");
        assert_eq!(
            accounts(&state),
            [
                user("ada@a.test", "ada@a.test", "A"),
                None,
                user("bob@a.test", "bob@a.test", "B")
            ]
        );

        // Without an address, the name is all there is.
        log_in(&mut state, second, "Ada", "");
        let Some(Account::User { name, .. }) = &accounts(&state)[2] else {
            panic!("the user is known");
        };
        assert_eq!(name, "Ada");

        state.remove_organization(second).unwrap();
        assert_eq!(accounts(&state), [None, None]);
    }

    #[test]
    fn a_notification_says_which_account_it_is_for() {
        let mut state = Fixture::new().load();
        let first = add(&mut state, &["a.test"])[0];
        let user = User::new("Ada", &["ada@a.test"]).unwrap();
        state.update_organization(first, OrganizationUpdate::User(user));
        let title = |state: &State, organization_id| {
            state.notification_title(organization_id, "Bob".to_owned())
        };
        assert_eq!(title(&state, first), "Bob");

        let mut organization = state.organizations().get(first).unwrap().clone();
        organization.user = None;
        let second = add_copy(&mut state, organization);

        assert_eq!(title(&state, first), "Bob (Ada)");
        assert_eq!(title(&state, second), "Bob");
        assert_eq!(title(&state, OrganizationId::generate()), "Bob");
    }

    #[test]
    fn the_user_can_add_another_account() {
        let fixture = Fixture::new();
        let mut state = fixture.load();
        let [first, elsewhere] = add(&mut state, &["old.test", "b.test"])[..] else {
            panic!("there are two organizations");
        };
        let user = User::new("Ada", &["ada@a.test"]).unwrap();
        state.update_organization(first, OrganizationUpdate::User(user));
        assert!(state.relocate_organization(first, info("a.test")));
        state.show_view(View::AddOrganization);

        let second = state.add_account(first).unwrap();

        assert_eq!(state.view(), View::Organization);
        for state in [&state, &fixture.load()] {
            assert_eq!(state.organizations().ids(), [first, elsewhere, second]);
            assert_eq!(state.active_organization_id(), Some(second));
            let account = state.organizations().get(second).unwrap();
            assert_eq!(account.url, info("a.test").url);
            assert_eq!(account.name, "a.test");
            assert!(account.is_known_as(&info("old.test").url));
            assert_eq!(account.user, None);
        }

        // To add the address again opens the account that was used last.
        assert_eq!(
            state.add_organization(info("a.test")),
            Err(StateError::AlreadyAdded(second))
        );
        state.activate_organization(first).unwrap();
        state.activate_organization(elsewhere).unwrap();
        assert_eq!(
            state.add_organization(info("a.test")),
            Err(StateError::AlreadyAdded(first))
        );

        assert_eq!(
            state.add_account(OrganizationId::generate()),
            Err(StateError::UnknownOrganization)
        );
    }

    #[test]
    fn the_app_remembers_which_organization_the_user_used_last() {
        fn ids_by_use(state: &State) -> Vec<OrganizationId> {
            state
                .organizations_by_use()
                .iter()
                .map(|organization| organization.organization_id)
                .collect()
        }
        let fixture = Fixture::new();
        let mut state = fixture.load();
        let [a, b, c] = add(&mut state, &["a.test", "b.test", "c.test"])[..] else {
            panic!("there are three organizations");
        };
        assert_eq!(ids_by_use(&state), [c, b, a]);

        state.activate_organization(a).unwrap();
        state.activate_organization(b).unwrap();
        assert_eq!(ids_by_use(&state), [b, a, c]);

        // Only the active one is known after a start.
        state.take_unsaved_choice().unwrap().save().unwrap();
        let mut state = fixture.load();
        assert_eq!(ids_by_use(&state), [b, a, c]);
        state.activate_organization(c).unwrap();
        assert_eq!(ids_by_use(&state), [c, b, a]);

        state.remove_organization(c).unwrap();
        assert_eq!(ids_by_use(&state), [b, a]);
    }

    #[test]
    fn a_link_opens_where_the_user_is_logged_in() {
        fn ids_for_links(state: &State) -> Vec<OrganizationId> {
            state
                .organizations_for_links()
                .iter()
                .map(|organization| organization.organization_id)
                .collect()
        }
        let mut state = Fixture::new().load();
        let [a, b, c] = add(&mut state, &["a.test", "b.test", "c.test"])[..] else {
            panic!("there are three organizations");
        };
        assert_eq!(ids_for_links(&state), [c, b, a]);

        for (logged_out_id, order) in [(c, [b, a, c]), (a, [b, c, a]), (b, [c, b, a])] {
            state.update_page(logged_out_id, |page| {
                page.server_answered();
                page.page_loaded(PageContent::Login);
            });
            assert_eq!(ids_for_links(&state), order);
        }
    }

    #[test]
    fn a_new_order_is_saved() {
        let fixture = Fixture::new();
        let mut state = fixture.load();
        let [a, b, c] = add(&mut state, &["a.test", "b.test", "c.test"])[..] else {
            panic!("there are three organizations");
        };

        for (organization_id, step_count, order) in [
            (a, 1, [b, a, c]),
            (a, 1, [b, c, a]),
            (c, -1, [c, b, a]),
            (b, 0, [c, b, a]),
            (c, 2, [b, a, c]),
            (c, 1, [b, a, c]),
            (a, -9, [a, b, c]),
            (a, 9, [b, c, a]),
        ] {
            state
                .move_organization(organization_id, step_count)
                .unwrap();

            for state in [&state, &fixture.load()] {
                assert_eq!(state.organizations().ids(), order);
                assert_eq!(state.active_organization_id(), Some(c));
            }
        }
        assert_eq!(
            state.move_organization(OrganizationId::generate(), 1),
            Err(StateError::UnknownOrganization)
        );
    }

    #[test]
    fn a_move_that_changes_nothing_keeps_an_earlier_error() {
        let mut state = Fixture::new().load();
        let ids = add(&mut state, &["a.test", "b.test"]);
        state.show_save_error(Some(SaveError::Failed));

        state.move_organization(ids[0], -1).unwrap();
        let snapshot = state.snapshot();
        assert_eq!(snapshot.save_error, Some(SaveError::Failed));
        assert_eq!(snapshot.moved_organization_id, None);

        state.move_organization(ids[0], 1).unwrap();
        let snapshot = state.snapshot();
        assert_eq!(snapshot.save_error, None);
        assert_eq!(snapshot.moved_organization_id, Some(ids[0]));
    }

    #[test]
    fn the_user_can_switch_even_if_nothing_can_be_saved() {
        let fixture = Fixture::new();
        let mut state = fixture.load();
        let ids = add(&mut state, &["a.test", "b.test"]);
        fixture.break_config_folder();

        state.activate_organization(ids[0]).unwrap();

        assert_eq!(state.active_organization_id(), Some(ids[0]));
    }

    #[test]
    fn a_setting_is_changed_and_saved() {
        let fixture = Fixture::new();
        let mut state = fixture.load();

        state.change_setting("mute_sounds", json!(true)).unwrap();

        assert!(state.settings().settings.mute_sounds);
        assert!(fixture.load().settings().settings.mute_sounds);
    }

    #[test]
    fn an_invalid_setting_is_refused() {
        let mut state = Fixture::new().load();

        for (name, value) in [
            ("mute_sounds", json!("yes")),
            ("mute_everything", json!(true)),
        ] {
            assert_eq!(
                state.change_setting(name, value),
                Err(StateError::InvalidSetting(name.to_owned()))
            );
        }
        assert_eq!(state.settings().settings, Settings::default());
    }

    #[test]
    fn several_settings_are_changed_together_or_not_at_all() {
        let fixture = Fixture::new();
        let change =
            |state: &mut State, values: Value| state.change_settings(values.as_object().unwrap());
        let mut state = fixture.load();
        let pac = json!({"proxy_mode": "manual", "proxy_pac_url": "https://a.test/proxy.pac"});
        change(&mut state, pac).unwrap();
        let saved = state.settings().settings;

        let result = change(
            &mut state,
            json!({"proxy_pac_url": null, "proxy_rules": "a b"}),
        );

        assert_eq!(
            result,
            Err(StateError::InvalidSetting("proxy_rules".to_owned()))
        );
        assert_eq!(state.settings().settings, saved);
        assert_eq!(fixture.load().settings().settings, saved);
    }

    #[test]
    fn an_administrators_setting_cannot_be_changed() {
        let fixture = Fixture::new();
        fixture.write(
            "config/settings.json",
            &json!({"update_automatically": true}),
        );
        fixture.write("global_config.json", &json!({"autoUpdate": false}));
        let mut state = fixture.load();

        assert!(!state.settings().settings.update_automatically);
        assert_eq!(
            state.change_setting("update_automatically", json!(true)),
            Err(StateError::Managed)
        );
        let both = json!({"mute_sounds": true, "update_automatically": true});
        assert_eq!(
            state.change_settings(both.as_object().unwrap()),
            Err(StateError::Managed)
        );
        assert!(!state.settings().settings.mute_sounds);
    }

    #[test]
    fn a_custom_css_file_that_is_gone_is_reported_once() {
        let (gone, other) = (Path::new("/gone.css"), Path::new("/other.css"));
        let fixture = Fixture::new();
        let mut state = fixture.load();
        state
            .change_setting("custom_css_file", json!(gone))
            .unwrap();

        assert_eq!(state.forget_custom_css_file(other), Ok(false));
        assert_eq!(state.forget_custom_css_file(gone), Ok(true));
        assert_eq!(fixture.load().settings().settings.custom_css_file, None);
        assert_eq!(state.forget_custom_css_file(gone), Ok(false));

        fixture.write("global_config.json", &json!({"customCSS": gone}));
        let mut state = fixture.load();
        assert_eq!(state.forget_custom_css_file(gone), Ok(false));
        assert_eq!(
            state.settings().settings.custom_css_file.as_deref(),
            Some(gone)
        );
    }

    #[test]
    fn a_removed_organization_leaves_nothing_behind() {
        let mut state = Fixture::new().load();
        let ids = add(&mut state, &["a.test"]);
        state.set_unread_count(ids[0], 3);

        state.remove_organization(ids[0]).unwrap();

        assert_eq!(state.unread_counts().total(), 0);
        assert!(!state.set_unread_count(ids[0], 3));
        assert_eq!(state.update_page(ids[0], |_| ()), None);
    }

    #[test]
    fn a_change_that_cannot_be_saved_is_undone() {
        let fixture = Fixture::new();
        let mut state = fixture.load();
        let organization_id = state.add_organization(info("a.test")).unwrap();
        state.add_organization(info("c.test")).unwrap();
        fixture.break_config_folder();

        assert_eq!(
            state.add_organization(info("b.test")),
            Err(SaveError::Failed.into())
        );
        assert_eq!(
            state.add_account(organization_id),
            Err(SaveError::Failed.into())
        );
        assert_eq!(
            state.move_organization(organization_id, 1),
            Err(SaveError::Failed.into())
        );
        assert_eq!(
            state.remove_organization(organization_id),
            Err(SaveError::Failed.into())
        );
        assert_eq!(
            state.change_setting("do_not_disturb", json!(true)),
            Err(SaveError::Failed.into())
        );
        assert_eq!(names(&state), ["a.test", "c.test"]);
        assert!(!state.settings().settings.do_not_disturb);
    }

    #[test]
    fn an_error_is_shown_until_a_change_is_saved() {
        let mut state = Fixture::new().load();
        state.show_save_error(Some(SaveError::Failed));
        assert_eq!(state.snapshot().save_error, Some(SaveError::Failed));

        state.change_setting("do_not_disturb", json!(true)).unwrap();

        assert_eq!(state.snapshot().save_error, None);
    }

    #[cfg(unix)]
    #[test]
    fn the_user_learns_which_folder_the_app_may_not_write_to() {
        use std::os::unix::fs::PermissionsExt;

        let fixture = Fixture::new();
        let mut state = fixture.load();
        state.add_organization(info("a.test")).unwrap();
        let folder = &fixture.folders.config;
        fs::set_permissions(folder, fs::Permissions::from_mode(0o500)).unwrap();
        // Permissions don't stop the root user, whom containers often have.
        if fs::write(folder.join("test"), "").is_ok() {
            return;
        }

        let result = state.change_setting("do_not_disturb", json!(true));

        assert_eq!(result, Err(SaveError::NotAllowed(folder.clone()).into()));
    }

    #[test]
    fn the_title_names_what_the_window_shows() {
        let mut state = Fixture::new().load();
        assert_eq!(state.window_content(), WindowContent::AddOrganization);

        let organization_id = add(&mut state, &["a.test"])[0];
        assert_eq!(
            state.window_content(),
            WindowContent::Organization(state.organizations().get(organization_id).unwrap())
        );

        state.show_view(View::AddOrganization);
        assert_eq!(state.window_content(), WindowContent::AddOrganization);
        state.show_view(View::Settings);
        assert_eq!(state.window_content(), WindowContent::Settings);

        state.activate_organization(organization_id).unwrap();
        assert_eq!(
            state.window_content(),
            WindowContent::Organization(state.organizations().get(organization_id).unwrap())
        );
    }

    #[test]
    fn a_new_organization_is_shown_at_once() {
        let mut state = Fixture::new().load();
        state.show_view(View::AddOrganization);

        state.add_organization(info("a.test")).unwrap();

        assert_eq!(state.snapshot().view, View::Organization);
    }
}
