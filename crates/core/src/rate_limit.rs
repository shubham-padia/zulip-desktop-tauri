use std::time::{Duration, Instant};

use crate::OrganizationId;

/// How often the page of each organization may do something that disturbs the
/// user. Nobody does it that often, but a script can.
#[derive(Debug, Default)]
pub struct RateLimit<const MAXIMUM: usize, const SECONDS: u64> {
    recent: Vec<(OrganizationId, Instant)>,
}

impl<const MAXIMUM: usize, const SECONDS: u64> RateLimit<MAXIMUM, SECONDS> {
    /// Whether a page may do it now. If so, this counts it.
    pub fn allows(&mut self, organization_id: OrganizationId, now: Instant) -> bool {
        let is_allowed = self.count(organization_id, now) < MAXIMUM;
        if is_allowed {
            self.recent.push((organization_id, now));
        }
        is_allowed
    }

    /// How often a page has done it recently.
    pub fn count(&mut self, organization_id: OrganizationId, now: Instant) -> usize {
        self.recent
            .retain(|(_, time)| now.duration_since(*time) < Duration::from_secs(SECONDS));
        self.recent
            .iter()
            .filter(|(id, _)| *id == organization_id)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_organization_has_its_own_limit_for_some_time() {
        let mut limit = RateLimit::<2, 10>::default();
        let [id, other_id] = [OrganizationId::generate(), OrganizationId::generate()];
        let start = Instant::now();
        let later = start + Duration::from_secs(4);

        assert!(limit.allows(id, start));
        assert!(limit.allows(id, later));
        assert!(!limit.allows(id, later));
        assert!(limit.allows(other_id, later));
        assert_eq!(limit.count(id, later), 2);

        // Only the first one was long enough ago. A refusal doesn't count.
        let end = start + Duration::from_secs(10);
        assert!(limit.allows(id, end));
        assert!(!limit.allows(id, end));
    }
}
