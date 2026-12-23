//! Shows notifications of the system, and tells what the user did with them.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod picture;
#[cfg(windows)]
mod windows;

use std::{collections::HashMap, error::Error, pin::pin, sync::Mutex, time::Instant};

#[cfg(target_os = "linux")]
use linux as native;
#[cfg(target_os = "macos")]
use macos as native;
pub(crate) use picture::{PagePicture, PictureSource};
use tauri::{AppHandle, Manager, async_runtime};
use tokio::sync::oneshot;
#[cfg(windows)]
use windows as native;
use zulip_desktop_core::{OrganizationId, RateLimit, Settings};

use crate::{
    app_state::{self, AppState, lock},
    bridge::{PageConnections, PageMessage},
    shell, temporary,
};

#[derive(Debug)]
pub(crate) struct Notification {
    pub(crate) title: String,
    pub(crate) body: String,
    pub(crate) topic: Topic,
    pub(crate) picture: Option<PictureSource>,
}

/// What a notification is about.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Topic {
    /// The web app plays its own sound for a message, so the system must not add
    /// one.
    Message,
    /// The app found a new version by itself.
    Update,
    /// The user asked for the file, so they always hear of it.
    Download,
}

impl Topic {
    /// How to show the notification, or `None` if the user doesn't want it.
    const fn appearance(self, settings: &Settings) -> Option<Appearance> {
        match self {
            Self::Message | Self::Update if !settings.may_notify() => None,
            Self::Message | Self::Update => Some(Appearance { has_sound: false }),
            Self::Download => Some(Appearance {
                has_sound: !settings.is_muted(),
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Appearance {
    has_sound: bool,
}

#[derive(Debug)]
pub(crate) enum Outcome {
    Clicked {
        /// See `shell::raise`.
        activation_token: Option<String>,
    },
    Closed,
}

type NativeResult = Result<Outcome, Box<dyn Error + Send + Sync>>;

/// Shows a notification, unless the user doesn't want it, and waits for its end.
/// Closes it when `closed` is done.
pub(crate) async fn show(
    app: &AppHandle,
    mut notification: Notification,
    closed: impl Future<Output = ()> + Send,
) -> Outcome {
    let settings = app.state::<AppState>().settings();
    let Some(appearance) = notification.topic.appearance(&settings) else {
        return Outcome::Closed;
    };
    let mut closed = pin!(closed);
    let picture = match notification.picture.take() {
        Some(source) => tokio::select! {
            picture = source.load(app) => picture,
            () = &mut closed => return Outcome::Closed,
        },
        None => None,
    };
    // The system can read the file until the notification is gone.
    let picture = picture.and_then(|picture| {
        temporary::folder(app, "notifications")
            .and_then(|folder| Ok(picture.save(&folder)?))
            .inspect_err(|error| log::warn!("Could not save a picture: {error}"))
            .ok()
    });
    native::show(app, notification, picture.as_deref(), appearance, closed)
        .await
        .unwrap_or_else(|error| {
            log::warn!("Could not show a notification: {error}");
            Outcome::Closed
        })
}

/// More than this from one organization closes the oldest. The system can keep
/// notifications until the user looks at them.
const MOST_PER_ORGANIZATION: usize = 50;

/// How many notifications a page can show in a while. It could ask for them faster
/// than the system shows them.
const MAXIMUM_NEW: usize = 60;
const LIMIT_SECONDS: u64 = 10;

/// The notifications from pages that the user can still see, by the number
/// that the page gave them.
#[derive(Default)]
pub(crate) struct PageNotifications(Mutex<OpenNotifications>);

#[derive(Default)]
struct OpenNotifications {
    limit: RateLimit<MAXIMUM_NEW, LIMIT_SECONDS>,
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
    fn allows(&self, organization_id: OrganizationId, now: Instant) -> bool {
        lock(&self.0).limit.allows(organization_id, now)
    }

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
    let notifications = app.state::<PageNotifications>();
    if !notifications.allows(organization_id, Instant::now()) {
        // To the page, this is like one that the user has closed at once.
        app.state::<PageConnections>().send(
            app,
            organization_id,
            PageMessage::NotificationClosed { number },
        );
        return;
    }
    let (age, closed) = notifications.open(organization_id, number);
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
            Outcome::Clicked { activation_token } => {
                show_organization(&app, organization_id, activation_token.as_deref());
                PageMessage::NotificationClicked { number }
            }
            Outcome::Closed => PageMessage::NotificationClosed { number },
        };
        app.state::<PageConnections>()
            .send(&app, organization_id, message);
    });
}

fn show_organization(
    app: &AppHandle,
    organization_id: OrganizationId,
    activation_token: Option<&str>,
) {
    // This fails if the user has removed the organization since.
    let activated = app_state::change(app, |state| state.activate_organization(organization_id));
    if let Err(error) = activated {
        log::warn!("Could not open the organization of a notification: {error}");
    }
    shell::raise(app, activation_token);
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use oneshot::error::TryRecvError;

    use super::*;

    #[test]
    fn a_download_is_always_announced() {
        let sound = |topic: Topic, settings: Settings| {
            topic
                .appearance(&settings)
                .map(|appearance| appearance.has_sound)
        };
        let hidden = || Settings {
            show_notifications: false,
            ..Settings::default()
        };
        let muted = || Settings {
            mute_sounds: true,
            ..Settings::default()
        };
        let undisturbed = || Settings {
            do_not_disturb: true,
            ..Settings::default()
        };

        for topic in [Topic::Message, Topic::Update] {
            assert_eq!(sound(topic, Settings::default()), Some(false));
            assert_eq!(sound(topic, hidden()), None);
            assert_eq!(sound(topic, undisturbed()), None);
        }

        assert_eq!(sound(Topic::Download, hidden()), Some(true));
        assert_eq!(sound(Topic::Download, muted()), Some(false));
        assert_eq!(sound(Topic::Download, undisturbed()), Some(false));
    }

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

    #[test]
    fn a_page_can_only_show_so_many_at_once() {
        let notifications = PageNotifications::default();
        let id = OrganizationId::generate();
        let now = Instant::now();

        assert!((0..60).all(|_| notifications.allows(id, now)));
        assert!(!notifications.allows(id, now));
        assert!(notifications.allows(OrganizationId::generate(), now));
        assert!(notifications.allows(id, now + Duration::from_secs(10)));
    }
}
