use semver::Version;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Settings;

/// The first attempt can also fail because the disk was full, because something
/// stopped the installer, or because the user opened the old version again before
/// it was done.
const MOST_ATTEMPTS: u32 = 2;

/// How far the app is with updating itself.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum UpdateStatus {
    /// This copy of the app doesn't look for updates, like one that a developer
    /// built.
    #[default]
    Unavailable,
    Idle,
    /// The user asked for a check.
    Checking,
    /// The user asked for a check, and there was nothing new.
    UpToDate,
    /// The user asked for a check, and it failed before it found a version.
    Failed {
        /// Whether the cause is the connection, so that trying again can help.
        is_offline: bool,
    },
    /// There is a new version. It waits for the user to download it, or for the
    /// system's package manager to install it.
    Available {
        version: String,
    },
    Downloading {
        version: String,
    },
    /// The user or the next check can try again.
    DownloadFailed {
        version: String,
        is_offline: bool,
    },
    /// The new version is installed when the app quits.
    Ready {
        version: String,
    },
}

/// How this copy of the app can be replaced with a new version.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Installation {
    /// The app replaces itself, and nobody notices.
    Automatic,
    /// The app replaces itself, but the system asks the user first, for example
    /// for a password.
    WithPermission,
    /// The app can't be replaced where it is, for example on a disk image.
    Manual,
    /// A package manager has to know which files it installed, so only it can
    /// replace them.
    PackageManager,
}

/// What to tell the user as soon as they look at the window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Announcement {
    /// The update can be installed now.
    Ready,
    /// The user has to do something to get the new version.
    Available,
    /// The package manager has the new version.
    Package,
    /// The user knows about the download, and waits for it.
    DownloadFailed { is_offline: bool },
    /// The app tried to install the update, and still has the old version.
    InstallFailed,
}

/// What the app remembers about updates until it runs again.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct UpdateHistory {
    /// The last version that the user was told about.
    announced: Option<String>,
    /// The last version that the app tried to install. On Windows, the app ends
    /// before it could learn how that went.
    attempted: Option<String>,
    /// How often the app tried to install that version.
    attempt_count: u32,
}

impl UpdateStatus {
    #[must_use]
    pub fn version(&self) -> Option<&str> {
        match self {
            Self::Available { version }
            | Self::Downloading { version }
            | Self::DownloadFailed { version, .. }
            | Self::Ready { version } => Some(version),
            Self::Unavailable
            | Self::Idle
            | Self::Checking
            | Self::UpToDate
            | Self::Failed { .. } => None,
        }
    }

    /// The status after a check failed. What an earlier check found is still
    /// true until one succeeds.
    #[must_use]
    pub fn after_failed_check(self, asked_by_user: bool, is_offline: bool) -> Self {
        if self.version().is_some() {
            self
        } else if asked_by_user {
            Self::Failed { is_offline }
        } else {
            Self::Idle
        }
    }

    /// The status after the user changed the settings. An update that they
    /// asked for stays, but one that the app chose has to fit the settings.
    #[must_use]
    pub fn after_settings_change(self, settings: &Settings, asked_by_user: bool) -> Self {
        match self {
            Self::Ready { version }
            | Self::Available { version }
            | Self::DownloadFailed { version, .. }
                if !asked_by_user && !may_offer(settings, &version) =>
            {
                Self::Idle
            }
            Self::Ready { version } if !asked_by_user && !settings.update_automatically => {
                Self::Available { version }
            }
            status => status,
        }
    }

    /// What to tell the user, who may have heard it before.
    #[must_use]
    pub fn announcement(
        &self,
        installation: Installation,
        failed_version: Option<&str>,
        is_download_awaited: bool,
    ) -> Option<Announcement> {
        match self {
            // This needs no check, which the user may have turned off.
            Self::Idle | Self::UpToDate | Self::Failed { .. } if failed_version.is_some() => {
                Some(Announcement::InstallFailed)
            }
            Self::Ready { .. } => Some(Announcement::Ready),
            Self::DownloadFailed { is_offline, .. } if is_download_awaited => {
                Some(Announcement::DownloadFailed {
                    is_offline: *is_offline,
                })
            }
            Self::Available { .. } if installation == Installation::PackageManager => {
                Some(Announcement::Package)
            }
            Self::Available { version } if failed_version == Some(version) => {
                Some(Announcement::InstallFailed)
            }
            Self::Available { .. } if installation != Installation::Automatic => {
                Some(Announcement::Available)
            }
            _ => None,
        }
    }
}

impl Installation {
    /// Whether to download a version without asking the user.
    ///
    /// One that could not be installed would fail again, each time that the app
    /// quits.
    #[must_use]
    pub fn downloads_automatically(
        self,
        settings: &Settings,
        version: &str,
        failed_version: Option<&str>,
    ) -> bool {
        self == Self::Automatic && settings.update_automatically && failed_version != Some(version)
    }

