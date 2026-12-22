use std::collections::HashMap;

use crate::OrganizationId;

/// How many unread messages each organization has.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct UnreadCounts(HashMap<OrganizationId, u32>);

impl UnreadCounts {
    /// Returns whether the count changed.
    pub fn set(&mut self, organization_id: OrganizationId, count: u32) -> bool {
        self.0.insert(organization_id, count).unwrap_or_default() != count
    }

    /// Returns whether the total changed.
    pub fn remove(&mut self, organization_id: OrganizationId) -> bool {
        self.0
            .remove(&organization_id)
            .is_some_and(|count| count > 0)
    }

    #[must_use]
    pub fn get(&self, organization_id: OrganizationId) -> u32 {
        self.0.get(&organization_id).copied().unwrap_or_default()
    }

    #[must_use]
    pub fn total(&self) -> u32 {
        self.0
            .values()
            .fold(0, |total, count| total.saturating_add(*count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_total_includes_every_organization() {
        let [a, b] = [OrganizationId::generate(), OrganizationId::generate()];
        let mut counts = UnreadCounts::default();

        assert!(counts.set(a, 3));
        assert!(counts.set(b, 4));
        assert!(!counts.set(b, 4));

        assert_eq!(counts.get(a), 3);
        assert_eq!(counts.total(), 7);
    }

    #[test]
    fn a_removed_organization_is_not_counted() {
        let [a, b] = [OrganizationId::generate(), OrganizationId::generate()];
        let mut counts = UnreadCounts::default();
        counts.set(a, 3);
        counts.set(b, 0);

        assert!(counts.remove(a));
        assert!(!counts.remove(b));

        assert_eq!(counts.get(a), 0);
        assert_eq!(counts.total(), 0);
    }

    #[test]
    fn a_dishonest_count_cannot_overflow_the_total() {
        let mut counts = UnreadCounts::default();
        counts.set(OrganizationId::generate(), u32::MAX);
        counts.set(OrganizationId::generate(), 1);

        assert_eq!(counts.total(), u32::MAX);
    }
}
