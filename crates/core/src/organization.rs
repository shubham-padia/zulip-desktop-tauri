use std::{fmt, iter, mem};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;
use ts_rs::TS;
use url::Url;
use uuid::Uuid;

use crate::{
    ServerInfo, ServerUrl,
    server_info::{read_name, read_text},
};

/// Identifies an organization for as long as it is in the app.
///
/// An organization's name, address and place in the list can all change. This
/// never does, so everything outside the list refers to an organization by it.
/// An organization that was added later has a higher one.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, TS)]
#[serde(transparent)]
#[ts(export)]
pub struct OrganizationId(Uuid);

impl OrganizationId {
    #[must_use]
    pub fn generate() -> Self {
        Self(Uuid::now_v7())
    }

    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 16] {
        self.0.as_bytes()
    }
}

impl fmt::Display for OrganizationId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl std::str::FromStr for OrganizationId {
    type Err = uuid::Error;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.parse().map(Self)
    }
}

/// Zulip Server 4.0, the oldest version that the app works with fully.
const MINIMUM_SUPPORTED_FEATURE_LEVEL: u32 = 65;

/// Who is logged in to an organization.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct User {
    pub full_name: String,
    pub email: String,
    /// What a newer version of the app saved. See `Organization`.
    #[serde(flatten)]
    unknown: Map<String, Value>,
}

impl User {
    /// Reads what a page says. The first email address with something to see
    /// counts. Returns `None` if there is nothing to show.
    #[must_use]
    pub fn new(full_name: &str, emails: &[&str]) -> Option<Self> {
        let email = emails.iter().find_map(|email| read_text(email));
        Some(Self {
            full_name: read_text(full_name).or_else(|| email.clone())?,
            email: email.unwrap_or_default(),
            unknown: Map::new(),
        })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Organization {
    pub organization_id: OrganizationId,
    pub url: ServerUrl,
    /// The other addresses that lead to it, such as those that its server had
    /// before. The administrator's file or an import can still have one of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub earlier_urls: Vec<ServerUrl>,
    pub name: String,
    pub icon_url: Option<Url>,
    pub zulip_version: Option<String>,
    pub zulip_feature_level: u32,
    /// Who was logged in the last time that the app could ask.
    #[serde(
        default,
        deserialize_with = "read_user",
        skip_serializing_if = "Option::is_none"
    )]
    pub user: Option<User>,
    /// What a newer version of the app saved. It stays in the file, for a user
    /// who goes back to that version.
    #[serde(flatten)]
    unknown: Map<String, Value>,
}

/// The user is only here to tell two accounts apart. So the user can keep an
/// organization if this is damaged.
fn read_user<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<User>, D::Error> {
    Ok(User::deserialize(Value::deserialize(deserializer)?).ok())
}

impl Organization {
    /// Whether it has this address, or had it before.
    #[must_use]
    pub fn is_known_as(&self, url: &ServerUrl) -> bool {
        self.url == *url || self.earlier_urls.contains(url)
    }

    /// Whether both are accounts on the same server, because they have an address
    /// in common, now or before.
    #[must_use]
    pub fn has_same_server(&self, other: &Self) -> bool {
        iter::once(&self.url)
            .chain(&self.earlier_urls)
            .any(|url| other.is_known_as(url))
    }

    /// Whether the server is known to be too old for this app.
    #[must_use]
    pub fn outdated_version(&self) -> Option<&str> {
        self.zulip_version
            .as_deref()
            .filter(|_| self.zulip_feature_level < MINIMUM_SUPPORTED_FEATURE_LEVEL)
    }
}

#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
#[error("another organization has the same ID")]
pub struct DuplicateId;

/// The organizations in the app, in the order they are displayed.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct OrganizationList(Vec<Organization>);

impl OrganizationList {
    /// Adds an organization to the end of the list.
    pub fn add(&mut self, info: ServerInfo) -> OrganizationId {
        let organization_id = OrganizationId::generate();
        self.0.push(Organization {
            organization_id,
            url: info.url,
            earlier_urls: Vec::new(),
            name: info.name,
            icon_url: info.icon_url,
            zulip_version: info.zulip_version,
            zulip_feature_level: info.zulip_feature_level,
            user: None,
            unknown: Map::new(),
        });
        organization_id
    }

    /// Adds an organization that already has an ID, such as a saved one.
    ///
    /// # Errors
    ///
    /// Returns an error if the list has an organization with the same ID.
    pub fn push(&mut self, organization: Organization) -> Result<(), DuplicateId> {
        if self.get(organization.organization_id).is_some() {
            return Err(DuplicateId);
        }
        self.0.push(organization);
        Ok(())
    }