    /// Whether to install a downloaded update when the app quits. A question
    /// from the system must only come right after the user agreed.
    #[must_use]
    pub const fn installs_at_exit(self, agreed_to_restart: bool) -> bool {
        match self {
            Self::Automatic => true,
            Self::WithPermission => agreed_to_restart,
            Self::Manual | Self::PackageManager => false,
        }
    }
}

impl UpdateHistory {
    /// Remembers that the user hears about a version. Returns whether it is new
    /// to them.
    pub fn announce(&mut self, version: &str) -> bool {
        let is_new = self.announced.as_deref() != Some(version);
        self.announced = Some(version.to_owned());
        is_new
    }

    /// Remembers that the app is about to install a version. If that fails, the
    /// user hears about the version again.
    pub fn attempt(&mut self, version: &str) {
        if self.attempted.as_deref() != Some(version) {
            self.attempted = Some(version.to_owned());
            self.attempt_count = 0;
        }
        self.attempt_count += 1;
        self.announced = None;
    }

    /// Allows another attempt, because the user wants to try again. If that one
    /// fails too, they hear about it.
    pub fn allow_attempt(&mut self) {
        self.attempt_count = self.attempt_count.min(MOST_ATTEMPTS - 1);
    }

    /// The version that could not be installed, because the app is still older
    /// after enough attempts.
    #[must_use]
    pub fn failed_version(&self, app_version: &str) -> Option<&str> {
        let attempted = self.attempted.as_deref()?;
        if self.attempt_count < MOST_ATTEMPTS {
            return None;
        }
        let is_newer = Version::parse(attempted).ok()? > Version::parse(app_version).ok()?;
        is_newer.then_some(attempted)
    }
}

/// The name of the list of releases that the user gets updates from. Beta
/// versions are a part of automatic updates.
#[must_use]
pub const fn update_channel(settings: &Settings) -> &'static str {
    if settings.update_automatically && settings.install_beta_updates {
        "beta"
    } else {
        "stable"
    }
}

