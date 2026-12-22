use std::{
    collections::{HashMap, hash_map::Entry},
    mem,
};

use url::Url;

use crate::{OrganizationId, User};

/// What a page says about its organization. The parts that it says nothing
/// about are `None`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PageReport {
    pub unread_count: Option<u32>,
    pub name: Option<String>,
    pub icon_url: Option<Url>,
    pub user: Option<User>,
    pub can_go_back: Option<bool>,
}

impl PageReport {
    fn update(&mut self, newer: Self) {
        let Self {
            unread_count,
            name,
            icon_url,
            user,
            can_go_back,
        } = newer;
        self.unread_count = unread_count.or(self.unread_count);
        self.name = name.or_else(|| self.name.take());
        self.icon_url = icon_url.or_else(|| self.icon_url.take());
        self.user = user.or_else(|| self.user.take());
        self.can_go_back = can_go_back.or(self.can_go_back);
    }
}

/// Reports that wait, because a page may send them faster than the app can show
/// them.
///
/// Only what is newest matters, so a page can't fill the memory, and nothing
/// that is still true gets lost.
#[derive(Debug, Default)]
pub struct PageReports(HashMap<OrganizationId, PageReport>);

impl PageReports {
    /// Returns the report if it is time to show it. The caller then has to call
    /// `next` after a pause.
    pub fn add(
        &mut self,
        organization_id: OrganizationId,
        report: PageReport,
    ) -> Option<PageReport> {
        match self.0.entry(organization_id) {
            Entry::Vacant(entry) => {
                entry.insert(PageReport::default());
                Some(report)
            }
            Entry::Occupied(mut entry) => {
                entry.get_mut().update(report);
                None
            }
        }
    }

    /// Returns what came during the pause. The caller then has to call this
    /// again after another one. After `None`, the pause is over.
    pub fn next(&mut self, organization_id: OrganizationId) -> Option<PageReport> {
        let waiting = mem::take(self.0.get_mut(&organization_id)?);
        if waiting == PageReport::default() {
            self.0.remove(&organization_id);
            return None;
        }
        Some(waiting)
    }

    /// Drops what waits, because another page takes the place of the one that
    /// said it.
    pub fn clear(&mut self, organization_id: OrganizationId) {
        if let Some(waiting) = self.0.get_mut(&organization_id) {
            *waiting = PageReport::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(count: u32) -> PageReport {
        PageReport {
            unread_count: Some(count),
            ..PageReport::default()
        }
    }

    fn name(name: &str) -> PageReport {
        PageReport {
            name: Some(name.to_owned()),
            ..PageReport::default()
        }
    }

    #[test]
    fn only_the_newest_reports_wait() {
        let mut reports = PageReports::default();
        let id = OrganizationId::generate();

        assert_eq!(reports.add(id, count(1)), Some(count(1)));
        assert_eq!(reports.add(id, name("A")), None);
        assert_eq!(reports.add(id, count(2)), None);
        assert_eq!(reports.add(id, count(3)), None);
        assert_eq!(
            reports.next(id),
            Some(PageReport {
                name: Some("A".to_owned()),
                ..count(3)
            })
        );

        assert_eq!(reports.add(id, count(4)), None);
        assert_eq!(reports.next(id), Some(count(4)));
        assert_eq!(reports.next(id), None);
        assert_eq!(reports.add(id, count(5)), Some(count(5)));
    }

    #[test]
    fn an_organization_does_not_wait_for_another() {
        let mut reports = PageReports::default();
        reports.add(OrganizationId::generate(), count(1));

        let report = reports.add(OrganizationId::generate(), count(2));

        assert_eq!(report, Some(count(2)));
    }

    #[test]
    fn a_new_page_starts_without_the_reports_of_the_old_one() {
        let mut reports = PageReports::default();
        let id = OrganizationId::generate();
        reports.add(id, count(1));
        reports.add(id, count(2));

        reports.clear(id);

        assert_eq!(reports.next(id), None);
    }
}
