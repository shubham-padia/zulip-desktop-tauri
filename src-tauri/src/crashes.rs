//! Loads the page of an organization again after it crashed or could not load.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant, SystemTime},
};

use tauri::{AppHandle, Manager, Url};
use zulip_desktop_core::{
    Backoff, CertificateProblem, ConnectionProblem, LoginSiteFailure, OrganizationId, PageContent,
    PageState,
};

use crate::{
    app_state::{self, lock},
    connections::{self, Connections, milliseconds_since_1970},
    pages,
};

/// A page that fails later than this worked, so the next failure is a new
/// problem.
const WORKING_TIME: Duration = Duration::from_mins(1);

/// The last crash of each page, or the last time that it could not load.
#[derive(Default)]
pub(crate) struct Crashes(Mutex<HashMap<OrganizationId, Crash>>);

struct Crash {
    backoff: Backoff,
    /// When the page loads again.
    next_load: Instant,
}

impl Crashes {
    /// How long to wait before the page loads again, or `None` if it worked
    /// before.
    fn add(&self, organization_id: OrganizationId, now: Instant) -> Option<Duration> {
        let mut crashes = lock(&self.0);
        if let Some(crash) = crashes.get_mut(&organization_id)
            && now.saturating_duration_since(crash.next_load) < WORKING_TIME
        {
            let delay = crash.backoff.next_delay();
            crash.next_load = now + delay;
            return Some(delay);
        }
        let crash = Crash {
            backoff: Backoff::new(),
            next_load: now,
        };
        crashes.insert(organization_id, crash);
        None
    }

    pub(crate) fn forget(&self, organization_id: OrganizationId) {
        lock(&self.0).remove(&organization_id);
    }
}

#[cfg(not(windows))]
pub(crate) fn recover(app: &AppHandle, organization_id: OrganizationId) {
    log::error!("The page of an organization crashed");
    app_state::update_page(app, organization_id, PageState::crashed);
    let delay = app.state::<Crashes>().add(organization_id, Instant::now());
    match delay {
        None => {
            pages::load_again(app, organization_id);
            // The page can't load if the server is down or there is no network.
            // macOS doesn't tell the app that.
            connections::check(app, organization_id);
        }
        // This doesn't open the same conversation again, which could be the
        // reason.
        Some(delay) => {
            connections::check_later(app, organization_id, ConnectionProblem::Crashed, delay);
        }
    }
}

/// Says that another site doesn't answer, if the page is there to log in. Its URL
/// is known unless the page is the organization's own.
///
/// Otherwise, this asks the server what is wrong, and loads the page again once it
/// answers. If only the page fails, this waits longer each time.
pub(crate) fn recover_load(app: &AppHandle, organization_id: OrganizationId, url: Option<&Url>) {
    if let Some(url) = url
        && pages::content_at(app, organization_id, url) == Some(PageContent::LoginElsewhere)
    {
        login_site_failed(app, organization_id, url, None);
        return;
    }
    log::warn!("The page of organization {organization_id} could not load");
    // Otherwise the app already asks the server until it answers.
    if app_state::update_page(app, organization_id, PageState::load_failed) != Some(true) {
        return;
    }
    let delay = app.state::<Crashes>().add(organization_id, Instant::now());
    match delay {
        None => connections::check(app, organization_id),
        Some(delay) => {
            connections::check_later(app, organization_id, ConnectionProblem::Unreachable, delay);
        }
    }
}

/// Says that another site has a problem. If it doesn't answer, this loads `url`
/// again after a while, because the Zulip server can't tell when the site works
/// again.
pub(crate) fn login_site_failed(
    app: &AppHandle,
    organization_id: OrganizationId,
    url: &Url,
    certificate_problem: Option<CertificateProblem>,
) {
    let failure = app_state::update_page(app, organization_id, |page| {
        page.login_site_failed(
            certificate_problem,
            milliseconds_since_1970(SystemTime::now()),
        )
    });
    log::warn!("The login site of {organization_id} has a problem: {failure:?}");
    match failure {
        None | Some(LoginSiteFailure::Known) => {}
        // An answer of the server would replace the page that explains this.
        Some(LoginSiteFailure::LeftToUser) => app.state::<Connections>().forget(organization_id),
        Some(LoginSiteFailure::Retry(delay)) => {
            connections::load_later(app, organization_id, url.clone(), delay);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_keeps_crashing_loads_less_and_less_often() {
        let crashes = Crashes::default();
        let id = OrganizationId::generate();
        let mut now = Instant::now();

        let delays = [(); 5].map(|()| {
            let delay = crashes.add(id, now);
            now += delay.unwrap_or_default() + Duration::from_secs(1);
            delay.map(|delay| delay.as_secs())
        });

        assert_eq!(delays, [None, Some(5), Some(5), Some(10), Some(15)]);
    }

    #[test]
    fn a_page_that_worked_loads_again_at_once() {
        let crashes = Crashes::default();
        let id = OrganizationId::generate();
        let now = Instant::now();
        crashes.add(id, now);

        assert_eq!(crashes.add(id, now + WORKING_TIME), None);
        assert_eq!(crashes.add(OrganizationId::generate(), now), None);
    }
}