/// Whether the user may get a version, whatever list it is in. The number of a
/// beta version has a part after a hyphen.
#[must_use]
pub fn may_offer(settings: &Settings, version: &str) -> bool {
    update_channel(settings) == "beta"
        || Version::parse(version).is_ok_and(|version| version.pre.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(update_automatically: bool, install_beta_updates: bool) -> Settings {
        Settings {
            update_automatically,
            install_beta_updates,
            ..Settings::default()
        }
    }

    fn ready(version: &str) -> UpdateStatus {
        UpdateStatus::Ready {
            version: version.to_owned(),
        }
    }

    fn available(version: &str) -> UpdateStatus {
        UpdateStatus::Available {
            version: version.to_owned(),
        }
    }

    #[test]
    fn beta_versions_need_both_settings() {
        for (automatic, beta, channel) in [
            (true, true, "beta"),
            (true, false, "stable"),
            (false, true, "stable"),
            (false, false, "stable"),
        ] {
            let settings = settings(automatic, beta);
            assert_eq!(update_channel(&settings), channel);
            assert_eq!(may_offer(&settings, "1.2.0-1"), channel == "beta");
            assert!(may_offer(&settings, "1.2.0"));
        }
        assert!(!may_offer(&settings(true, false), "newest"));
    }

    #[test]
    fn a_failed_check_keeps_the_version_that_was_found() {
        for status in [available("1.2.0"), ready("1.2.0")] {
            for asked_by_user in [true, false] {
                assert_eq!(
                    status.clone().after_failed_check(asked_by_user, true),
                    status
                );
            }
        }
        assert_eq!(
            UpdateStatus::Checking.after_failed_check(true, false),
            UpdateStatus::Failed { is_offline: false }
        );
        assert_eq!(
            UpdateStatus::UpToDate.after_failed_check(false, false),
            UpdateStatus::Idle
        );
    }

    #[test]
    fn a_download_follows_the_settings_unless_the_user_asked_for_it() {
        let after = |version, automatic, beta, asked_by_user| {
            ready(version).after_settings_change(&settings(automatic, beta), asked_by_user)
        };

        assert_eq!(after("1.2.0", true, false, false), ready("1.2.0"));
        assert_eq!(after("1.2.0", false, false, false), available("1.2.0"));
        assert_eq!(after("1.2.0", false, false, true), ready("1.2.0"));
        assert_eq!(after("1.2.0-1", true, true, false), ready("1.2.0-1"));
        assert_eq!(after("1.2.0-1", true, false, false), UpdateStatus::Idle);
        assert_eq!(after("1.2.0-1", false, true, false), UpdateStatus::Idle);
    }

    #[test]
    fn a_version_that_was_found_follows_the_settings() {
        assert_eq!(
            available("1.2.0-1").after_settings_change(&settings(true, false), false),
            UpdateStatus::Idle
        );
        assert_eq!(
            available("1.2.0").after_settings_change(&settings(false, false), false),
            available("1.2.0")
        );
    }

    #[test]
    fn only_a_copy_that_can_replace_itself_downloads_by_itself() {
        let downloads = |installation: Installation, automatic, failed_version| {
            installation.downloads_automatically(
                &settings(automatic, false),
                "1.2.0",
                failed_version,
            )
        };

        assert!(downloads(Installation::Automatic, true, None));
        assert!(downloads(Installation::Automatic, true, Some("1.1.0")));
        assert!(!downloads(Installation::Automatic, true, Some("1.2.0")));
        assert!(!downloads(Installation::Automatic, false, None));
        for installation in [
            Installation::WithPermission,
            Installation::Manual,
            Installation::PackageManager,
        ] {
            assert!(!downloads(installation, true, None), "{installation:?}");
        }
    }

    #[test]
    fn quitting_never_leads_to_a_question() {
        assert!(Installation::Automatic.installs_at_exit(false));
        assert!(Installation::WithPermission.installs_at_exit(true));
        assert!(!Installation::WithPermission.installs_at_exit(false));
        assert!(!Installation::Manual.installs_at_exit(true));
        assert!(!Installation::PackageManager.installs_at_exit(true));
    }

    #[test]
    fn the_announcement_says_what_the_user_can_do() {
        use Installation::{Automatic, Manual, PackageManager, WithPermission};

        for (status, installation, failed_version, announcement) in [
            (ready("1.2.0"), Automatic, None, Some(Announcement::Ready)),
            (available("1.2.0"), Automatic, None, None),
            (
                available("1.2.0"),
                Automatic,
                Some("1.2.0"),
                Some(Announcement::InstallFailed),
            ),
            (available("1.2.0"), Automatic, Some("1.1.0"), None),
            (
                available("1.2.0"),
                WithPermission,
                None,
                Some(Announcement::Available),
            ),
            (
                available("1.2.0"),
                Manual,
                None,
                Some(Announcement::Available),
            ),
            (
                available("1.2.0"),
                PackageManager,
                None,
                Some(Announcement::Package),
            ),
            (
                UpdateStatus::Idle,
                WithPermission,
                Some("1.2.0"),
                Some(Announcement::InstallFailed),
            ),
            (UpdateStatus::Idle, Automatic, None, None),
            (UpdateStatus::Unavailable, Automatic, Some("1.2.0"), None),
            (
                UpdateStatus::Failed { is_offline: true },
                PackageManager,
                None,
                None,
            ),
        ] {
            assert_eq!(
                status.announcement(installation, failed_version, false),
                announcement,
                "{status:?} {installation:?} {failed_version:?}"
            );
        }
    }

    #[test]
    fn a_failed_download_is_announced_if_the_user_waits_for_it() {
        let status = UpdateStatus::DownloadFailed {
            version: "1.2.0".to_owned(),
            is_offline: true,
        };
        let announcement =
            |is_awaited| status.announcement(Installation::Automatic, None, is_awaited);

        assert_eq!(
            announcement(true),
            Some(Announcement::DownloadFailed { is_offline: true })
        );
        assert_eq!(announcement(false), None);
    }

    #[test]
    fn each_version_is_announced_once() {
        let mut history = UpdateHistory::default();
        assert!(history.announce("1.2.0"));
        assert!(!history.announce("1.2.0"));
        assert!(history.announce("1.3.0"));

        history.attempt("1.3.0");
        assert!(history.announce("1.3.0"));
    }

    #[test]
    fn a_version_failed_if_the_app_is_still_older_after_two_attempts() {
        let mut history = UpdateHistory::default();
        assert_eq!(history.failed_version("1.1.0"), None);

        history.attempt("1.10.0");
        assert_eq!(history.failed_version("1.9.0"), None);
        history.attempt("1.10.0");
        assert_eq!(history.failed_version("1.9.0"), Some("1.10.0"));
        assert_eq!(history.failed_version("1.10.0"), None);
        assert_eq!(history.failed_version("1.11.0"), None);

        history.allow_attempt();
        assert_eq!(history.failed_version("1.9.0"), None);
        history.attempt("1.10.0");
        assert_eq!(history.failed_version("1.9.0"), Some("1.10.0"));
    }

    #[test]
    fn each_version_gets_its_own_attempts() {
        let mut history = UpdateHistory::default();
        history.attempt("1.2.0");
        history.attempt("1.3.0");
        assert_eq!(history.failed_version("1.1.0"), None);
    }

    #[test]
    fn the_history_survives_in_a_file() {
        let mut history = UpdateHistory::default();
        history.attempt("1.2.0");
        let json = serde_json::to_value(&history).unwrap();
        assert_eq!(
            serde_json::from_value::<UpdateHistory>(json).unwrap(),
            history
        );
        assert_eq!(
            serde_json::from_str::<UpdateHistory>("{}").unwrap(),
            UpdateHistory::default()
        );
    }
}
