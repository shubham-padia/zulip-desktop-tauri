use std::mem;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Organization, OrganizationId, OrganizationList};

/// What the app remembers about organizations between runs.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct SavedOrganizations {
    pub organizations: OrganizationList,
    /// The organization to show when the app starts.
    pub active_organization_id: Option<OrganizationId>,
    /// The organizations whose browsing data still has to be deleted. The app
    /// can stop before that is done.
    pub removed_organization_ids: Vec<OrganizationId>,
    /// What a newer version of the app saved. It stays in the file, for a user
    /// who goes back to that version.
    #[serde(flatten)]
    unknown: Map<String, Value>,
    /// How many organizations in the file could not be read. One stands for the
    /// whole list.
    #[serde(skip)]
    unreadable_count: usize,
}

impl SavedOrganizations {
    pub(crate) const FILE_NAME: &str = "organizations.json";
    /// A copy, for when the file is damaged.
    pub(crate) const COPY_NAME: &str = "organizations.copy.json";

    /// What is left after a reset.
    pub(crate) fn after_reset(removed_organization_ids: Vec<OrganizationId>) -> Self {
        Self {
            removed_organization_ids,
            ..Self::default()
        }
    }

    /// Reads saved organizations. Also returns a description of each part that
    /// was not valid.
    ///
    /// Each organization is read on its own, so that one that is damaged
    /// doesn't cost the user the others.
    #[must_use]
    pub fn from_json(json: &Value) -> (Self, Vec<String>) {
        let mut saved = Self::default();
        let mut problems = Vec::new();

        match json.get("organizations").and_then(Value::as_array) {
            Some(organizations) => {
                for organization in organizations {
                    if let Err(problem) = saved.read(organization) {
                        problems.push(problem);
                    }
                }
            }
            None => problems.push("organizations is not a list".to_owned()),
        }
        saved.unreadable_count = problems.len();

        saved.active_organization_id = json
            .get("active_organization_id")
            .and_then(|organization_id| OrganizationId::deserialize(organization_id).ok())
            .filter(|organization_id| saved.organizations.get(*organization_id).is_some());
        // Without its ID, the login of a removed organization stays forever. So
        // one that is damaged doesn't cost the others.
        for organization_id in json
            .get("removed_organization_ids")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            match OrganizationId::deserialize(organization_id) {
                Ok(organization_id) => saved.removed_organization_ids.push(organization_id),
                Err(error) => {
                    problems.push(format!("a removed organization is not valid: {error}"));
                }
            }
        }
        // This would delete the login of an organization that is in use.
        saved
            .removed_organization_ids
            .retain(|organization_id| saved.organizations.get(*organization_id).is_none());
        saved.unknown = json.as_object().cloned().unwrap_or_default();
        saved.unknown.remove("organizations");
        saved.unknown.remove("active_organization_id");
        saved.unknown.remove("removed_organization_ids");
        (saved, problems)
    }

    pub(crate) const fn is_incomplete(&self) -> bool {
        self.unreadable_count > 0
    }

    /// Puts back what could not be read, from a copy that was made earlier. If
    /// the copy doesn't help, something is still missing.
    pub(crate) fn restore(&mut self, copy: &Self) {
        let mut readable = mem::take(&mut self.organizations);
        let count = readable.len();
        // The copy also has the order.
        for organization in &copy.organizations {
            let organization_id = organization.organization_id;
            if let Some(organization) = readable.remove(organization_id) {
                let _ = self.organizations.push(organization);
            } else if !self.removed_organization_ids.contains(&organization_id) {
                let _ = self.organizations.push(organization.clone());
            }
        }
        for organization in &readable {
            let _ = self.organizations.push(organization.clone());
        }
        let restored_count = self.organizations.len() - count;
        self.unreadable_count = self.unreadable_count.saturating_sub(restored_count);
        self.active_organization_id = self.active_organization_id.or(copy.active_organization_id);
        for organization_id in &copy.removed_organization_ids {
            if !self.removed_organization_ids.contains(organization_id)
                && self.organizations.get(*organization_id).is_none()
            {
                self.removed_organization_ids.push(*organization_id);
            }
        }
    }

    /// Adds the organizations whose address isn't here yet.
    pub(crate) fn add_missing(&mut self, others: &Self) {
        for organization in &others.organizations {
            if self.organizations.known_as(&organization.url).is_none() {
                // An ID that was just generated is never in the list.
                let _ = self.organizations.push(organization.clone());
            }
        }
        if self.active_organization_id.is_none() {
            self.active_organization_id = others
                .active_organization_id
                .filter(|organization_id| self.organizations.get(*organization_id).is_some());
        }
    }

    fn read(&mut self, json: &Value) -> Result<(), String> {
        let organization = Organization::deserialize(json)
            .map_err(|error| format!("an organization is not valid: {error}"))?;
        let organization_id = organization.organization_id;
        self.organizations
            .push(organization)
            .map_err(|error| format!("organization {organization_id}: {error}"))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{ServerInfo, ServerUrl, User};

    fn saved_organizations() -> SavedOrganizations {
        let mut organizations = OrganizationList::default();
        let ids = ["a.test", "b.test"].map(|address| {
            let info = ServerInfo {
                url: ServerUrl::from_user_input(address).unwrap(),
                name: address.to_owned(),
                icon_url: Some(format!("https://{address}/icon.png").parse().unwrap()),
                zulip_version: None,
                zulip_feature_level: 450,
            };
            organizations.add(info)
        });
        SavedOrganizations {
            organizations,
            active_organization_id: Some(ids[1]),
            ..SavedOrganizations::default()
        }
    }

    #[test]
    fn a_damaged_id_does_not_cost_the_other_removed_organizations() {
        let organization_id = OrganizationId::generate();
        let (saved, problems) = SavedOrganizations::from_json(&json!({
            "organizations": [],
            "removed_organization_ids": ["damaged", organization_id],
        }));

        assert_eq!(saved.removed_organization_ids, [organization_id]);
        assert_eq!(problems.len(), 1);
        assert!(!saved.is_incomplete());
    }

    #[test]
    fn it_reads_what_was_saved() {
        let saved = saved_organizations();
        let json = serde_json::to_value(&saved).unwrap();

        assert_eq!(SavedOrganizations::from_json(&json), (saved, vec![]));
    }

    #[test]
    fn a_damaged_user_does_not_cost_the_organization() {
        let mut saved = saved_organizations();
        let organization_id = saved.organizations.id_at(0).unwrap();
        let ada = User::new("Ada", &["ada@example.com"]).unwrap();
        saved.organizations.set_user(organization_id, ada.clone());
        let json = serde_json::to_value(&saved).unwrap();

        for (user, expected) in [
            (json["organizations"][0]["user"].clone(), Some(ada)),
            (json!({"full_name": "Ada", "email": null}), None),
            (json!({"full_name": "Ada"}), None),
            (json!("Ada"), None),
            (json!(null), None),
        ] {
            let mut json = json.clone();
            json["organizations"][0]["user"] = user.clone();

            let (read, problems) = SavedOrganizations::from_json(&json);

            assert!(problems.is_empty(), "{user}");
            assert_eq!(read.organizations.ids(), saved.organizations.ids());
            assert_eq!(
                read.organizations.get(organization_id).unwrap().user,
                expected
            );
        }
    }

    #[test]
    fn what_a_newer_version_saved_is_saved_again() {
        let mut json = serde_json::to_value(saved_organizations()).unwrap();
        json["groups"] = json!(["work"]);
        json["organizations"][0]["group"] = json!("work");

        let (saved, problems) = SavedOrganizations::from_json(&json);

        assert_eq!(serde_json::to_value(&saved).unwrap(), json);
        assert_eq!(problems, [] as [String; 0]);
    }

    #[test]
    fn a_damaged_organization_does_not_affect_the_others() {
        let saved = saved_organizations();
        let mut json = serde_json::to_value(&saved).unwrap();
        json["organizations"][0]["url"] = json!("not an address");

        let (read, problems) = SavedOrganizations::from_json(&json);

        assert_eq!(read.organizations.len(), 1);
        assert_eq!(read.active_organization_id, saved.active_organization_id);
        assert_eq!(problems.len(), 1);
    }

    #[test]
    fn a_repeated_organization_is_read_once() {
        let mut json = serde_json::to_value(saved_organizations()).unwrap();
        json["organizations"][1] = json["organizations"][0].clone();
        let id = json["organizations"][0]["organization_id"]
            .as_str()
            .unwrap();

        let (read, problems) = SavedOrganizations::from_json(&json);

        assert_eq!(read.organizations.len(), 1);
        assert_eq!(read.active_organization_id, None);
        assert_eq!(
            problems,
            [format!(
                "organization {id}: another organization has the same ID"
            )]
        );
    }

    #[test]
    fn a_file_of_the_wrong_kind_has_no_organizations() {
        for json in [json!(null), json!([]), json!({"organizations": {}})] {
            let (read, problems) = SavedOrganizations::from_json(&json);

            assert_eq!(
                read,
                SavedOrganizations {
                    unreadable_count: 1,
                    ..SavedOrganizations::default()
                }
            );
            assert_eq!(problems, ["organizations is not a list"]);
        }
    }
}