    /// Adds the server of an organization once more, for another login. Returns
    /// `None` if there is no such organization.
    pub fn add_account(&mut self, organization_id: OrganizationId) -> Option<OrganizationId> {
        let account = Organization {
            organization_id: OrganizationId::generate(),
            user: None,
            unknown: Map::new(),
            ..self.get(organization_id)?.clone()
        };
        let account_id = account.organization_id;
        self.0.push(account);
        Some(account_id)
    }

    #[must_use]
    pub fn ids(&self) -> Vec<OrganizationId> {
        self.0
            .iter()
            .map(|organization| organization.organization_id)
            .collect()
    }

    #[must_use]
    pub fn with_url(&self, url: &ServerUrl) -> Option<&Organization> {
        self.0.iter().find(|organization| organization.url == *url)
    }

    /// Finds an organization also by an address that it had before.
    #[must_use]
    pub fn known_as(&self, url: &ServerUrl) -> Option<&Organization> {
        self.with_url(url).or_else(|| {
            self.0
                .iter()
                .find(|organization| organization.is_known_as(url))
        })
    }

    pub fn remove(&mut self, organization_id: OrganizationId) -> Option<Organization> {
        let position = self.position(organization_id)?;
        Some(self.0.remove(position))
    }

    /// Moves an organization to a position, or to the end if there are fewer.
    /// Returns whether anything changed.
    pub fn move_to(&mut self, organization_id: OrganizationId, position: usize) -> bool {
        let Some(old_position) = self.position(organization_id) else {
            return false;
        };
        let position = position.min(self.0.len() - 1);
        let organization = self.0.remove(old_position);
        self.0.insert(position, organization);
        position != old_position
    }

    #[must_use]
    pub fn get(&self, organization_id: OrganizationId) -> Option<&Organization> {
        self.0
            .iter()
            .find(|organization| organization.organization_id == organization_id)
    }

    /// Replaces what the server says about an organization. Returns whether
    /// anything changed.
    ///
    /// The address stays as it is. See `relocate`.
    pub fn refresh(&mut self, organization_id: OrganizationId, info: ServerInfo) -> bool {
        self.edit(organization_id, |organization| {
            organization.name = info.name;
            organization.icon_url = info.icon_url;
            organization.zulip_version = info.zulip_version;
            organization.zulip_feature_level = info.zulip_feature_level;
        })
    }

    /// Gives an organization another address, and remembers the old one.
    pub fn relocate(&mut self, organization_id: OrganizationId, url: ServerUrl) -> bool {
        self.edit(organization_id, |organization| {
            let old_url = mem::replace(&mut organization.url, url);
            organization.earlier_urls.push(old_url);
            organization
                .earlier_urls
                .retain(|url| *url != organization.url);
        })
    }

    /// Notes that the server at an address can also be reached at another one.
    pub(crate) fn add_earlier_url(&mut self, url: &ServerUrl, earlier_url: &ServerUrl) {
        let Some(server) = self.with_url(url).cloned() else {
            return;
        };
        // One of the accounts can still have an older address.
        for organization in &mut self.0 {
            if organization.has_same_server(&server) && !organization.is_known_as(earlier_url) {
                organization.earlier_urls.push(earlier_url.clone());
            }
        }
    }

    pub fn rename(&mut self, organization_id: OrganizationId, name: &str) -> bool {
        self.edit(organization_id, |organization| {
            organization.name = read_name(name, &organization.url);
        })
    }

    pub fn set_icon_url(&mut self, organization_id: OrganizationId, icon_url: Url) -> bool {
        self.edit(organization_id, |organization| {
            organization.icon_url = Some(icon_url);
        })
    }

    pub fn set_user(&mut self, organization_id: OrganizationId, user: User) -> bool {
        self.edit(organization_id, |organization| {
            match &mut organization.user {
                // The rest is what a newer version of the app saved.
                Some(known) => {
                    known.full_name = user.full_name;
                    known.email = user.email;
                }
                None => organization.user = Some(user),
            }
        })
    }

    /// The organization after the given one, going back to the first at the
    /// end. This is the first one if nothing is given.
    #[must_use]
    pub fn next(&self, organization_id: Option<OrganizationId>) -> Option<OrganizationId> {
        let position = organization_id.and_then(|organization_id| self.position(organization_id));
        self.id_at(position.map_or(0, |position| (position + 1) % self.0.len()))
    }

    /// The organization before the given one, going back to the last at the
    /// start. This is the last one if nothing is given.
    #[must_use]
    pub fn previous(&self, organization_id: Option<OrganizationId>) -> Option<OrganizationId> {
        let position = organization_id
            .and_then(|organization_id| self.position(organization_id))
            .filter(|position| *position > 0)
            .unwrap_or(self.0.len());
        self.id_at(position.checked_sub(1)?)
    }

