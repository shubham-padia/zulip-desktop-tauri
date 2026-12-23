use std::{
    collections::{HashMap, HashSet},
    io,
    path::{Path, PathBuf},
    time::Instant,
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;
use ts_rs::TS;
use url::Url;

use crate::{
    Account, Connection, ConnectionProblem, EffectiveSettings, ElectronImport, EnterpriseConfig,
    IconError, ImportRecord, JsonFile, JsonFileError, Organization, OrganizationId, PageState,
    Platform, Proxy, ProxyProblem, SavedOrganizations, SavedSettings, ServerInfo, ServerUrl,
    Settings, UnreadCounts, UpdateStatus, User, organization_icons::OrganizationIcons,
    server_client::loses_encryption,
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
    organizations_file: JsonFile,
    organizations_copy: JsonFile,
    settings_file: JsonFile,
    saved: SavedOrganizations,
    icons: OrganizationIcons,
    settings: SavedSettings,
    /// Whether a part of the saved settings could not be read.
    are_settings_damaged: bool,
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

/// What the app's own page needs in order to draw itself.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Snapshot {
    pub organizations: Vec<OrganizationSnapshot>,
    pub active_organization_id: Option<OrganizationId>,
    /// Those that came from zulip-desktop since the app started. Their logins
    /// didn't.
    pub imported_organization_ids: Vec<OrganizationId>,
    /// The one that the user moved last, for a screen reader to say where it is.
    pub moved_organization_id: Option<OrganizationId>,
    pub settings: EffectiveSettings,
    pub app_version: String,
    pub updated_by_package_manager: bool,
    pub update: UpdateStatus,
    /// What the app can't do with the proxy in `settings`.
    pub proxy_problem: Option<ProxyProblem>,
    /// Whether `settings` has another proxy than the one that the app uses.
    pub needs_restart: bool,
    pub view: View,
    /// Why the last change that the user made was undone.
    pub save_error: Option<SaveError>,
    pub is_full_screen: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct OrganizationSnapshot {
    pub organization_id: OrganizationId,
    pub name: String,
    pub account: Option<Account>,
    pub url: ServerUrl,
    /// The app's own copy, if there is one.
    pub icon_url: Option<Url>,
    pub unread_count: u32,
    pub connection: Connection,
    /// Whether its page is loading, also if the user still sees the old one.
    pub is_loading: bool,
    pub can_go_back: bool,
    /// The version of the server, if that is too old for this app.
    pub outdated_version: Option<String>,
    pub can_disconnect: bool,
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
    /// Loads what was saved.
    ///
    /// # Errors
    ///
    /// Returns an error if a file exists and can't be accessed. Going on would
    /// replace it.
    pub fn load(folders: &Folders, app: AppInfo) -> Result<Self, JsonFileError> {
        let organizations_file = JsonFile::new(folders.config.join(SavedOrganizations::FILE_NAME));
        let organizations_copy = JsonFile::new(folders.config.join(SavedOrganizations::COPY_NAME));
        let settings_file = JsonFile::new(folders.config.join("settings.json"));
        let mut organizations = load(&organizations_file, SavedOrganizations::from_json)?;
        if let Some(saved) = organizations.as_mut().filter(|saved| saved.is_incomplete())
            && let Ok(Some(copy)) = organizations_copy.read()
        {
            saved.restore(&SavedOrganizations::from_json(&copy).0);
            log_error(organizations_file.write(saved));
        }
        let mut are_settings_damaged = false;
        let settings = load(&settings_file, |json| {
            let (settings, problems) = SavedSettings::from_json(json);
            are_settings_damaged = !problems.is_empty();
            (settings, problems)
        })?;
        let is_first_run = organizations.is_none() && settings.is_none();

        let mut state = Self {
            app,
            organizations_file,
            organizations_copy,
            settings_file,
            saved: organizations.unwrap_or_default(),
            icons: OrganizationIcons::default(),
            settings: settings.unwrap_or_default(),
            are_settings_damaged,
            enterprise: read_enterprise_config(&folders.enterprise_config),
            unread_counts: UnreadCounts::default(),
            used_organization_ids: Vec::new(),
            pages: HashMap::new(),
            relocated: HashSet::new(),
            update: UpdateStatus::default(),
            proxy: Proxy::System,
            moved_organization_id: None,
            imported_organization_ids: Vec::new(),
            unimported_organizations_folder: None,
            unimported_settings_folder: None,
            view: View::default(),
            save_error: None,
            is_full_screen: false,
        };
        if let Some(folder) = &folders.electron_data {
            let record_file = JsonFile::new(folders.config.join(ImportRecord::FILE_NAME));
            state.import(folder, &record_file, is_first_run);
        }
        state.add_preset_organizations();
        state.activate_an_organization();
        state.remember_use();
        log_error(state.organizations_copy.write(&state.saved));
        state.proxy = state.settings().proxy();
        state.icons = OrganizationIcons::load(
            folders.config.join("organization-icons"),
            state
                .organizations()
                .iter()
                .filter_map(|organization| organization.icon_url.as_ref()),
        );
        Ok(state)
    }

    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        let settings = self.settings();
        let new_proxy = settings.proxy();
        let may_connect = self.proxy().is_ok();
        let organizations = self
            .saved
            .organizations
            .iter()
            .map(|organization| {
                let organization_id = organization.organization_id;
                let page = self.page(organization_id);
                OrganizationSnapshot {
                    organization_id,
                    name: organization.name.clone(),
                    account: self.account(organization),
                    url: organization.url.clone(),
                    icon_url: organization.icon_url.as_ref().and_then(|url| {
                        // The app's own page loads this.
                        let copy_url = self.icons.copy_url(url);
                        copy_url.or_else(|| may_connect.then(|| url.clone()))
                    }),
                    unread_count: self.unread_counts.get(organization_id),
                    connection: if may_connect {
                        page.connection()
                    } else {
                        Connection::Failed {
                            problem: if self.enterprise.is_unusable {
                                ConnectionProblem::UnusableEnterpriseConfig
                            } else {
                                ConnectionProblem::ProxyUnsupported
                            },
                            next_attempt: None,
                        }
                    },
                    is_loading: page.is_loading,
                    can_go_back: page.can_go_back,
                    outdated_version: organization.outdated_version().map(str::to_owned),
                    can_disconnect: self.can_disconnect(organization),
                }
            })
            .collect();
        Snapshot {
            organizations,
            active_organization_id: self.saved.active_organization_id,
            imported_organization_ids: self.imported_organization_ids.clone(),
            moved_organization_id: self.moved_organization_id,
            settings,
            app_version: self.app.version.clone(),
            updated_by_package_manager: self.app.updated_by_package_manager,
            update: self.update.clone(),
            proxy_problem: new_proxy.problem(Platform::CURRENT),
            needs_restart: new_proxy != self.proxy,
            view: self.view,
            save_error: self.save_error.clone(),
            is_full_screen: self.is_full_screen,
        }
    }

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

    /// The folder with a copy of the list of organizations, if the app could
    /// not read all of it. Only the user knows what is missing.
    #[must_use]
    pub fn damaged_organizations_folder(&self) -> Option<&Path> {
        self.organizations_file
            .path()
            .parent()
            .filter(|_| self.saved.is_incomplete())
    }

    /// The folder with the damaged settings, if the app could not read all of
    /// them. It uses the default for the others, and the user may rely on what
    /// they chose, such as a proxy.
    ///
    /// This is the folder of zulip-desktop if its settings could not be
    /// imported and the user doesn't know that yet.
    #[must_use]
    pub fn damaged_settings_folder(&self) -> Option<&Path> {
        let own_folder = self.settings_file.path().parent();
        self.unimported_settings_folder
            .as_deref()
            .or(own_folder.filter(|_| self.are_settings_damaged))
    }

    /// The folder with the list of zulip-desktop, if this start of the app
    /// could not import all of it and the user doesn't know that yet.
    #[must_use]
    pub fn unimported_organizations_folder(&self) -> Option<&Path> {
        self.unimported_organizations_folder.as_deref()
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
                    || organization.url.invitation(url.as_str()).is_some());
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

        let icon_url = organization.icon_url.clone();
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
        // Another account on the same server has the same icon.
        let is_used = |url: &Url| {
            let mut organizations = self.saved.organizations.iter();
            organizations.any(|organization| organization.icon_url.as_ref() == Some(url))
        };
        if let Some(url) = icon_url.filter(|url| !is_used(url)) {
            self.icons.remove(&url);
        }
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
        self.keep_organizations(saved);
        self.view = View::Organization;
        self.remember_use();
        Ok(())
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
    #[must_use]
    pub fn organizations_by_use(&self) -> Vec<&Organization> {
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
    pub fn take_missing_icons(&mut self, now: Instant) -> Vec<Url> {
        if self.proxy().is_err() {
            return Vec::new();
        }
        let icon_urls = self.saved.organizations.iter();
        icon_urls
            .filter_map(|organization| organization.icon_url.as_ref())
            .filter(|url| self.icons.start_attempt(url, now))
            .cloned()
            .collect()
    }

    /// Makes the app load a missing icon at once, because the server is back.
    pub fn retry_icon(&mut self, organization_id: OrganizationId) {
        let organization = self.saved.organizations.get(organization_id);
        if let Some(url) = organization.and_then(|organization| organization.icon_url.as_ref()) {
            self.icons.forget_attempt(url);
        }
    }

    /// Keeps a copy of an icon, to show it while the server is down.
    ///
    /// # Errors
    ///
    /// Returns an error if this isn't a picture, or can't be written.
    pub fn save_icon(&mut self, icon_url: &Url, content: &[u8]) -> Result<(), IconError> {
        self.icons.save(icon_url, content)
    }

    /// Reads the copy of an icon by its name in the snapshot. Also returns its
    /// type, such as `image/png`.
    #[must_use]
    pub fn read_icon(&self, name: &str) -> Option<(&'static str, Vec<u8>)> {
        self.icons.read(name)
    }

    /// Saves what pages have said, before the app ends.
    pub fn save_page_reports(&self) {
        // `save` logs the error.
        let _ = save(&self.organizations_file, &self.saved);
    }

    /// Whether to follow the server of an organization to the address that it
    /// gives. The app still has to ask that address, because a server can be set
    /// up with a wrong one.
    ///
    /// It follows each server only once until it stops. Two addresses could name
    /// each other. And it doesn't follow a server to an address in the list,
    /// unless the user has two accounts there and the other one moved first.
    #[must_use]
    pub fn may_relocate(&self, organization_id: OrganizationId, url: &ServerUrl) -> bool {
        let Some(organization) = self.organizations().get(organization_id) else {
            return false;
        };
        !self.relocated.contains(&organization_id)
            && !loses_encryption(organization.url.as_url(), url.as_url())
            && organization.url != *url
            && self
                .organizations()
                .iter()
                .filter(|other| other.url == *url)
                .all(|other| other.has_same_server(organization))
    }

    /// Follows the server of an organization to its new address. Everything
    /// that is known about the old page is out of date then.
    ///
    /// Returns whether this was possible. See `may_relocate`.
    pub fn relocate_organization(
        &mut self,
        organization_id: OrganizationId,
        info: ServerInfo,
    ) -> bool {
        if !self.may_relocate(organization_id, &info.url) {
            return false;
        }
        let mut saved = self.saved.clone();
        saved
            .organizations
            .relocate(organization_id, info.url.clone());
        saved.organizations.refresh(organization_id, info);
        self.keep_organizations(saved);
        self.forget_page(organization_id);
        self.relocated.insert(organization_id);
        true
    }

    /// Whether an organization is here a second time, because an administrator
    /// chose it by an address that only leads to it. The app still has to ask the
    /// other address, as in `may_relocate`.
    ///
    /// This is only so while the app knows nothing else about it and the user
    /// isn't logged in there, because removing it deletes its data. And if both
    /// have an address in common, it is another account that the user added.
    #[must_use]
    pub fn is_repeated_preset(&self, organization_id: OrganizationId, url: &ServerUrl) -> bool {
        let Some(organization) = self.organizations().get(organization_id) else {
            return false;
        };
        let mut existing = self
            .organizations()
            .iter()
            .filter(|existing| existing.url == *url)
            .peekable();
        organization.zulip_version.is_none()
            && self.is_preset(organization)
            && !self.page(organization_id).is_in_use()
            && !loses_encryption(organization.url.as_url(), url.as_url())
            && existing.peek().is_some()
            && existing.all(|existing| !existing.has_same_server(organization))
    }

    /// Removes an organization that is here a second time. The other one belongs
    /// to the administrator from then on, with every account that the user has
    /// there.
    ///
    /// Returns whether this was possible. See `is_repeated_preset`.
    pub fn remove_repeated_preset(
        &mut self,
        organization_id: OrganizationId,
        url: &ServerUrl,
    ) -> bool {
        if !self.is_repeated_preset(organization_id, url) {
            return false;
        }
        let mut saved = self.saved.clone();
        let Some(repeated) = saved.organizations.remove(organization_id) else {
            return false;
        };
        saved.organizations.add_earlier_url(url, &repeated.url);
        saved.removed_organization_ids.push(organization_id);
        if saved.active_organization_id == Some(organization_id) {
            saved.active_organization_id = saved
                .organizations
                .with_url(url)
                .map(|existing| existing.organization_id);
        }
        self.keep_organizations(saved);
        self.forget_page(organization_id);
        self.remember_use();
        true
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
        save(&self.organizations_file, saved)?;
        log_error(self.organizations_copy.write(saved));
        Ok(())
    }

    fn save_settings(&mut self, settings: SavedSettings) -> Result<(), StateError> {
        save(&self.settings_file, &settings)?;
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
        if import.has_new_problem(&mut record) {
            self.unimported_organizations_folder = Some(folder.join("config"));
        }
        if import.has_new_settings_problem(&mut record) {
            self.unimported_settings_folder = Some(folder.join("config"));
        }
        // If the app stops before the end, the next start goes on.
        log_error(record_file.write(&record));
        let mut organizations = self.saved.clone();
        let mut settings = self.settings.clone();
        log_all(&import.apply(&mut organizations, &mut settings.settings, &mut record));
        self.imported_organization_ids = organizations
            .organizations
            .ids()
            .into_iter()
            .filter(|organization_id| self.organizations().get(*organization_id).is_none())
            .collect();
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
            if saved.organizations.known_as(url).is_none() {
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
    let config = match JsonFile::new(path.to_owned()).read() {
        Ok(None) => EnterpriseConfig::default(),
        Ok(Some(json)) => EnterpriseConfig::from_json(&json),
        Err(error) => EnterpriseConfig::unusable(error.to_string()),
    };
    for problem in &config.problems {
        log::warn!("{}: {problem}", path.display());
    }
    config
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

    use serde_json::json;
    use tempfile::TempDir;

    use super::*;
    use crate::PageContent;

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

        /// Nothing can be written if a file is in the place of the folder.
        fn break_config_folder(&self) {
            fs::remove_dir_all(&self.folders.config).unwrap();
            fs::write(&self.folders.config, "").unwrap();
        }

        fn load(&self) -> State {
            State::load(&self.folders, AppInfo::default()).unwrap()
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
    fn it_imports_from_zulip_desktop_once() {
        let fixture = Fixture::new();
        let domains = json!({"domains": [{"url": "https://a.test", "alias": "A"}]});
        fixture.write("electron/config/domain.json", &domains);
        fixture.write("electron/config/settings.json", &json!({"silent": true}));

        let mut state = fixture.load();
        assert_eq!(names(&state), ["A"]);
        assert!(state.settings().settings.mute_sounds);
        let imported = [state.active_organization_id().unwrap()];
        state.add_organization(info("b.test")).unwrap();
        // The user has to log in again only to the first one.
        assert_eq!(state.snapshot().imported_organization_ids, imported);

        fixture.write("electron/config/domain.json", &json!({"domains": []}));
        let state = fixture.load();
        assert_eq!(names(&state), ["A", "b.test"]);
        assert_eq!(state.snapshot().imported_organization_ids, []);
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

        let mut state = fixture.load();
        assert_eq!(names(&state), ["A"]);
        let organization_id = state.active_organization_id().unwrap();
        state.remove_organization(organization_id).unwrap();
        assert!(fixture.load().organizations().is_empty());
    }

    #[test]
    fn it_tells_once_that_an_import_is_incomplete() {
        let good = json!({"url": "https://a.test", "alias": "A"});
        let all = json!({"domains": [good]}).to_string();
        let some = json!({"domains": [good, {"alias": "No address"}]}).to_string();
        for (content, is_incomplete) in [
            (all, false),
            ("{}".to_owned(), false),
            (some, true),
            (String::new(), true),
            ("{".to_owned(), true),
            ("[]".to_owned(), true),
            (r#"{"domains": {}}"#.to_owned(), true),
        ] {
            let fixture = Fixture::new();
            fixture.write("electron/config/domain.json", &json!({}));
            let folder = fixture.folder.path().join("electron/config");
            fs::write(folder.join("domain.json"), content).unwrap();

            assert_eq!(
                fixture.load().unimported_organizations_folder(),
                is_incomplete.then_some(folder.as_path())
            );
            assert_eq!(fixture.load().unimported_organizations_folder(), None);
        }
    }

    #[test]
    fn it_tells_once_that_settings_could_not_be_imported() {
        // zulip-desktop doesn't write its files in one step, so a power cut can
        // leave an empty one.
        for content in ["", "\0\0\0", r#"{"proxyRules": "proxy.te"#, "[]"] {
            let fixture = Fixture::new();
            fixture.write("electron/config/domain.json", &json!({}));
            let folder = fixture.folder.path().join("electron/config");
            fs::write(folder.join("settings.json"), content).unwrap();

            assert_eq!(
                fixture.load().damaged_settings_folder(),
                Some(folder.as_path())
            );
            assert_eq!(fixture.load().damaged_settings_folder(), None);
        }
    }

    #[test]
    fn it_does_not_miss_settings_that_it_has_imported() {
        let fixture = Fixture::new();
        let folder = fixture.folder.path().join("electron/config");
        fixture.write("electron/config/settings.json", &json!({"silent": true}));
        // With this, the app imports again at the next start.
        fs::write(folder.join("domain.json"), "{").unwrap();
        fixture.load();

        fs::write(folder.join("settings.json"), "{").unwrap();
        assert_eq!(fixture.load().damaged_settings_folder(), None);
    }

    #[test]
    fn it_tells_once_that_organizations_are_missing() {
        let fixture = Fixture::new();
        let good = json!({
            "organization_id": OrganizationId::generate(),
            "name": "A",
            "url": "https://a.test",
            "icon_url": null,
            "zulip_version": null,
            "zulip_feature_level": 0,
        });
        let damaged = json!({"organizations": [good, {"name": "B"}]});
        for (content, expected) in [(damaged.to_string(), vec!["A"]), ("{".to_owned(), vec![])] {
            fixture.write("config/settings.json", &json!({"mute_sounds": "yes"}));
            assert_eq!(fixture.load().damaged_organizations_folder(), None);

            let file = fixture.folders.config.join("organizations.json");
            fs::write(&file, content).unwrap();
            let state = fixture.load();
            assert_eq!(names(&state), expected);
            let folder = state.damaged_organizations_folder().unwrap();
            assert!(folder.join("organizations.backup-1.json").exists());

            assert_eq!(fixture.load().damaged_organizations_folder(), None);
            fs::remove_file(file).unwrap();
        }
    }

    #[test]
    fn a_damaged_list_comes_back_from_its_copy() {
        for is_all_damaged in [false, true] {
            let fixture = Fixture::new();
            let mut state = fixture.load();
            add(&mut state, &["a.test", "b.test", "c.test"]);
            let ids = state.organizations().ids();
            state.remove_organization(ids[0]).unwrap();
            state.activate_organization(ids[1]).unwrap();

            let file = fixture.folders.config.join("organizations.json");
            let mut json: Value =
                serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
            json["organizations"][0]["url"] = json!("damaged");
            let content = if is_all_damaged {
                "{".to_owned()
            } else {
                json.to_string()
            };
            fs::write(&file, content).unwrap();

            let state = fixture.load();
            assert_eq!(state.organizations().ids(), ids[1..]);
            assert_eq!(state.removed_organization_ids(), [ids[0]]);
            assert_eq!(state.active_organization_id(), Some(ids[1]));
            assert_eq!(state.damaged_organizations_folder(), None);
            assert_eq!(fixture.load().organizations().ids(), ids[1..]);
        }
    }

    #[test]
    fn it_tells_once_that_settings_are_damaged() {
        let fixture = Fixture::new();
        assert_eq!(fixture.load().damaged_settings_folder(), None);
        for content in ["{", "[]", r#"{"mute_sounds": "yes"}"#] {
            let file = fixture.folders.config.join("settings.json");
            fs::create_dir_all(&fixture.folders.config).unwrap();
            fs::write(&file, content).unwrap();

            let state = fixture.load();
            assert_eq!(
                state.damaged_settings_folder(),
                Some(fixture.folders.config.as_path())
            );
            assert_eq!(state.damaged_organizations_folder(), None);

            assert_eq!(fixture.load().damaged_settings_folder(), None);
        }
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

        // Nothing comes back that the user could have removed.
        let mut state = fixture.load();
        add(&mut state, &["b.test"]);
        state
            .remove_organization(state.organizations().id_at(0).unwrap())
            .unwrap();
        fs::write(fixture.folder.path().join("config/import.json"), "{").unwrap();
        assert_eq!(names(&fixture.load()), ["b.test"]);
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
    fn an_administrator_can_use_an_editor_that_marks_the_encoding() {
        let fixture = Fixture::new();
        let content = "\u{feff}{\"presetOrganizations\": [\"a.test\"]}";
        fs::write(&fixture.folders.enterprise_config, content).unwrap();

        let state = fixture.load();
        assert!(!state.has_unusable_enterprise_config());
        assert_eq!(names(&state), ["a.test"]);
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
        let shown = |state: &State| state.snapshot().organizations[0].icon_url.clone().unwrap();
        let now = Instant::now();
        let is_missing = |state: &mut State| !state.take_missing_icons(now).is_empty();
        assert_eq!(shown(&state), icon_url);
        assert!(is_missing(&mut state));
        assert!(!is_missing(&mut state));

        state.retry_icon(organization_id);
        assert!(is_missing(&mut state));

        state.save_icon(&icon_url, b"GIF89a").unwrap();
        let mut state = fixture.load();
        let copy_url = shown(&state);
        assert_ne!(copy_url, icon_url);
        let name = copy_url.path().trim_start_matches('/');
        assert_eq!(
            state.read_icon(name),
            Some(("image/gif", b"GIF89a".to_vec()))
        );
        assert!(!is_missing(&mut state));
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
        state.save_icon(&icon_url, b"GIF89a").unwrap();
        let copy_url = state.snapshot().organizations[0].icon_url.clone().unwrap();
        let name = copy_url.path().trim_start_matches('/');
        let copy = fixture.folders.config.join("organization-icons").join(name);

        state.remove_organization(organization_id).unwrap();
        assert!(copy.exists());
        state.remove_organization(account_id).unwrap();
        assert!(!copy.exists());
        assert_eq!(state.read_icon(name), None);

        // It is needed at once if the user connects again.
        state.add_organization(info).unwrap();
        assert_eq!(state.take_missing_icons(now), [icon_url]);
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
        let organization = &state.snapshot().organizations[0];
        assert!(organization.icon_url.is_some());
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
    fn a_damaged_enterprise_config_does_not_stop_the_app() {
        let fixture = Fixture::new();
        fixture.load().add_organization(info("a.test")).unwrap();
        fs::write(&fixture.folders.enterprise_config, "{").unwrap();

        let state = fixture.load();

        // The user has to be told, and nothing may go around a proxy that the
        // file could have chosen.
        assert!(state.has_unusable_enterprise_config());
        assert_eq!(state.proxy(), Err(ProxyProblem::NoUsableServer));
        assert_eq!(
            state.snapshot().organizations[0].connection,
            Connection::Failed {
                problem: ConnectionProblem::UnusableEnterpriseConfig,
                next_attempt: None,
            }
        );
        assert!(!state.settings().settings.update_automatically);
    }

    #[test]
    fn a_missing_enterprise_config_changes_nothing() {
        let state = Fixture::new().load();

        assert!(!state.has_unusable_enterprise_config());
        assert_eq!(state.proxy(), Ok(&Settings::default().proxy()));
        assert!(state.settings().settings.update_automatically);
    }

    #[test]
    fn a_file_that_cannot_be_read_stops_the_app() {
        let fixture = Fixture::new();
        fs::create_dir_all(fixture.folders.config.join("settings.json")).unwrap();

        assert!(State::load(&fixture.folders, AppInfo::default()).is_err());
    }

    fn info(address: &str) -> ServerInfo {
        ServerInfo {
            zulip_version: Some("12.0".to_owned()),
            zulip_feature_level: 450,
            ..ServerInfo::not_yet_known(ServerUrl::from_user_input(address).unwrap())
        }
    }

    fn add(state: &mut State, addresses: &[&str]) -> Vec<OrganizationId> {
        addresses
            .iter()
            .map(|address| state.add_organization(info(address)).unwrap())
            .collect()
    }

    /// Adds another account on the server of an organization.
    fn add_account(state: &mut State, organization_id: OrganizationId) -> OrganizationId {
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
    fn an_organization_follows_its_server_to_a_new_address() {
        let fixture = Fixture::new();
        fixture.write(
            "global_config.json",
            &json!({"presetOrganizations": ["a.test"]}),
        );
        let mut state = fixture.load();
        let organization_id = state.organizations().id_at(0).unwrap();
        state.set_unread_count(organization_id, 3);

        assert!(state.relocate_organization(organization_id, info("moved.test")));

        assert_eq!(state.unread_counts().total(), 0);
        for state in [state, fixture.load()] {
            // The next start doesn't add the administrator's address again.
            assert_eq!(names(&state), ["moved.test"]);
            let organization = state.organizations().get(organization_id).unwrap();
            assert_eq!(organization.url, info("moved.test").url);
            assert!(state.is_preset(organization));
        }
    }

    #[test]
    fn an_organization_only_moves_to_a_free_and_safe_address() {
        let fixture = Fixture::new();
        let mut state = fixture.load();
        let ids = add(&mut state, &["a.test", "b.test"]);

        for (address, may_move) in [
            ("a.test", false),
            ("b.test", false),
            ("http://c.test", false),
            ("c.test", true),
            // Only once until the app stops.
            ("d.test", false),
            ("a.test", false),
        ] {
            let info = info(address);
            assert_eq!(state.may_relocate(ids[0], &info.url), may_move, "{address}");
            assert_eq!(state.relocate_organization(ids[0], info), may_move);
        }
        assert!(!state.relocate_organization(OrganizationId::generate(), info("e.test")));

        // The other address can name the first one again, but not in a loop.
        let mut state = fixture.load();
        assert!(state.relocate_organization(ids[0], info("a.test")));
        assert!(!state.relocate_organization(ids[0], info("c.test")));
    }

    #[test]
    fn two_accounts_follow_their_server() {
        let mut state = Fixture::new().load();
        let [first, unrelated] = add(&mut state, &["a.test", "b.test"])[..] else {
            panic!("there are two organizations");
        };
        let second = add_account(&mut state, first);

        assert!(state.relocate_organization(second, info("moved.test")));
        let [one, other] =
            [first, second].map(|organization_id| state.organizations().get(organization_id));
        assert!(one.unwrap().has_same_server(other.unwrap()));
        assert!(other.unwrap().has_same_server(one.unwrap()));
        assert!(!state.relocate_organization(unrelated, info("moved.test")));
        assert!(!state.relocate_organization(first, info("b.test")));
        assert!(state.relocate_organization(first, info("moved.test")));

        for organization_id in [first, second] {
            let organization = state.organizations().get(organization_id).unwrap();
            assert_eq!(organization.url, info("moved.test").url);
        }
    }

    #[test]
    fn an_administrator_can_choose_an_organization_that_the_user_has() {
        let fixture = Fixture::new();
        let mut state = fixture.load();
        let mut ids = add(&mut state, &["chat.test", "b.test"]);
        ids.push(add_account(&mut state, ids[0]));
        fixture.write(
            "global_config.json",
            &json!({"presetOrganizations": ["alias.test"]}),
        );
        let mut state = fixture.load();
        let preset_id = state.organizations().id_at(3).unwrap();
        state.activate_organization(preset_id).unwrap();

        for (organization_id, address) in [
            (ids[1], "chat.test"),
            (preset_id, "alias.test"),
            (preset_id, "new.test"),
            (preset_id, "http://chat.test"),
        ] {
            let url = info(address).url;
            assert!(
                !state.remove_repeated_preset(organization_id, &url),
                "{address}"
            );
        }
        assert!(state.remove_repeated_preset(preset_id, &info("chat.test").url));

        for state in [state, fixture.load()] {
            assert_eq!(state.organizations().ids(), ids);
            assert_eq!(state.active_organization_id(), Some(ids[0]));
            assert_eq!(state.removed_organization_ids(), [preset_id]);
            for organization_id in [ids[0], ids[2]] {
                assert!(state.is_preset(state.organizations().get(organization_id).unwrap()));
            }
        }
    }

    #[test]
    fn a_second_account_of_an_administrator_stays() {
        let fixture = Fixture::new();
        fixture.write(
            "global_config.json",
            &json!({"presetOrganizations": ["chat.test"]}),
        );
        let mut state = fixture.load();
        let first = state.organizations().id_at(0).unwrap();
        let second = add_account(&mut state, first);

        // The app knows nothing about the server yet.
        for organization_id in [first, second] {
            assert!(!state.remove_repeated_preset(organization_id, &info("chat.test").url));
        }

        assert!(state.relocate_organization(first, info("moved.test")));
        assert!(!state.remove_repeated_preset(second, &info("moved.test").url));
        assert_eq!(state.organizations().ids(), [first, second]);
    }

    #[test]
    fn an_administrator_can_choose_a_server_that_one_account_has_followed() {
        let fixture = Fixture::new();
        let mut state = fixture.load();
        let first = add(&mut state, &["a.test"])[0];
        let second = add_account(&mut state, first);
        assert!(state.relocate_organization(first, info("moved.test")));
        fixture.write(
            "global_config.json",
            &json!({"presetOrganizations": ["alias.test"]}),
        );
        let mut state = fixture.load();
        let preset_id = state.organizations().id_at(2).unwrap();

        assert!(state.remove_repeated_preset(preset_id, &info("moved.test").url));

        for organization_id in [first, second] {
            assert!(state.is_preset(state.organizations().get(organization_id).unwrap()));
        }
    }

    #[test]
    fn a_preset_organization_stays_once_its_server_is_known() {
        let fixture = Fixture::new();
        add(&mut fixture.load(), &["chat.test"]);
        fixture.write(
            "global_config.json",
            &json!({"presetOrganizations": ["alias.test"]}),
        );
        let mut state = fixture.load();
        let preset_id = state.organizations().id_at(1).unwrap();
        state.update_organization(preset_id, OrganizationUpdate::Info(info("alias.test")));

        assert!(!state.remove_repeated_preset(preset_id, &info("chat.test").url));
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
            assert_eq!(fixture.load().is_managed(), is_managed, "{config}");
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
        let mut state = fixture.load();
        assert_eq!(ids_by_use(&state), [b, a, c]);
        state.activate_organization(c).unwrap();
        assert_eq!(ids_by_use(&state), [c, b, a]);

        state.remove_organization(c).unwrap();
        assert_eq!(ids_by_use(&state), [b, a]);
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
    fn a_snapshot_describes_each_organization() {
        let fixture = Fixture::new();
        fixture.write(
            "global_config.json",
            &json!({"presetOrganizations": ["a.test"]}),
        );
        let mut state = fixture.load();
        let a = state.organizations().id_at(0).unwrap();
        let b = add(&mut state, &["b.test"])[0];
        assert!(state.set_unread_count(a, 3));
        assert!(!state.set_unread_count(a, 3));
        state.update_page(b, |page| page.is_loading = true);

        let snapshot = state.snapshot();

        assert_eq!(snapshot.active_organization_id, Some(b));
        let [first, second] = snapshot.organizations.as_slice() else {
            panic!()
        };
        assert_eq!(first.organization_id, a);
        assert_eq!((first.unread_count, second.unread_count), (3, 0));
        assert_eq!(first.connection, Connection::Loading);
        assert!(!first.is_loading && second.is_loading);
        assert!(!first.can_disconnect);
        assert!(second.can_disconnect);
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
    fn only_a_server_that_is_known_to_be_old_is_outdated() {
        let mut state = Fixture::new().load();
        let unknown = ServerInfo::not_yet_known(info("a.test").url);
        let old = ServerInfo {
            zulip_version: Some("3.4".to_owned()),
            zulip_feature_level: 64,
            ..info("b.test")
        };
        for info in [unknown, old, info("c.test")] {
            state.add_organization(info).unwrap();
        }

        let outdated: Vec<Option<String>> = state
            .snapshot()
            .organizations
            .into_iter()
            .map(|each| each.outdated_version)
            .collect();

        assert_eq!(outdated, [None, Some("3.4".to_owned()), None]);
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
