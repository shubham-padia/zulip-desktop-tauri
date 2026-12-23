//! What happens when the server of an organization has another address.

use super::State;
use crate::{OrganizationId, ServerInfo, ServerUrl, server_client::loses_encryption};

impl State {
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
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::{
        OrganizationId, OrganizationUpdate,
        state::tests::{Fixture, add, add_account, info, names},
    };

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
}
