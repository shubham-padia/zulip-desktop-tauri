use std::{
    mem,
    time::{Duration, SystemTime},
};

use serde::Serialize;
use ts_rs::TS;
use url::Url;

use crate::{Backoff, ServerUrl};

/// Whether the page of an organization works, as far as the app can tell.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum Connection {
    /// The page is loading for the first time, or after a problem.
    #[default]
    Loading,
    Connected,
    /// The page works, but asks the user to log in.
    LoggedOut,
    Failed {
        problem: ConnectionProblem,
        /// When the app tries again, in milliseconds since 1970, as `Date.now`
        /// counts. `None` while it is trying.
        #[ts(type = "number | null")]
        next_attempt: Option<u64>,
    },
}

/// Why the page of an organization could not load.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ConnectionProblem {
    /// The server doesn't answer.
    Unreachable,
    /// The server answers that it has a problem.
    ServerError,
    /// The site that the organization logs in through has a problem. The server
    /// knows nothing of that, so the app tries that site itself, or leaves it to
    /// the user.
    LoginSite(LoginSiteProblem),
    InvalidCertificate(CertificateProblem),
    /// This computer has no certificates to check any server with. The app looks
    /// for them only when it starts.
    NoCertificates,
    /// The app can't use the proxy that it started with, so it doesn't try.
    ProxyUnsupported,
    /// The file of the administrator can't be read, and it could choose a proxy.
    UnusableEnterpriseConfig,
    /// The page itself crashed again and again.
    Crashed,
    /// The page doesn't react to the user. It may still recover, so only the
    /// user decides to load it again.
    Unresponsive,
}

/// What is wrong with another site that an organization logs in through.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum LoginSiteProblem {
    Unreachable {
        /// Whether the app tries again by itself.
        is_retried: bool,
    },
    InvalidCertificate(CertificateProblem),
}

/// What is wrong with the certificate of a server.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum CertificateProblem {
    Expired,
    NotYetValid,
    /// It is for another address.
    WrongAddress,
    /// It doesn't come from an authority that the system trusts.
    UnknownIssuer,
    Revoked,
    Other,
}

/// After this, the user has given up on a login that waits for them.
const LONGEST_LOGIN_WAIT: Duration = Duration::from_mins(10);

/// What the app knows about the page of an organization.
///
/// A web view doesn't say on every system whether a page could load. So the
/// app also asks the server itself each time that it loads the page.
#[derive(Clone, Debug, Default)]
#[expect(clippy::struct_excessive_bools, reason = "each can change on its own")]
pub struct PageState {
    /// Whether the server answered since the page last had to load.
    is_server_up: bool,
    /// What the web view shows, once it has loaded.
    content: Option<PageContent>,
    /// Whether the web view could not load the page. It then still shows what it
    /// had before.
    has_load_failed: bool,
    /// Whether the web view has begun to show the page that it last had to load.
    has_started: bool,
    failure: Option<Failure>,
    login_site_backoff: Backoff,
    is_unresponsive: bool,
    /// Whether the server has told the page who is logged in, since the page
    /// started to load. Then it isn't the error page of a server that is down.
    has_user: bool,
    /// Whether the web view is loading, also if it still shows an old page.
    pub is_loading: bool,
    /// The red, green and blue of the background, once the page has loaded.
    pub background: Option<[u8; 3]>,
    can_go_back: bool,
    /// The number of unread messages that the page last told. This stays when
    /// the page loads again.
    unread_count: u32,
    /// Where the login goes on in the browser, if the page wanted to open that
    /// while the user wasn't there.
    waiting_login_link: Option<(Url, SystemTime)>,
    /// What the user pasted to add the organization, until a page has loaded.
    invitation: Option<Url>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PageContent {
    WebApp,
    Login,
    /// An invitation, which can have expired.
    Invitation,
    /// The page of another site that the organization logs in through.
    LoginElsewhere,
}

impl PageContent {
    /// What the page at an address in an organization's web view is.
    #[must_use]
    pub fn at(organization_url: &ServerUrl, url: &Url) -> Self {
        if !organization_url.contains(url) {
            return Self::LoginElsewhere;
        }
        if organization_url.is_invitation(url) {
            return Self::Invitation;
        }
        let is_login = ["/login", "/register/", "/accounts/", "/join/"]
            .iter()
            .any(|path| url.path().starts_with(path));
        if is_login { Self::Login } else { Self::WebApp }
    }
}

/// What the app does about another site to log in that has a problem.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LoginSiteFailure {
    /// Something else is wrong already, or the app knows this.
    Known,
    /// Only the user decides when to try again.
    LeftToUser,
    /// The site loads again after this.
    Retry(Duration),
}

