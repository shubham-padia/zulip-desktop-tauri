//! Tells several accounts on one server apart. Nobody else sees a difference.

use serde::Serialize;
use ts_rs::TS;

use crate::{Organization, OrganizationList};

/// Which account an organization is, if there are others on its server.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case", tag = "type")]
#[ts(export)]
pub enum Account {
    User {
        /// The email address, if another account has the same name.
        name: String,
        email: String,
    },
    LoggedOut,
    /// The app doesn't know why, for example because the server is down.
    Unknown,
}

impl Account {
    /// Returns `None` if this is the only account on its server.
    pub(crate) fn of(
        organization: &Organization,
        organizations: &OrganizationList,
        is_logged_out: bool,
    ) -> Option<Self> {
        others(organization, organizations).next()?;
        let Some((user, name)) = organization
            .user
            .as_ref()
            .zip(user_name(organization, organizations))
        else {
            return Some(if is_logged_out {
                Self::LoggedOut
            } else {
                Self::Unknown
            });
        };
        Some(Self::User {
            name: name.to_owned(),
            email: user.email.clone(),
        })
    }
}

/// The other accounts on the server of an organization.
fn others<'list>(
    organization: &'list Organization,
    organizations: &'list OrganizationList,
) -> impl Iterator<Item = &'list Organization> {
    organizations.iter().filter(|other| {
        other.organization_id != organization.organization_id && other.has_same_server(organization)
    })
}

fn user_name<'list>(
    organization: &'list Organization,
    organizations: &'list OrganizationList,
) -> Option<&'list str> {
    let user = organization.user.as_ref()?;
    let is_used_twice = others(organization, organizations)
        .filter_map(|other| other.user.as_ref())
        .any(|other| other.full_name == user.full_name);
    Some(if is_used_twice && !user.email.is_empty() {
        &user.email
    } else {
        &user.full_name
    })
}
