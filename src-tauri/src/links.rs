//! Carries out what `LinkAction` decides.

use std::{
    error::Error,
    fs, io,
    sync::Mutex,
    time::{Duration, Instant},
};

use serde_json::json;
use tauri::{AppHandle, Manager, Url, async_runtime};
use tauri_plugin_opener::{open_path, open_url};
use tokio::time;
use zulip_desktop_core::{LinkAction, OrganizationId, is_for_another_page, link_page};

use crate::{
    app_state::{self, AppState, lock},
    pages, shell,
};

/// Nobody clicks this many links in this time, but a script can.
const MAXIMUM_LINKS: usize = 5;
const LIMIT_INTERVAL: Duration = Duration::from_secs(10);
/// How long a browser can take to start and read a page.
const BROWSER_START_TIME: Duration = Duration::from_secs(60);

/// When pages opened the last links.
#[derive(Default)]
pub(crate) struct RecentLinks(Mutex<Vec<(OrganizationId, Instant)>>);

impl RecentLinks {
    /// Whether a page may open a link now. This doesn't ask whether the user
    /// pressed something, because voice control can open a link without that.
    fn may_follow(&self, now: Instant, organization_id: OrganizationId) -> bool {
        let mut links = lock(&self.0);
        links.retain(|(_, time)| now.duration_since(*time) < LIMIT_INTERVAL);
        let count = links
            .iter()
            .filter(|(id, _)| *id == organization_id)
            .count();
        let is_allowed = count < MAXIMUM_LINKS;
        if is_allowed {
            links.push((organization_id, now));
        }
        is_allowed
    }
}

/// Handles a link in the page of an organization that asks for a new window.
pub(crate) fn follow(app: &AppHandle, organization_id: OrganizationId, url: Url) {
    let app = app.clone();
    // Starting another program can take a while.
    async_runtime::spawn_blocking(move || {
        if is_in_use(&app, organization_id)
            && app
                .state::<RecentLinks>()
                .may_follow(Instant::now(), organization_id)
        {
            follow_now(&app, organization_id, &url);
        } else {
            log::warn!("Ignored a link that the user can't have opened");
        }
    });
}

/// Whether the page of an organization may go to an address.
///
/// A link to another organization opens there. Here, it would replace the
/// page, and the list would still show this organization.
pub(crate) fn may_navigate(app: &AppHandle, organization_id: OrganizationId, url: &Url) -> bool {
    let is_for_another_page = app
        .state::<AppState>()
        .read(|state| is_for_another_page(state.organizations(), organization_id, url));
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
        .read(|state| state.active_organization_id() == Some(organization_id))
        && shell::window(app).is_some_and(|window| window.is_focused().unwrap_or_default())
}

fn follow_now(app: &AppHandle, organization_id: OrganizationId, url: &Url) {
    let action = app.state::<AppState>().read(|state| {
        let organizations = state.organizations();
        let organization = organizations.get(organization_id)?;
        Some(LinkAction::for_new_window(organizations, organization, url))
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
    app_state::change(app, |state| state.activate_organization(organization_id))?;
    // If the web app is there, this only changes the fragment, so it doesn't
    // load again.
    pages::run_script(
        app,
        organization_id,
        &format!("location.href = {}", json!(url)),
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

    #[test]
    fn a_page_cannot_open_many_links_at_once() {
        let recent_links = RecentLinks::default();
        let organization_id = OrganizationId::generate();
        let start = Instant::now();

        assert_eq!(
            [0, 1, 1, 1, 2, 3, 9].map(|time| {
                recent_links.may_follow(start + Duration::from_secs(time), organization_id)
            }),
            [true, true, true, true, true, false, false]
        );
    }

    #[test]
    fn the_limit_ends_after_a_moment_and_is_for_one_organization() {
        let recent_links = RecentLinks::default();
        let [id, other_id] = [OrganizationId::generate(), OrganizationId::generate()];
        let start = Instant::now();
        for _ in 0..MAXIMUM_LINKS {
            recent_links.may_follow(start, id);
        }

        assert!(!recent_links.may_follow(start, id));
        assert!(recent_links.may_follow(start, other_id));
        assert!(recent_links.may_follow(start + LIMIT_INTERVAL, id));
    }
}