#[derive(Clone, Copy, Debug)]
struct Failure {
    problem: ConnectionProblem,
    next_attempt: Option<u64>,
}

impl PageState {
    #[must_use]
    pub const fn connection(&self) -> Connection {
        match (self.failure, self.content) {
            (Some(failure), _) => Connection::Failed {
                problem: failure.problem,
                next_attempt: failure.next_attempt,
            },
            (None, Some(_)) if self.is_server_up && self.is_unresponsive => Connection::Failed {
                problem: ConnectionProblem::Unresponsive,
                next_attempt: None,
            },
            // What has loaded could be the error page of a server that is down.
            (None, Some(content)) if self.is_server_up => match content {
                PageContent::WebApp => Connection::Connected,
                PageContent::Login | PageContent::Invitation | PageContent::LoginElsewhere => {
                    Connection::LoggedOut
                }
            },
            (None, _) => Connection::Loading,
        }
    }

    /// Whether the user can see the page.
    #[must_use]
    pub const fn is_usable(&self) -> bool {
        matches!(
            self.connection(),
            Connection::Connected | Connection::LoggedOut
        )
    }

    /// From an invitation, this leads to the login page. See
    /// `ServerUrl::back_script`.
    #[must_use]
    pub const fn can_go_back(&self) -> bool {
        self.can_go_back
            || (matches!(self.content, Some(PageContent::Invitation)) && !self.is_loading)
    }

    /// The page has said whether another one is before it.
    pub const fn history_reported(&mut self, can_go_back: bool) {
        self.can_go_back = can_go_back;
    }

    /// Whether the user can be writing a message in the page.
    #[must_use]
    pub const fn is_in_use(&self) -> bool {
        matches!(self.connection(), Connection::Connected) && !self.is_loading
    }

    /// The web view starts to load another page, or the same one again.
    ///
    /// Returns whether the app has to ask the server again. The page can do this
    /// by itself, and then the error page of a server that is down would look
    /// like a page that works.
    pub fn loading_started(&mut self) -> bool {
        let was_usable = self.is_usable();
        self.is_loading = true;
        self.has_load_failed = false;
        self.has_started = true;
        self.has_user = false;
        self.background = None;
        // The new page reports this if it is the web app.
        self.can_go_back = false;
        self.waiting_login_link = None;
        was_usable
    }

    /// Opens an invitation in place of the front page, once.
    ///
    /// The page that the web view still shows no longer counts. Otherwise, an
    /// answer from the server would look as if the invitation had loaded.
    pub fn invite(&mut self, invitation: Url) {
        self.invitation = Some(invitation);
        self.content = None;
        self.has_started = false;
    }

    #[must_use]
    pub const fn invitation(&self) -> Option<&Url> {
        self.invitation.as_ref()
    }

    pub fn page_loaded(&mut self, content: PageContent) {
        // WebKitGTK also says this after a failure.
        if self.has_load_failed {
            return;
        }
        if self.is_retrying_login_site() {
            // The server led there, so it works too.
            self.is_server_up = true;
            self.failure = None;
            self.login_site_backoff = Backoff::new();
        }
        self.content = Some(content);
        self.is_loading = false;
        if self.is_usable() {
            self.invitation = None;
        }
        match content {
            PageContent::WebApp => self.waiting_login_link = None,
            // Another user can log in.
            PageContent::Login | PageContent::Invitation => self.unread_count = 0,
            // This page can't tell the app about its history, and may have no
            // link back to the organization.
            PageContent::LoginElsewhere => {
                self.unread_count = 0;
                self.can_go_back = true;
            }
        }
    }

