//! The logic of the Zulip desktop app.
//!
//! Nothing here depends on Tauri or on a running window, so that all of it can
//! be tested quickly and offline. The `zulip-desktop` crate connects it to the
//! operating system.

mod account;
mod add_organization;
mod backoff;
mod count_icon;
mod dictionaries;
mod downloads;
mod electron_import;
mod enterprise;
mod json_file;
mod latest_file;
mod links;
mod login_key;
mod organization;
mod organization_icons;
mod page_reports;
mod page_state;
mod private_folder;
mod proxy;
mod proxy_bypass;
mod proxy_rules;
mod proxy_server;
mod questioned_files;
mod rate_limit;
mod replace_file;
mod reset;
mod saved_organizations;
mod server_client;
mod server_info;
mod server_url;
mod settings;
mod state;
mod translation;
mod unread_counts;
mod update;
mod user_agent;
mod window_place;

pub use account::Account;
pub use add_organization::{FindOrganizationError, find_organization};
pub use backoff::Backoff;
pub use count_icon::{CountColors, count_icon};
pub use dictionaries::{default_spelling_languages, find_dictionaries, languages_to_check};
pub use downloads::{
    Destination, DownloadSource, Downloads, EndedDownload, asks_where_to_save, reserve_path,
    safe_file_name, upload_behind_login,
};
pub use electron_import::{ElectronImport, ImportRecord, last_used_folder};
pub use enterprise::{EffectiveSettings, EnterpriseConfig};
pub use json_file::{JsonFile, JsonFileError, Loaded};
pub use latest_file::UnsavedChoice;
pub use links::{
    LinkAction, address_in, is_for_another_page, is_uploaded_file, link_page, may_navigate,
};
pub use login_key::LoginKey;
pub use organization::{DuplicateId, Organization, OrganizationId, OrganizationList, User};
pub use organization_icons::IconError;
pub use page_reports::{PageReport, PageReports};
pub use page_state::{
    CertificateProblem, Connection, ConnectionProblem, LoginSiteFailure, LoginSiteProblem,
    PageContent, PageState,
};
pub use private_folder::make_private_folder;
pub use proxy::{PacUrl, Proxy, ProxyMode, ProxyProblem};
pub use proxy_bypass::ProxyBypass;
pub use proxy_rules::ProxyRules;
pub use proxy_server::{ProxyError, ProxyServer};
pub use questioned_files::questioned_upload;
pub use rate_limit::RateLimit;
pub use replace_file::{rename_file, replace_file};
pub use reset::{Reset, ResetError};
pub use saved_organizations::SavedOrganizations;
pub use server_client::{ClientProxy, Redirects, ServerClient, ServerError};
pub use server_info::{ServerInfo, ServerInfoError, isolate};
pub use server_url::{ServerUrl, ServerUrlError};
pub use settings::{SavedSettings, Settings, Theme};
pub use state::{
    AppInfo, Folders, OrganizationSnapshot, OrganizationUpdate, SaveError, Snapshot, State,
    StateError, View, WindowContent,
};
pub use translation::Translation;
pub use unread_counts::UnreadCounts;
pub use update::{
    Announcement, Installation, UpdateHistory, UpdateStatus, may_offer, update_channel,
};
pub use user_agent::{Platform, user_agent};
pub use window_place::{Position, ScreenArea, WindowPlace};
