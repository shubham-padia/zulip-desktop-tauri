//! Completes a login that the user started in the app and did in their browser.
//!
//! The browser shows a login token that is encrypted for the page in the app.
//! When the user copies it and returns to the app, the page gets the token.

use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use arboard::Clipboard;
use tauri::{AppHandle, Manager, async_runtime::spawn_blocking};
use zulip_desktop_core::{LoginKey, OrganizationId};

use crate::{
    app_state::{AppState, lock},
    shell,
};

const CHECK_INTERVAL: Duration = Duration::from_secs(1);

/// The pages that wait for a token, as a number for each wait. A later wait of
/// the same organization ends the one before.
#[derive(Default)]
pub(crate) struct Logins {
    last_number: AtomicU64,
    waits: Mutex<HashMap<OrganizationId, u64>>,
}

impl Logins {
    fn start(&self, organization_id: OrganizationId) -> u64 {
        let number = self.last_number.fetch_add(1, Ordering::Relaxed);
        lock(&self.waits).insert(organization_id, number);
        number
    }

    /// Ends the wait of a page that is gone.
    pub(crate) fn stop(&self, organization_id: OrganizationId) {
        lock(&self.waits).remove(&organization_id);
    }

    fn is_waiting(&self, organization_id: OrganizationId, number: u64) -> bool {
        lock(&self.waits).get(&organization_id) == Some(&number)
    }
}

/// Waits until the user copies a token that was made for this key. Returns
/// `None` if the page is gone before that.
pub(crate) async fn wait_for_token(
    app: &AppHandle,
    organization_id: OrganizationId,
    key: LoginKey,
) -> Option<String> {
    let logins = app.state::<Logins>();
    let number = logins.start(organization_id);
    while logins.is_waiting(organization_id, number) {
        if is_visible(app, organization_id) {
            let key = key.clone();
            let token = spawn_blocking(move || {
                Clipboard::new()
                    .ok()?
                    .get_text()
                    .ok()
                    .and_then(|text| key.decrypt(&text))
            });
            if let Ok(Some(token)) = token.await {
                return Some(token);
            }
        }
        tokio::time::sleep(CHECK_INTERVAL).await;
    }
    None
}

/// The clipboard can hold anything, so the app only looks at it while the user
/// is at the login.
fn is_visible(app: &AppHandle, organization_id: OrganizationId) -> bool {
    app.state::<AppState>()
        .read(|state| state.active_organization_id() == Some(organization_id))
        && shell::window(app).is_some_and(|window| window.is_focused().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_ends_when_its_page_is_gone() {
        let logins = Logins::default();
        let id = OrganizationId::generate();
        let other_id = OrganizationId::generate();
        let number = logins.start(id);
        let other_number = logins.start(other_id);

        logins.stop(id);

        assert!(!logins.is_waiting(id, number));
        assert!(logins.is_waiting(other_id, other_number));
    }

    #[test]
    fn an_organization_waits_for_one_token_at_a_time() {
        let logins = Logins::default();
        let id = OrganizationId::generate();
        let first = logins.start(id);

        let second = logins.start(id);

        assert!(!logins.is_waiting(id, first));
        assert!(logins.is_waiting(id, second));
    }
}