    #[must_use]
    pub fn id_at(&self, position: usize) -> Option<OrganizationId> {
        self.0
            .get(position)
            .map(|organization| organization.organization_id)
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Organization> {
        self.0.iter()
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.0.len()
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[must_use]
    pub fn position(&self, organization_id: OrganizationId) -> Option<usize> {
        self.0
            .iter()
            .position(|organization| organization.organization_id == organization_id)
    }

    fn edit(
        &mut self,
        organization_id: OrganizationId,
        change: impl FnOnce(&mut Organization),
    ) -> bool {
        let Some(position) = self.position(organization_id) else {
            return false;
        };
        let before = self.0[position].clone();
        change(&mut self.0[position]);
        self.0[position] != before
    }
}

impl<'list> IntoIterator for &'list OrganizationList {
    type Item = &'list Organization;
    type IntoIter = std::slice::Iter<'list, Organization>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

#[cfg(test)]
mod tests {
    use std::slice;

    use serde_json::json;

    use super::*;

    fn info(address: &str) -> ServerInfo {
        ServerInfo {
            url: ServerUrl::from_user_input(address).unwrap(),
            name: address.to_owned(),
            icon_url: None,
            zulip_version: Some("12.0".to_owned()),
            zulip_feature_level: 450,
        }
    }

    fn list_of_three() -> (OrganizationList, [OrganizationId; 3]) {
        let mut list = OrganizationList::default();
        let ids = ["a.test", "b.test", "c.test"].map(|address| list.add(info(address)));
        (list, ids)
    }

    fn names(list: &OrganizationList) -> Vec<&str> {
        list.iter()
            .map(|organization| organization.name.as_str())
            .collect()
    }

    #[test]
    fn a_later_organization_has_a_higher_id() {
        let (list, _) = list_of_three();

        assert!(
            list.iter()
                .is_sorted_by_key(|organization| organization.organization_id)
        );
    }

    #[test]
    fn an_organization_is_found_by_its_address() {
        let (list, [a, ..]) = list_of_three();

        assert_eq!(
            list.with_url(&info("https://A.test/login/").url),
            list.get(a)
        );
        assert_eq!(list.with_url(&info("d.test").url), None);
    }

    #[test]
    fn an_id_can_only_be_added_once() {
        let (mut list, [a, ..]) = list_of_three();
        let organization = list.get(a).unwrap().clone();

        assert_eq!(list.push(organization), Err(DuplicateId));
        assert_eq!(list.len(), 3);
    }

    #[test]
    fn only_a_server_older_than_4_0_is_outdated() {
        for (zulip_feature_level, expected) in [(0, Some("12.0")), (64, Some("12.0")), (65, None)] {
            let mut list = OrganizationList::default();
            let organization_id = list.add(ServerInfo {
                zulip_feature_level,
                ..info("a.test")
            });
            let organization = list.get(organization_id).unwrap();
            assert_eq!(organization.outdated_version(), expected);
        }
    }

    #[test]
    fn a_new_account_only_shares_the_server() {
        let (mut list, [a, ..]) = list_of_three();
        list.set_user(a, User::new("Ada", &["ada@a.test"]).unwrap());
        list.0[0].unknown = Map::from_iter([("newer".to_owned(), json!("value"))]);

        let account_id = list.add_account(a).unwrap();

        let [first, account] = [a, account_id].map(|id| list.get(id).unwrap().clone());
        assert_eq!(account.url, first.url);
        assert_eq!(account.name, first.name);
        assert_eq!((account.user, account.unknown), (None, Map::new()));
    }

    #[test]
    fn ids_stay_the_same_when_the_list_changes() {
        let (mut list, [a, b, c]) = list_of_three();

        assert_eq!(list.remove(a).unwrap().name, "a.test");

        assert_eq!(names(&list), ["b.test", "c.test"]);
        assert_eq!(list.get(a), None);
        assert_eq!(list.get(b).unwrap().name, "b.test");
        assert_eq!(list.get(c).unwrap().name, "c.test");
        assert_eq!(list.remove(a), None);
    }

    #[test]
    fn next_and_previous_wrap_around() {
        let (list, [a, b, c]) = list_of_three();

        assert_eq!(list.next(Some(a)), Some(b));
        assert_eq!(list.next(Some(c)), Some(a));
        assert_eq!(list.next(None), Some(a));
        assert_eq!(list.previous(Some(b)), Some(a));
        assert_eq!(list.previous(Some(a)), Some(c));
        assert_eq!(list.previous(None), Some(c));
    }

    #[test]
    fn next_and_previous_work_without_organizations() {
        let list = OrganizationList::default();

        assert_eq!(list.next(None), None);
        assert_eq!(list.previous(None), None);
        assert_eq!(list.next(Some(OrganizationId::generate())), None);
        assert_eq!(list.previous(Some(OrganizationId::generate())), None);
    }

    #[test]
    fn refreshing_reports_whether_anything_changed() {
        let (mut list, [a, ..]) = list_of_three();

        assert!(!list.refresh(a, info("a.test")));
        assert!(list.refresh(
            a,
            ServerInfo {
                name: "Renamed".to_owned(),
                ..info("a.test")
            }
        ));
        assert_eq!(list.get(a).unwrap().name, "Renamed");
    }

    #[test]
    fn refreshing_keeps_the_address() {
        let (mut list, [a, ..]) = list_of_three();

        list.refresh(a, info("moved.test"));

        assert_eq!(list.get(a).unwrap().url.to_string(), "https://a.test");
    }

    #[test]
    fn an_organization_that_moves_is_still_known_by_its_earlier_addresses() {
        let (mut list, [a, ..]) = list_of_three();
        let [first, second, third] = ["a.test", "a2.test", "a3.test"].map(|url| info(url).url);
        let known = |list: &OrganizationList| {
            [&first, &second, &third].map(|url| list.known_as(url).is_some())
        };

        assert!(list.relocate(a, second.clone()));
        assert!(list.relocate(a, third.clone()));
        assert_eq!(list.get(a).unwrap().url, third);
        assert_eq!(known(&list), [true, true, true]);
        assert_eq!(list.with_url(&first), None);

        assert!(list.relocate(a, first.clone()));
        assert_eq!(list.get(a).unwrap().earlier_urls, [second, third]);
    }

    #[test]
    fn another_address_belongs_to_one_server() {
        let (mut list, [a, b, c]) = list_of_three();
        let account_id = list.add_account(a).unwrap();
        let other_url = info("a2.test").url;

        for _ in 0..2 {
            list.add_earlier_url(&info("a.test").url, &other_url);
        }

        for organization_id in [a, account_id] {
            let organization = list.get(organization_id).unwrap();
            assert_eq!(organization.earlier_urls, slice::from_ref(&other_url));
        }
        for organization_id in [b, c] {
            let organization = list.get(organization_id).unwrap();
            assert_eq!(organization.earlier_urls, []);
        }
    }

    #[test]
    fn a_page_can_change_the_name_and_icon() {
        let (mut list, [a, ..]) = list_of_three();
        let icon_url: Url = "https://a.test/icon.png".parse().unwrap();

        assert!(list.rename(a, "New name"));
        assert!(!list.rename(a, "New name"));
        assert!(list.set_icon_url(a, icon_url.clone()));

        assert_eq!(list.get(a).unwrap().name, "New name");
        assert_eq!(list.get(a).unwrap().icon_url, Some(icon_url));

        list.rename(a, " ");
        assert_eq!(list.get(a).unwrap().name, "a.test");
    }

    #[test]
    fn a_page_cannot_give_a_very_long_name() {
        let (mut list, [a, ..]) = list_of_three();

        list.rename(a, &"a".repeat(5000));

        assert!(list.get(a).unwrap().name.len() < 200);
    }

    #[test]
    fn the_name_of_a_user_is_safe_to_show() {
        for (full_name, email, expected) in [
            ("Ada", "ada@a.test", Some(("Ada", "ada@a.test"))),
            (
                " A\n\u{202e}da\u{2069} ",
                "ada@\na.test",
                Some(("Ada", "ada@a.test")),
            ),
            (
                " \u{200b}",
                "ada@a.test",
                Some(("ada@a.test", "ada@a.test")),
            ),
            ("Ada", "", Some(("Ada", ""))),
            ("", "", None),
        ] {
            let user = User::new(full_name, &[email]);
            let user = user
                .as_ref()
                .map(|user| (user.full_name.as_str(), user.email.as_str()));
            assert_eq!(user, expected);
        }

        let user = User::new(&"a".repeat(1000), &[&"b".repeat(1000)]).unwrap();
        assert!(user.full_name.len() <= 100 && user.email.len() <= 100);

        let user = User::new("Ada", &["\u{200b}", "ada@a.test"]).unwrap();
        assert_eq!(user.email, "ada@a.test");
    }

    #[test]
    fn a_new_name_keeps_what_a_newer_version_saved() {
        let (mut list, [a, ..]) = list_of_three();
        let saved = json!({"full_name": "Ada", "email": "ada@a.test", "pronouns": "she/her"});
        list.set_user(a, serde_json::from_value(saved).unwrap());

        list.set_user(a, User::new("Bob", &["bob@a.test"]).unwrap());

        assert_eq!(
            serde_json::to_value(&list.get(a).unwrap().user).unwrap(),
            json!({"full_name": "Bob", "email": "bob@a.test", "pronouns": "she/her"})
        );
    }
}
