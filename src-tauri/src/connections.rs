//! Asks the server of each organization whether it works, and tries again
//! until it does.

use std::{
    collections::HashMap,
    sync::Mutex,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tauri::{
    AppHandle, Manager, Url,
    async_runtime::{self, JoinHandle},
};
use tokio::time;
use zulip_desktop_core::{
    Backoff, Connection, ConnectionProblem, OrganizationId, OrganizationUpdate, PageState,
    Redirects, ServerClient, ServerUrl,
};

#[cfg(target_os = "macos")]
use crate::crashes;
use crate::{
    app_state::{self, AppState, lock},
    pages,
};

const WAKE_CHECK_INTERVAL: Duration = Duration::from_secs(10);
/// A timer can also be late because the computer is busy.
const SHORTEST_SLEEP: Duration = Duration::from_secs(30);

/// macOS doesn't say that a page could not load. A server that answers needs far
/// less than this to go on with its page.
#[cfg(target_os = "macos")]
const LONGEST_PAUSE: Duration = Duration::from_mins(1);

/// The attempts that are under way or planned.
#[derive(Default)]
pub(crate) struct Connections(Mutex<HashMap<OrganizationId, JoinHandle<()>>>);

impl Connections {
    pub(crate) fn forget(&self, organization_id: OrganizationId) {
        if let Some(attempts) = lock(&self.0).remove(&organization_id) {
            attempts.abort();
        }
    }
}

/// Asks the server of an organization now. If it has a problem, tries again
/// until it answers, and then loads the page.
pub(crate) fn check(app: &AppHandle, organization_id: OrganizationId) {
    // No page may load, until the app starts with another proxy.
    if app.state::<AppState>().read(|state| state.proxy().is_err()) {
        return;
    }
    start(
        app,
        organization_id,
        try_until_it_answers(app.clone(), organization_id),
    );
}

/// Shows a problem of the page itself, and loads it again after a while.
pub(crate) fn check_later(
    app: &AppHandle,
    organization_id: OrganizationId,
    problem: ConnectionProblem,
    delay: Duration,
) {
    let app_to_check = app.clone();
    start(app, organization_id, async move {
        wait(&app_to_check, organization_id, problem, delay).await;
        try_until_it_answers(app_to_check, organization_id).await;
    });
}

/// Loads a page of another site after a while. Only the page itself then tells
/// whether that worked.
pub(crate) fn load_later(
    app: &AppHandle,
    organization_id: OrganizationId,
    url: Url,
    delay: Duration,
) {
    let app_to_load = app.clone();
    start(app, organization_id, async move {
        time::sleep(delay).await;
        app_state::update_page(&app_to_load, organization_id, PageState::attempt_started);
        pages::load_url(&app_to_load, organization_id, url);
    });
}

/// Does this in place of the attempts that are under way or planned.
fn start(
    app: &AppHandle,
    organization_id: OrganizationId,
    attempts: impl Future<Output = ()> + Send + 'static,
) {
    let attempts = async_runtime::spawn(attempts);
    let connections = app.state::<Connections>();
    let previous = lock(&connections.0).insert(organization_id, attempts);
    if let Some(previous) = previous {
        previous.abort();
    }
}

/// Checks every organization that has a problem, without waiting any longer.
pub(crate) fn check_failed(app: &AppHandle) {
    let organization_ids: Vec<OrganizationId> = app.state::<AppState>().read(|state| {
        state
            .organizations()
            .iter()
            .map(|organization| organization.organization_id)
            .filter(|organization_id| {
                let connection = state.page(*organization_id).connection();
                // An unresponsive page may still recover, with the user's work.
                matches!(connection, Connection::Failed { problem, .. }
                    if problem != ConnectionProblem::Unresponsive)
            })
            .collect()
    });
    for organization_id in organization_ids {
        check(app, organization_id);
    }
}

async fn try_until_it_answers(app: AppHandle, organization_id: OrganizationId) {
    let mut backoff = Backoff::new();
    loop {
        app_state::update_page(&app, organization_id, PageState::attempt_started);
        let url = app.state::<AppState>().read(|state| {
            let organization = state.organizations().get(organization_id)?;
            Some(organization.url.clone())
        });
        let Some(url) = url else { return };

        let client = app.state::<ServerClient>();
        let canonical_url = match client.fetch_info(&url, Redirects::Encrypted).await {
            Ok(info) => {
                let canonical_url = info.url.clone();
                app_state::change(&app, |state| {
                    // If the other address doesn't answer now, the next start of
                    // the app has to ask again.
                    if !state.is_repeated_preset(organization_id, &info.url) {
                        state.update_organization(organization_id, OrganizationUpdate::Info(info));
                    }
                });
                Some(canonical_url)
            }
            Err(error) => {
                log::warn!("Organization {organization_id}: {error}");
                if let Some(problem) = error.connection_problem() {
                    // The old address may never answer again.
                    if pages::finish_move(&app, organization_id) {
                        return;
                    }
                    wait(&app, organization_id, problem, backoff.next_delay()).await;
                    continue;
                }
                None
            }
        };

        if app_state::update_page(&app, organization_id, PageState::server_answered) == Some(true) {
            app_state::change(&app, |state| state.retry_icon(organization_id));
            pages::load_after_problem(&app, organization_id);
        }
        if let Some(url) = canonical_url {
            follow(&app, organization_id, &url).await;
        }
        #[cfg(target_os = "macos")]
        watch_load(&app, organization_id).await;
        return;
    }
}

/// Finds out whether the page could not load, although the server answered. The
/// user would wait for it without an end.
#[cfg(target_os = "macos")]
async fn watch_load(app: &AppHandle, organization_id: OrganizationId) {
    let mut last_progress = None;
    loop {
        time::sleep(LONGEST_PAUSE).await;
        let page = app
            .state::<AppState>()
            .read(|state| state.page(organization_id));
        if !page.is_unfinished() {
            return;
        }
        // A large page can take longer on a slow network.
        let progress = pages::load_progress(app, organization_id).await;
        if !page.has_started() || progress.is_some() && progress == last_progress {
            crashes::recover_load(app, organization_id, None);
            return;
        }
        last_progress = progress;
    }
}

/// Follows a server to the address that it gives, if that is another one and
/// the same server answers there. It can be set up with a wrong address, or with
/// one that only works in its own network.
///
/// The address itself has to answer. One that only leads back to the old address
/// has no page to show.
async fn follow(app: &AppHandle, organization_id: OrganizationId, url: &ServerUrl) {
    let (may_relocate, is_repeated) = app.state::<AppState>().read(|state| {
        (
            state.may_relocate(organization_id, url),
            state.is_repeated_preset(organization_id, url),
        )
    });
    if !may_relocate && !is_repeated {
        return;
    }
    match app
        .state::<ServerClient>()
        .fetch_info(url, Redirects::None)
        .await
    {
        Ok(info) if info.url == *url && is_repeated => {
            pages::remove_repeated_preset(app, organization_id, url);
        }
        Ok(info) if info.url == *url => {
            pages::relocate(app, organization_id, info);
        }
        Ok(_) => log::warn!("Organization {organization_id}: the new address gives another one"),
        Err(error) => log::warn!("Organization {organization_id}: the new address: {error}"),
    }
}

/// Shows a problem until the next attempt.
async fn wait(
    app: &AppHandle,
    organization_id: OrganizationId,
    problem: ConnectionProblem,
    delay: Duration,
) {
    app_state::update_page(app, organization_id, |page| {
        page.attempt_failed(problem, milliseconds_since_1970(SystemTime::now() + delay));
    });
    time::sleep(delay).await;
}

pub(crate) fn milliseconds_since_1970(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| duration.as_millis().try_into().ok())
        .unwrap_or_default()
}

/// Checks the organizations that have a problem when the computer wakes.
///
/// Timers can stand still while it sleeps, so a long wait would go on.
pub(crate) fn watch_for_wake(app: &AppHandle) {
    let app = app.clone();
    thread::spawn(move || {
        loop {
            let start = SystemTime::now();
            thread::sleep(WAKE_CHECK_INTERVAL);
            let passed = start.elapsed().unwrap_or_default();
            if passed > WAKE_CHECK_INTERVAL + SHORTEST_SLEEP {
                check_failed(&app);
            }
        }
    });
}
