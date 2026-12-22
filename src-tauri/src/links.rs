//! Carries out what `LinkAction` decides.

use std::{
    error::Error,
    fs, io,
    sync::Mutex,
    time::{Duration, Instant, SystemTime},
};

use serde_json::json;
use tauri::{AppHandle, Manager, Url, async_runtime};
use tauri_plugin_opener::{open_path, open_url};
use tokio::time;
use zulip_desktop_core::{
    LinkAction, OrganizationId, PageContent, StateError, address_in, is_for_another_page, link_page,
};

use crate::{
    app_state::{self, AppState, lock},
    connections, pages, shell,
};

/// Nobody clicks this many links in this time, but a script can.
const MAXIMUM_LINKS: usize = 5;
const LIMIT_INTERVAL: Duration = Duration::from_secs(10);
/// How long a browser can take to start and read a page.
const BROWSER_START_TIME: Duration = Duration::from_secs(60);

/// When pages opened the last links.
#[derive(Default)]
pub(crate) struct RecentLinks(Mutex<Vec<(OrganizationId, Instant)>>);

/// What to do when a page asks for a link.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Answer {
    Follow,
    /// The user isn't there, but a login needs it when they come back.
    Keep,
    Ignore,
}

/// Where the user is when a page asks for a link.
#[derive(Clone, Copy)]
struct Situation {
    is_in_use: bool,
    /// A login opens the browser by itself, and a slow server can make the user
    /// wait for that.
    is_login: bool,
}

impl RecentLinks {
    /// Follows a link only if the user is in the page. This doesn't ask whether
    /// they pressed something, because voice control can open a link without
    /// that.
    fn answer(
        &self,
        now: Instant,
        organization_id: OrganizationId,
        situation: Situation,
    ) -> Answer {
        let mut links = lock(&self.0);
        links.retain(|(_, time)| now.duration_since(*time) < LIMIT_INTERVAL);
        let count = links
            .iter()
            .filter(|(id, _)| *id == organization_id)
            .count();
        if !situation.is_in_use {
            // The browser that just opened for this login can have the focus.
            return if situation.is_login && count == 0 {
                Answer::Keep
            } else {
                Answer::Ignore
            };
        }
        if count >= MAXIMUM_LINKS {
            return Answer::Ignore;
        }
        links.push((organization_id, now));
        Answer::Follow
    }
}

/// Handles a link in the page of an organization that asks for a new window.
pub(crate) fn follow(app: &AppHandle, organization_id: OrganizationId, url: Url) {
    let app = app.clone();
    // Starting another program can take a while.
    async_runtime::spawn_blocking(move || {
        let situation = Situation {
            is_in_use: is_in_use(&app, organization_id),
            is_login: pages::content(&app, organization_id) == Some(PageContent::Login),
        };
        match app
            .state::<RecentLinks>()
            .answer(Instant::now(), organization_id, situation)
        {
            Answer::Follow => follow_now(&app, organization_id, &url),
            Answer::Keep => {
                connections::update_page(&app, organization_id, |page| {
                    page.keep_login_link(url, SystemTime::now());
                });
                // The user can have come back in the meantime.
                if is_in_use(&app, organization_id) {
                    follow_waiting(&app, organization_id);
                }
            }
            Answer::Ignore => log::warn!("Ignored a link that the user can't have opened"),
        }
    });
}

/// Opens the browser for a login that wanted to do that while the user wasn't
/// there.
pub(crate) fn follow_waiting(app: &AppHandle, organization_id: OrganizationId) {
    let is_waiting = app
        .state::<AppState>()
        .read(|state| state.page(organization_id).has_waiting_link());
    // Most of the time there is none, and then nothing changes.
    if is_waiting
        && let Some(Some(url)) = connections::update_page(app, organization_id, |page| {
            page.take_waiting_link(SystemTime::now())
        })
    {
        follow(app, organization_id, url);
    }
}

/// Whether the page of an organization may go to an address.
///
/// A link to another organization opens there. Here, it would replace the
/// page, and the list would still show this organization.
///
/// While a server moves, a page may go to the new address before its
/// organization has it. That can be a redirect of the server, also at the end
/// of a login. It looks like a link here, and stopping it would leave the user
/// with a page that can't load.
pub(crate) fn may_navigate(app: &AppHandle, organization_id: OrganizationId, url: &Url) -> bool {
    let is_for_another_page = app.state::<AppState>().read(|state| {
        let organizations = state.organizations();
        organizations
            .get(organization_id)
            .is_some_and(|organization| is_for_another_page(organizations, organization, url))
    });
    if is_for_another_page {
        follow(app, organization_id, url.clone());
    }
    !is_for_another_page && zulip_desktop_core::may_navigate(url)
}

/// Whether the user is in this page.
///
/// A page can ask for a new window at any time, and web views don't say
/// whether the user clicked. A page that the user doesn't see must not
/// interrupt them.
fn is_in_use(app: &AppHandle, organization_id: OrganizationId) -> bool {
    app.state::<AppState>()
        .read(|state| state.is_on_screen(organization_id))
        && shell::window(app).is_some_and(|window| window.is_focused().unwrap_or_default())
}