    /// Whether the user waits for a page, and nothing is known to be wrong.
    #[must_use]
    pub const fn is_unfinished(&self) -> bool {
        self.failure.is_none() && self.content.is_none()
    }

    #[must_use]
    pub const fn has_started(&self) -> bool {
        self.has_started
    }

    /// The web view could not load the page. Returns whether nothing else is wrong
    /// with the server so far.
    pub const fn load_failed(&mut self) -> bool {
        self.has_load_failed = true;
        self.has_user = false;
        self.content = None;
        self.is_loading = false;
        self.can_go_back = false;
        self.failure.is_none()
    }

    /// The page of another site to log in can't be used: it doesn't answer, or its
    /// certificate has a problem. `now` is in milliseconds since 1970.
    pub fn login_site_failed(
        &mut self,
        certificate_problem: Option<CertificateProblem>,
        now: u64,
    ) -> LoginSiteFailure {
        // What the user sent from a page of that site is lost. They have to begin
        // again.
        let is_lost = self.content == Some(PageContent::LoginElsewhere);
        let is_new = self.is_retrying_login_site() || self.failure.is_none();
        self.load_failed();
        if !is_new {
            return LoginSiteFailure::Known;
        }
        let is_retried = certificate_problem.is_none() && !is_lost;
        let delay = is_retried.then(|| self.login_site_backoff.next_delay());
        self.failure = Some(Failure {
            problem: ConnectionProblem::LoginSite(certificate_problem.map_or(
                LoginSiteProblem::Unreachable { is_retried },
                LoginSiteProblem::InvalidCertificate,
            )),
            next_attempt: delay
                .and_then(|delay| now.checked_add(delay.as_millis().try_into().ok()?)),
        });
        delay.map_or(LoginSiteFailure::LeftToUser, LoginSiteFailure::Retry)
    }

    const fn is_retrying_login_site(&self) -> bool {
        matches!(
            self.failure,
            Some(Failure {
                problem: ConnectionProblem::LoginSite(LoginSiteProblem::Unreachable {
                    is_retried: true
                }),
                next_attempt: None,
            })
        )
    }

    /// Keeps a link that a login asked for while the user wasn't there.
    pub fn keep_login_link(&mut self, url: Url, now: SystemTime) {
        if matches!(url.scheme(), "http" | "https") {
            self.waiting_login_link = Some((url, now));
        }
    }

    #[must_use]
    pub const fn has_waiting_link(&self) -> bool {
        self.waiting_login_link.is_some()
    }

    /// Forgets the link if it is old. A browser that opens hours later would
    /// only surprise the user.
    pub fn take_waiting_link(&mut self, now: SystemTime) -> Option<Url> {
        let (url, kept_at) = self.waiting_login_link.take()?;
        // `Instant` stands still while the computer sleeps. If the clock was set
        // back, nobody knows how old the link is.
        let age = now.duration_since(kept_at).ok()?;
        (age < LONGEST_LOGIN_WAIT).then_some(url)
    }

    /// Notes a new number of unread messages. Returns whether messages arrived.
    ///
    /// A page tells how many there are when it has loaded. Some do so later, so
    /// the number from before also shows which messages are not new.
    pub const fn unread_count_reported(&mut self, count: u32) -> bool {
        let previous = mem::replace(&mut self.unread_count, count);
        !self.is_loading && count > previous
    }

    /// The page has said who is logged in.
    pub const fn user_reported(&mut self) {
        self.has_user = true;
    }

    pub const fn responsiveness_changed(&mut self, is_responsive: bool) {
        self.is_unresponsive = !is_responsive;
    }

