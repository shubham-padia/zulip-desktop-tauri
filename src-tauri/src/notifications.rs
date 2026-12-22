//! Shows notifications of the system, and tells what the user did with them.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::{collections::HashMap, error::Error, sync::Mutex};

#[cfg(target_os = "linux")]
use linux as native;
#[cfg(target_os = "macos")]
use macos as native;
use tauri::{AppHandle, Manager, async_runtime};
use tokio::sync::oneshot;
#[cfg(windows)]
use windows as native;
use zulip_desktop_core::OrganizationId;

use crate::{
    app_state::{self, AppState, lock},
    bridge::{PageConnections, PageMessage},
    shell,
};

#[derive(Debug)]
pub(crate) struct Notification {
    pub(crate) title: String,
    pub(crate) body: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Outcome {
    Clicked,
    Closed,
}

type NativeResult = Result<Outcome, Box<dyn Error + Send + Sync>>;

/// Shows a notification, unless the user turned them off, and waits for its
/// end. Closes it when `closed` is done.
///
/// It never makes a sound. The web app plays its own.
pub(crate) async fn show(
    app: &AppHandle,
    notification: Notification,
    closed: impl Future<Output = ()> + Send,
) -> Outcome {
    let may_notify = app
        .state::<AppState>()
        .read(|state| state.settings().settings.may_notify());
    if !may_notify {
        return Outcome::Closed;
    }
    native::show(app, notification, closed)
        .await
        .unwrap_or_else(|error| {
            log::warn!("Could not show a notification: {error}");
            Outcome::Closed
        })
}

/// More than this from one organization closes the oldest. The system can keep
/// notifications until the user looks at them.
const MOST_PER_ORGANIZATION: usize = 50;

/// The notifications from pages that the user can still see, by the number
/// that the page gave them.
#[derive(Default)]
pub(crate) struct PageNotifications(Mutex<OpenNotifications>);

#[derive(Default)]
struct OpenNotifications {
    last_age: u64,
    notifications: HashMap<(OrganizationId, u32), OpenNotification>,
}

struct OpenNotification {
    /// Later ones have a higher value. A page can use a number again, so this
    /// also tells them apart.
    age: u64,
    /// Dropping this closes the notification.
    _sender: oneshot::Sender<()>,
}

impl PageNotifications {
    /// Returns what identifies the notification, and what ends when it has to
    /// close.
    fn open(&self, organization_id: OrganizationId, number: u32) -> (u64, oneshot::Receiver<()>) {
        let (sender, closed) = oneshot::channel();
        let mut open = lock(&self.0);
        open.last_age += 1;
        let age = open.last_age;
        let notification = OpenNotification {
            age,
            _sender: sender,
        };
        open.notifications
            .insert((organization_id, number), notification);

        let of_organization = || {
            open.notifications
                .iter()
                .filter(|((id, _), _)| *id == organization_id)
        };
        if of_organization().count() > MOST_PER_ORGANIZATION
            && let Some(oldest) = of_organization()
                .min_by_key(|(_, notification)| notification.age)
                .map(|(key, _)| *key)
        {
            open.notifications.remove(&oldest);
        }
        (age, closed)
    }

    /// Notes that a notification is gone. Returns whether the page has used its
    /// number for another one since.
    fn ended(&self, organization_id: OrganizationId, number: u32, age: u64) -> bool {
        let mut open = lock(&self.0);
        let key = (organization_id, number);
        let is_replaced = open
            .notifications
            .get(&key)
            .is_some_and(|notification| notification.age != age);
        if !is_replaced {
            open.notifications.remove(&key);
        }
        is_replaced
    }

    pub(crate) fn close(&self, organization_id: OrganizationId, number: u32) {
        lock(&self.0)
            .notifications
            .remove(&(organization_id, number));
    }

    pub(crate) fn close_all(&self, organization_id: OrganizationId) {
        lock(&self.0)
            .notifications
            .retain(|(id, _), _| *id != organization_id);
    }
}

/// Shows a notification from the page of an organization. A click on it opens
/// that organization, and then the page goes to the message.
pub(crate) fn show_from_page(
    app: &AppHandle,
    organization_id: OrganizationId,
    number: u32,
    notification: Notification,
) {
    let (age, closed) = app
        .state::<PageNotifications>()
        .open(organization_id, number);
    let app = app.clone();
    async_runtime::spawn(async move {
        let closed = async {
            let _ = closed.await;
        };
        let outcome = show(&app, notification, closed).await;
        let is_replaced = app
            .state::<PageNotifications>()
            .ended(organization_id, number, age);
        if is_replaced {
            return;
        }
        let message = match outcome {
            Outcome::Clicked => {
                show_organization(&app, organization_id);
                PageMessage::NotificationClicked { number }
            }
            Outcome::Closed => PageMessage::NotificationClosed { number },
        };
        app.state::<PageConnections>()
            .send(&app, organization_id, message);
    });
}

fn show_organization(app: &AppHandle, organization_id: OrganizationId) {
    // This fails if the user has removed the organization since.
    let activated = app_state::change(app, |state| state.activate_organization(organization_id));
    if let Err(error) = activated {
        log::warn!("Could not open the organization of a notification: {error}");
    }
    if let Err(error) = shell::show(app) {
        log::error!("Could not show the window: {error}");
    }
}

#[cfg(test)]
mod tests {
    use oneshot::error::TryRecvError;

    use super::*;

    fn is_closed(closed: &mut oneshot::Receiver<()>) -> bool {
        closed.try_recv() == Err(TryRecvError::Closed)
    }

    #[test]
    fn a_page_can_use_a_number_again() {
        let notifications = PageNotifications::default();
        let id = OrganizationId::generate();
        let (first_age, mut first) = notifications.open(id, 1);
        let (second_age, mut second) = notifications.open(id, 1);
        assert!(is_closed(&mut first));

        assert!(notifications.ended(id, 1, first_age));
        assert!(!is_closed(&mut second));

        assert!(!notifications.ended(id, 1, second_age));
        assert!(is_closed(&mut second));
    }

    #[test]
    fn too_many_notifications_close_the_oldest() {
        let notifications = PageNotifications::default();
        let id = OrganizationId::generate();
        let (_, mut of_other_organization) = notifications.open(OrganizationId::generate(), 0);
        let mut open: Vec<_> = (0..=50)
            .map(|number| notifications.open(id, number).1)
            .collect();

        assert!(is_closed(&mut open[0]));
        assert!(!open[1..].iter_mut().any(is_closed));
        assert!(!is_closed(&mut of_other_organization));
    }
}
