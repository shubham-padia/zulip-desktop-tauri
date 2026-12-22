//! Tells several accounts on one server apart. Nobody else sees a difference.

use std::collections::HashSet;

use serde::Serialize;
use ts_rs::TS;
use unicode_segmentation::UnicodeSegmentation;

use crate::{Organization, OrganizationList, server_info::read_text};

/// Which account an organization is, if there are others on its server.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case", tag = "type")]
#[ts(export)]
pub enum Account {
    User {
        /// The email address, if another account has the same name.
        name: String,
        email: String,
        /// The first letter of the name, for the icon. This is a number if two
        /// accounts have the same letter.
        mark: String,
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
            mark: mark(organization, name, organizations),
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

fn mark(organization: &Organization, name: &str, organizations: &OrganizationList) -> String {
    let mut letters = HashSet::from([first_letter(name)]);
    let has_own_letters = others(organization, organizations)
        .filter_map(|other| user_name(other, organizations))
        .all(|name| letters.insert(first_letter(name)));
    if has_own_letters {
        return first_letter(name);
    }
    // Unlike the order of the list, the order of the IDs never changes. A new
    // account comes last, so the others keep their numbers.
    let earlier = others(organization, organizations)
        .filter(|other| other.organization_id < organization.organization_id)
        .count();
    (earlier + 1).to_string()
}

/// The first letter that the user can see. It can be more than one `char`.
fn first_letter(name: &str) -> String {
    name.graphemes(true)
        .find_map(read_text)
        .unwrap_or_default()
        .to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ServerInfo, User};

    /// The marks of accounts on one server, in the order of their IDs.
    fn marks(names: &[Option<&str>]) -> Vec<Option<String>> {
        let mut organizations = OrganizationList::default();
        let mut example = OrganizationList::default();
        example.add(ServerInfo::not_yet_known("https://a.test".parse().unwrap()));
        let example = example.iter().next().unwrap();
        // The list has the opposite order.
        for (index, name) in names.iter().enumerate().rev() {
            let id = format!("00000000-0000-4000-8000-00000000000{index}");
            let mut organization = example.clone();
            organization.organization_id = serde_json::from_value(id.into()).unwrap();
            organization.user =
                name.and_then(|name| User::new(name, &[&format!("{index}@a.test")]));
            organizations.push(organization).unwrap();
        }
        let mut marks: Vec<_> = organizations
            .iter()
            .map(
                |organization| match Account::of(organization, &organizations, false) {
                    Some(Account::User { mark, .. }) => Some(mark),
                    _ => None,
                },
            )
            .collect();
        marks.reverse();
        marks
    }

    #[test]
    fn the_mark_is_the_first_letter_or_a_number() {
        for (names, expected) in [
            (&[Some("ada"), Some("Bob")][..], &[Some("A"), Some("B")][..]),
            (&[Some("Ada")], &[None]),
            (&[Some("Ada"), None], &[Some("A"), None]),
            // More than one `char`.
            (
                &[Some("e\u{301}lan"), Some("👩‍🚀 Ada")],
                &[Some("E\u{301}"), Some("👩‍🚀")],
            ),
            (
                &[Some("Shubham"), Some("shubham (admin)")],
                &[Some("1"), Some("2")],
            ),
            (&[Some("\u{200b}Ada"), Some("Bob")], &[Some("A"), Some("B")]),
            // One without a user keeps its place.
            (
                &[Some("Bob"), None, Some("Ada"), Some("Ann")],
                &[Some("1"), None, Some("3"), Some("4")],
            ),
            // The same name twice: the email address tells them apart.
            (&[Some("Ada"), Some("Ada")], &[Some("0"), Some("1")]),
        ] {
            let marks = marks(names);
            let marks: Vec<_> = marks.iter().map(Option::as_deref).collect();
            assert_eq!(marks, expected, "{names:?}");
        }
    }
}