    /// The web view shows nothing until the page loads again.
    pub fn crashed(&mut self) {
        self.content = None;
        self.has_user = false;
        self.has_started = false;
        self.waiting_login_link = None;
        self.is_unresponsive = false;
        self.is_loading = true;
        self.background = None;
        self.can_go_back = false;
    }

    /// The app is asking the server again.
    pub const fn attempt_started(&mut self) {
        if let Some(failure) = &mut self.failure {
            failure.next_attempt = None;
        }
    }

    /// Returns whether the page has to load again.
    pub fn server_answered(&mut self) -> bool {
        self.is_server_up = true;
        let has_failed = self.failure.is_some() || self.has_load_failed;
        if has_failed {
            self.failure = None;
            self.login_site_backoff = Backoff::new();
            self.content = None;
            self.has_started = false;
        } else if self.content.is_some() {
            self.invitation = None;
        }
        has_failed
    }

    /// The app got no answer from the server. A page that works stays, because the
    /// server can be too slow for the app only, and the user could be writing.
    pub const fn attempt_failed(&mut self, problem: ConnectionProblem, next_attempt: u64) {
        if self.has_user && self.failure.is_none() {
            self.is_server_up = true;
            return;
        }
        self.is_server_up = false;
        self.is_loading = false;
        self.failure = Some(Failure {
            problem,
            next_attempt: Some(next_attempt),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOWN: ConnectionProblem = ConnectionProblem::ServerError;

    #[test]
    fn a_page_is_shown_once_it_has_loaded_from_a_server_that_works() {
        let mut page = PageState::default();
        assert_eq!(page.connection(), Connection::Loading);

        page.page_loaded(PageContent::WebApp);
        assert_eq!(page.connection(), Connection::Loading);
        assert!(!page.server_answered());

        assert_eq!(page.connection(), Connection::Connected);
        assert!(page.is_usable());
        page.page_loaded(PageContent::Login);
        assert_eq!(page.connection(), Connection::LoggedOut);
    }

    #[test]
    fn the_error_page_of_a_server_is_never_shown() {
        let mut page = PageState::default();

        page.page_loaded(PageContent::WebApp);
        page.attempt_failed(DOWN, 5);
        assert_eq!(
            page.connection(),
            Connection::Failed {
                problem: DOWN,
                next_attempt: Some(5)
            }
        );
        page.page_loaded(PageContent::WebApp);

        assert!(!page.is_usable());
    }

    /// The app shows a dark color in a dark theme until it knows the new one.
    #[test]
    fn the_next_page_does_not_get_the_background_of_this_one() {
        let mut page = PageState {
            background: Some([255, 255, 255]),
            ..PageState::default()
        };
        page.loading_started();
        assert_eq!(page.background, None);

        page.background = Some([255, 255, 255]);
        page.crashed();
        assert_eq!(page.background, None);
    }

    #[test]
    fn the_app_asks_the_server_again_if_a_page_that_worked_loads_again() {
        let mut page = PageState::default();
        assert!(!page.loading_started());
        page.server_answered();
        page.page_loaded(PageContent::WebApp);

        assert!(page.loading_started());
        page.page_loaded(PageContent::WebApp);
        page.attempt_failed(DOWN, 5);
        assert!(!page.is_usable());

        // The app loads the page because the server has just answered.
        assert!(page.server_answered());
        assert!(!page.loading_started());
    }

    #[test]
    fn a_page_that_works_stays_if_the_app_gets_no_answer() {
        let mut page = PageState::default();
        page.loading_started();
        page.page_loaded(PageContent::WebApp);
        page.user_reported();
        page.attempt_failed(DOWN, 5);
        assert_eq!(page.connection(), Connection::Connected);
        assert!(!page.server_answered());

        // The next page could be an error page.
        page.loading_started();
        page.page_loaded(PageContent::WebApp);
        page.attempt_failed(DOWN, 5);
        assert!(!page.is_usable());
    }

    #[test]
    fn a_page_that_is_gone_does_not_count_as_one_that_works() {
        let load_failed = |page: &mut PageState| {
            page.load_failed();
        };
        let ways: [fn(&mut PageState); 2] = [load_failed, PageState::crashed];
        for end in ways {
            let mut page = PageState::default();
            page.server_answered();
            page.loading_started();
            page.page_loaded(PageContent::WebApp);
            page.user_reported();
            page.history_reported(true);

            end(&mut page);
            assert!(!page.can_go_back());
            page.attempt_failed(DOWN, 5);
            assert_eq!(
                page.connection(),
                Connection::Failed {
                    problem: DOWN,
                    next_attempt: Some(5),
                }
            );
        }
    }

    #[test]
    fn a_page_that_crashed_has_to_start_again() {
        let mut page = PageState::default();
        page.loading_started();
        assert!(page.has_started());

        page.crashed();
        assert!(!page.has_started());
    }

    #[test]
    fn an_old_page_does_not_hide_that_the_server_is_still_down() {
        let mut page = PageState::default();
        page.attempt_failed(DOWN, 5);
        // The web view still has the page from before.
        page.user_reported();

        page.attempt_started();
        page.attempt_failed(DOWN, 10);

        assert_eq!(
            page.connection(),
            Connection::Failed {
                problem: DOWN,
                next_attempt: Some(10),
            }
        );
    }

    /// The page wants to log in on another site, and that one doesn't answer.
    fn open_missing_login_site() -> PageState {
        let mut page = PageState::default();
        page.server_answered();
        page.page_loaded(PageContent::Login);
        page.loading_started();
        let failure = page.login_site_failed(None, 1000);
        assert_eq!(failure, LoginSiteFailure::Retry(Duration::from_secs(5)));
        assert_eq!(page.connection(), missing_login_site(true, Some(6000)));
        page
    }

    fn missing_login_site(is_retried: bool, next_attempt: Option<u64>) -> Connection {
        Connection::Failed {
            problem: ConnectionProblem::LoginSite(LoginSiteProblem::Unreachable { is_retried }),
            next_attempt,
        }
    }

    #[test]
    fn a_problem_of_the_login_site_is_not_one_of_the_server() {
        let mut page = open_missing_login_site();
        // WebKitGTK also says this after a failure.
        page.page_loaded(PageContent::LoginElsewhere);
        assert_eq!(page.connection(), missing_login_site(true, Some(6000)));
        assert_eq!(page.login_site_failed(None, 1000), LoginSiteFailure::Known);
        assert_eq!(page.connection(), missing_login_site(true, Some(6000)));

        // The user opens the organization again.
        page.attempt_started();
        assert!(page.server_answered());
        page.loading_started();
        page.page_loaded(PageContent::Login);
        assert_eq!(page.connection(), Connection::LoggedOut);
    }

    #[test]
    fn a_login_site_loads_again_until_it_answers() {
        let mut page = open_missing_login_site();
        for delay in [5, 10] {
            page.attempt_started();
            page.loading_started();
            assert_eq!(page.connection(), missing_login_site(true, None));
            let failure = page.login_site_failed(None, 0);
            assert_eq!(failure, LoginSiteFailure::Retry(Duration::from_secs(delay)));
        }
        page.attempt_started();
        page.loading_started();
        page.page_loaded(PageContent::LoginElsewhere);
        assert_eq!(page.connection(), Connection::LoggedOut);

        // What the user sent from there is lost.
        page.loading_started();
        let failure = page.login_site_failed(None, 0);
        assert_eq!(failure, LoginSiteFailure::LeftToUser);
        assert_eq!(page.connection(), missing_login_site(false, None));
    }

    #[test]
    fn a_login_site_loads_again_soon_after_it_worked() {
        let first_wait = LoginSiteFailure::Retry(Duration::from_secs(5));
        for is_user_faster in [true, false] {
            let mut page = open_missing_login_site();
            for _ in 0..3 {
                page.attempt_started();
                page.loading_started();
                page.login_site_failed(None, 0);
            }
            if is_user_faster {
                page.attempt_started();
                page.server_answered();
            } else {
                page.attempt_started();
                page.loading_started();
                page.page_loaded(PageContent::LoginElsewhere);
            }
            page.loading_started();
            page.page_loaded(PageContent::Login);
            page.loading_started();
            assert_eq!(page.login_site_failed(None, 0), first_wait);
        }
    }

    #[test]
    fn a_login_site_can_answer_before_the_server() {
        let mut page = PageState::default();
        page.loading_started();
        page.login_site_failed(None, 0);
        page.attempt_started();
        page.loading_started();
        page.page_loaded(PageContent::LoginElsewhere);
        assert_eq!(page.connection(), Connection::LoggedOut);
    }

    #[test]
    fn the_app_does_not_retry_a_login_site_with_a_bad_certificate() {
        let mut page = open_missing_login_site();
        page.attempt_started();
        page.loading_started();
        let problem = CertificateProblem::Expired;
        let failure = page.login_site_failed(Some(problem), 0);
        assert_eq!(failure, LoginSiteFailure::LeftToUser);
        let expected = Connection::Failed {
            problem: ConnectionProblem::LoginSite(LoginSiteProblem::InvalidCertificate(problem)),
            next_attempt: None,
        };
        assert_eq!(page.connection(), expected);
    }

    #[test]
    fn a_page_that_could_not_load_loads_again_when_the_server_answers() {
        let mut page = PageState::default();
        page.server_answered();
        page.loading_started();
        page.page_loaded(PageContent::WebApp);

        assert!(page.load_failed());
        page.page_loaded(PageContent::WebApp);
        assert_eq!(page.connection(), Connection::Loading);
        assert!(page.server_answered());
        page.loading_started();
        page.page_loaded(PageContent::WebApp);

        assert_eq!(page.connection(), Connection::Connected);
        assert!(!page.server_answered());
    }

    #[test]
    fn a_page_is_unfinished_until_it_has_loaded() {
        let mut page = PageState::default();
        page.server_answered();
        assert!(page.is_unfinished() && !page.has_started());
        page.loading_started();
        assert!(page.is_unfinished() && page.has_started());
        page.page_loaded(PageContent::WebApp);
        assert!(!page.is_unfinished());

        // The user could be writing in this one.
        page.loading_started();
        assert!(!page.is_unfinished());

        page.crashed();
        assert!(page.is_unfinished() && !page.has_started());

        page.attempt_failed(ConnectionProblem::Unreachable, 0);
        assert!(!page.is_unfinished());
        page.server_answered();
        assert!(page.is_unfinished() && !page.has_started());
    }

    #[test]
    fn an_invitation_is_opened_until_it_has_loaded() {
        let invitation: Url = "https://zulip.example.com/join/key/".parse().unwrap();
        let mut page = PageState::default();
        page.invite(invitation.clone());

        // The page has loaded, but it can be the error page of the server.
        page.page_loaded(PageContent::WebApp);
        assert_eq!(page.invitation(), Some(&invitation));
        page.attempt_failed(DOWN, 5);
        page.page_loaded(PageContent::WebApp);
        assert!(page.server_answered());
        assert_eq!(page.invitation(), Some(&invitation));

        page.page_loaded(PageContent::WebApp);
        assert_eq!(page.invitation(), None);

        // The page can also load before the server has answered the app.
        let mut page = PageState::default();
        page.invite(invitation);
        page.page_loaded(PageContent::WebApp);
        assert!(!page.server_answered());
        assert_eq!(page.invitation(), None);
    }

    #[test]
    fn an_invitation_stays_if_the_server_answers_before_it_loads() {
        let invitation: Url = "https://zulip.example.com/join/key/".parse().unwrap();
        let mut page = PageState::default();
        page.server_answered();
        page.page_loaded(PageContent::Login);

        page.invite(invitation.clone());
        page.server_answered();
        page.loading_started();
        page.server_answered();
        page.load_failed();
        assert!(page.server_answered());
        assert_eq!(page.invitation(), Some(&invitation));

        page.loading_started();
        page.page_loaded(PageContent::Login);
        assert_eq!(page.invitation(), None);
    }

    #[test]
    fn a_page_is_in_use_from_when_it_has_loaded_until_it_loads_again() {
        let mut page = PageState::default();
        assert!(!page.is_in_use());
        page.is_loading = true;
        page.server_answered();
        assert!(!page.is_in_use());
        page.page_loaded(PageContent::WebApp);
        assert!(page.is_in_use());
        page.is_loading = true;
        assert!(!page.is_in_use());
        page.page_loaded(PageContent::Login);
        assert!(!page.is_in_use());
    }

    #[test]
    fn a_page_says_whether_the_user_can_go_back() {
        let mut page = PageState::default();
        assert!(!page.can_go_back());

        page.history_reported(true);
        assert!(page.can_go_back());

        page.history_reported(false);
        assert!(!page.can_go_back());
    }

    #[test]
    fn the_user_can_go_back_from_the_login_of_another_site() {
        let mut page = PageState::default();
        page.server_answered();

        page.loading_started();
        page.page_loaded(PageContent::LoginElsewhere);
        assert_eq!(page.connection(), Connection::LoggedOut);
        assert!(page.can_go_back());

        page.loading_started();
        page.page_loaded(PageContent::Login);
        assert!(!page.can_go_back());
    }

    #[test]
    fn the_user_can_go_back_from_an_invitation_that_is_the_first_page() {
        let mut page = PageState::default();
        page.server_answered();
        page.loading_started();
        page.history_reported(false);
        page.page_loaded(PageContent::Invitation);
        assert_eq!(page.connection(), Connection::LoggedOut);
        assert!(page.can_go_back());

        page.loading_started();
        assert!(!page.can_go_back());
        page.page_loaded(PageContent::Login);
        assert!(!page.can_go_back());
    }

    #[test]
    fn a_login_page_is_recognized_by_its_address() {
        let organization_url = "https://zulip.example.com".parse().unwrap();
        for (url, content) in [
            ("https://zulip.example.com/", PageContent::WebApp),
            (
                "https://zulip.example.com/#narrow/login",
                PageContent::WebApp,
            ),
            (
                "https://zulip.example.com/login/?next=/",
                PageContent::Login,
            ),
            ("https://zulip.example.com/accounts/go/", PageContent::Login),
            ("https://zulip.example.com/join/key/", PageContent::Login),
            (
                "https://zulip.example.com/join/abcdefghijklmnopqrstu234/",
                PageContent::Invitation,
            ),
            ("https://zulip.example.com/register/", PageContent::Login),
            ("https://login.example.org/", PageContent::LoginElsewhere),
        ] {
            let url = url.parse().unwrap();
            assert_eq!(PageContent::at(&organization_url, &url), content, "{url}");
        }
    }

    #[test]
    fn only_new_messages_count_as_arrived() {
        let mut page = PageState {
            is_loading: true,
            ..PageState::default()
        };
        assert!(!page.unread_count_reported(3));
        page.page_loaded(PageContent::WebApp);

        assert!(page.unread_count_reported(4));
        assert!(!page.unread_count_reported(2));

        page.is_loading = true;
        page.page_loaded(PageContent::WebApp);
        assert!(!page.unread_count_reported(2));
        assert!(page.unread_count_reported(3));

        for login in [PageContent::Login, PageContent::LoginElsewhere] {
            page.page_loaded(login);
            page.page_loaded(PageContent::WebApp);
            assert!(page.unread_count_reported(1), "{login:?}");
        }
    }

    #[test]
    fn the_first_message_counts_as_arrived() {
        let mut page = PageState::default();
        page.page_loaded(PageContent::WebApp);

        // The page doesn't tell that there are none.
        assert!(page.unread_count_reported(1));
    }

    #[test]
    fn the_link_of_a_login_waits_only_as_long_as_its_page() {
        let link: Url = "https://zulip.example.com/accounts/login/start/sso/"
            .parse()
            .unwrap();
        let now = SystemTime::now();
        let mut page = PageState::default();
        page.keep_login_link("mailto:iago@zulip.example.com".parse().unwrap(), now);
        assert_eq!(page.take_waiting_link(now), None);

        page.keep_login_link(link.clone(), now);
        // The page can ask for the link before it has loaded completely.
        page.page_loaded(PageContent::Login);
        assert_eq!(page.take_waiting_link(now), Some(link.clone()));
        assert_eq!(page.take_waiting_link(now), None);

        let ends: [fn(&mut PageState); 3] = [
            |page| {
                page.loading_started();
            },
            PageState::crashed,
            |page| page.page_loaded(PageContent::WebApp),
        ];
        for end in ends {
            page.keep_login_link(link.clone(), now);
            assert!(page.has_waiting_link());
            end(&mut page);
            assert!(!page.has_waiting_link());
        }
    }

    #[test]
    fn a_login_does_not_open_the_browser_hours_later() {
        let link: Url = "https://zulip.example.com/accounts/login/start/sso/"
            .parse()
            .unwrap();
        let start = SystemTime::now();
        for (now, expected) in [
            (start + Duration::from_mins(9), Some(link.clone())),
            (start + LONGEST_LOGIN_WAIT, None),
            // Somebody has set the clock back.
            (start - Duration::from_mins(1), None),
        ] {
            let mut page = PageState::default();
            page.keep_login_link(link.clone(), start);

            assert_eq!(page.take_waiting_link(now), expected);
        }
    }

    #[test]
    fn a_page_that_crashed_is_hidden_until_it_loads() {
        let mut page = PageState::default();
        page.server_answered();
        page.page_loaded(PageContent::WebApp);

        page.crashed();
        assert_eq!(page.connection(), Connection::Loading);
        page.page_loaded(PageContent::WebApp);

        assert_eq!(page.connection(), Connection::Connected);
    }

    #[test]
    fn a_page_that_keeps_crashing_has_a_problem_until_it_loads() {
        let mut page = PageState::default();
        page.server_answered();
        page.page_loaded(PageContent::WebApp);

        page.crashed();
        page.attempt_failed(ConnectionProblem::Crashed, 5);
        assert_eq!(
            page.connection(),
            Connection::Failed {
                problem: ConnectionProblem::Crashed,
                next_attempt: Some(5),
            }
        );

        page.attempt_started();
        assert!(page.server_answered());
        assert_eq!(page.connection(), Connection::Loading);
    }

    #[test]
    fn a_page_that_does_not_respond_can_recover() {
        let mut page = PageState::default();
        page.server_answered();
        page.page_loaded(PageContent::WebApp);
        let unresponsive = Connection::Failed {
            problem: ConnectionProblem::Unresponsive,
            next_attempt: None,
        };

        page.responsiveness_changed(false);
        assert_eq!(page.connection(), unresponsive);
        page.responsiveness_changed(true);
        assert_eq!(page.connection(), Connection::Connected);

        page.responsiveness_changed(false);
        page.crashed();
        page.page_loaded(PageContent::WebApp);
        assert_eq!(page.connection(), Connection::Connected);
    }

    #[test]
    fn a_page_loads_again_after_a_problem() {
        let mut page = PageState::default();
        page.attempt_failed(DOWN, 5);

        page.attempt_started();
        assert_eq!(
            page.connection(),
            Connection::Failed {
                problem: DOWN,
                next_attempt: None
            }
        );
        page.page_loaded(PageContent::WebApp);
        assert!(page.server_answered());

        assert_eq!(page.connection(), Connection::Loading);
        page.page_loaded(PageContent::WebApp);
        assert_eq!(page.connection(), Connection::Connected);
    }
}
