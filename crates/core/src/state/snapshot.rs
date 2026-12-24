//! What the app's own page gets to know.

use serde::Serialize;
use ts_rs::TS;
use url::Url;

use super::{SaveError, State, View};
use crate::{
    Account, ClientProxy, Connection, ConnectionProblem, EffectiveSettings, OrganizationId,
    Platform, ProxyProblem, ServerUrl, UpdateStatus,
};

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

impl State {
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        let settings = self.settings();
        let new_proxy = settings.proxy();
        let may_connect = self.proxy().is_ok();
        // Then the app can't get copies, but a web view can load the icons.
        let has_web_view_proxy = self
            .proxy()
            .is_ok_and(|proxy| ClientProxy::new(proxy).is_none());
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
                        let copy_url = self.icons.copy_url(url);
                        copy_url.or_else(|| has_web_view_proxy.then(|| url.clone()))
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
                    can_go_back: page.can_go_back(),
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
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::{
        Connection, ServerInfo,
        state::tests::{Fixture, add, info},
    };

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
}