fn follow_now(app: &AppHandle, organization_id: OrganizationId, url: &Url) {
    let action = app.state::<AppState>().read(|state| {
        let organization = state.organizations().get(organization_id)?;
        Some(LinkAction::for_new_window(
            state.organizations_by_use(),
            organization,
            url,
        ))
    });
    let result = match action {
        Some(LinkAction::Show(target_id)) => show(app, target_id, url),
        Some(LinkAction::OpenExternally) => open_externally(url).map_err(Into::into),
        Some(LinkAction::OfferInBrowser) => offer_in_browser(url),
        Some(LinkAction::Download) => download(app, organization_id, url),
        Some(LinkAction::Ignore) | None => Ok(()),
    };
    // The address can be private, so it isn't logged.
    if let Err(error) = result {
        log::error!("Could not follow a link with {action:?}: {error}");
    }
}

/// Opens a link of the app's own page.
pub(crate) fn open_in_browser(url: &Url) {
    if let Err(error) = open_externally(url) {
        log::error!("Could not open a link of the app: {error}");
    }
}

/// Opens a link in the program that the system has for it.
///
/// The error of the library can contain the link. So this only returns what
/// kind it is, which is safe to log.
fn open_externally(url: &Url) -> io::Result<()> {
    open_url(url, None::<&str>).map_err(|error| match error {
        tauri_plugin_opener::Error::Io(error) => error.kind().into(),
        _ => io::ErrorKind::Other.into(),
    })
}

fn show(app: &AppHandle, organization_id: OrganizationId, url: &Url) -> Result<(), Box<dyn Error>> {
    let Some(address) = app_state::change(app, |state| {
        state.activate_organization(organization_id)?;
        let organization = state.organizations().get(organization_id);
        Ok::<_, StateError>(organization.map(|organization| address_in(organization, url)))
    })?
    else {
        return Ok(());
    };
    // If the web app is there, this only changes the fragment, so it doesn't
    // load again.
    pages::run_script(
        app,
        organization_id,
        &format!("location.href = {}", json!(address)),
    )?;
    Ok(())
}

/// The address can be private, so the page is deleted once the browser has read
/// it.
fn offer_in_browser(url: &Url) -> Result<(), Box<dyn Error>> {
    let folder = tempfile::Builder::new().prefix("zulip-link-").tempdir()?;
    let path = folder.path().join("link.html");
    fs::write(&path, link_page(url))?;
    open_path(path, None::<&str>)?;
    async_runtime::spawn(async move {
        time::sleep(BROWSER_START_TIME).await;
        drop(folder);
    });
    Ok(())
}

/// Lets the page download the file, because it has the login.
fn download(
    app: &AppHandle,
    organization_id: OrganizationId,
    url: &Url,
) -> Result<(), Box<dyn Error>> {
    let script = format!(
        "Object.assign(document.createElement('a'), {{href: {}, download: ''}}).click()",
        json!(url)
    );
    pages::run_script(app, organization_id, &script)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const IN_USE: Situation = Situation {
        is_in_use: true,
        is_login: false,
    };
    const AWAY: Situation = Situation {
        is_in_use: false,
        is_login: false,
    };

    /// The answers at each of these times, in seconds.
    fn answers<const N: usize>(links: [(u64, Situation); N]) -> [Answer; N] {
        let recent_links = RecentLinks::default();
        let organization_id = OrganizationId::generate();
        let start = Instant::now();
        links.map(|(time, situation)| {
            let now = start + Duration::from_secs(time);
            recent_links.answer(now, organization_id, situation)
        })
    }

    #[test]
    fn a_page_cannot_open_many_links_at_once() {
        assert_eq!(
            answers([0, 1, 1, 1, 2, 3, 9].map(|time| (time, IN_USE)))
                .map(|answer| answer == Answer::Follow),
            [true, true, true, true, true, false, false]
        );
    }

    #[test]
    fn the_limit_ends_after_a_moment_and_is_for_one_organization() {
        let recent_links = RecentLinks::default();
        let [id, other_id] = [OrganizationId::generate(), OrganizationId::generate()];
        let start = Instant::now();
        for _ in 0..MAXIMUM_LINKS {
            recent_links.answer(start, id, IN_USE);
        }

        assert_eq!(recent_links.answer(start, id, IN_USE), Answer::Ignore);
        assert_eq!(recent_links.answer(start, other_id, IN_USE), Answer::Follow);
        let later = start + LIMIT_INTERVAL;
        assert_eq!(recent_links.answer(later, id, IN_USE), Answer::Follow);
    }

    #[test]
    fn only_a_login_waits_for_the_user() {
        let login = |situation| Situation {
            is_login: true,
            ..situation
        };
        assert_eq!(answers([(0, AWAY)]), [Answer::Ignore]);
        // The second link comes while the browser opens for the first one.
        assert_eq!(
            answers([(0, login(IN_USE)), (1, login(AWAY)), (60, login(AWAY))]),
            [Answer::Follow, Answer::Ignore, Answer::Keep]
        );
    }
}
