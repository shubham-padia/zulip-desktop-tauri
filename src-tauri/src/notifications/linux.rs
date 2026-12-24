use std::{collections::HashMap, path::Path, pin::pin, time::Duration};

use futures_util::{StreamExt, stream};
use tauri::AppHandle;
use tokio::sync::Mutex;
use zbus::{Connection, connection, proxy, zvariant::Value};

use super::{Appearance, NativeResult, Notification, Outcome};
use crate::i18n::tr;

/// The action of a click on the notification itself.
const CLICK: &str = "default";

/// Some desktops stop answering after many notifications.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);

/// The part of the desktop that shows notifications. See the Desktop
/// Notifications Specification of freedesktop.org.
#[proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications",
    gen_blocking = false
)]
trait Notifications {
    fn get_capabilities(&self) -> zbus::Result<Vec<String>>;

    #[expect(clippy::too_many_arguments, reason = "the specification has them")]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: &[&str],
        hints: HashMap<&str, Value<'_>>,
        expire_timeout: i32,
    ) -> zbus::Result<u32>;

    fn close_notification(&self, id: u32) -> zbus::Result<()>;
}

pub(super) async fn show(
    app: &AppHandle,
    notification: Notification,
    picture: Option<&Path>,
    appearance: Appearance,
    closed: impl Future<Output = ()> + Send,
) -> NativeResult {
    static CONNECTION: Mutex<Option<Connection>> = Mutex::const_new(None);

    let connection = shared_connection(&CONNECTION, connect).await?;
    let desktop = NotificationsProxy::new(&connection).await?;
    let capabilities = desktop.get_capabilities().await?;
    // D-Bus closes the connection of an app that sends a zero character.
    let [title, body] = [notification.title, notification.body].map(|text| text.replace('\0', ""));
    // Some desktops read the text as HTML. A message must not be able to add
    // a link or an image.
    let body = if capabilities.iter().any(|name| name == "body-markup") {
        escape(&body)
    } else {
        body
    };
    let sound = if appearance.has_sound {
        // The name is from the freedesktop.org sound theme.
        ("sound-name", Value::from("complete-download"))
    } else {
        ("suppress-sound", Value::from(true))
    };
    let app_name = &app.package_info().name;
    let mut hints = HashMap::from([
        // The packages name the app's desktop file after the app.
        ("desktop-entry", Value::from(app_name)),
        sound,
    ]);
    let picture = picture.map(|picture| picture.display().to_string());
    if let Some(picture) = &picture {
        hints.insert("image-path", Value::from(picture));
    }
    // Xfce shows the action as a button, so it needs a name.
    let click_name = tr("Open");
    let actions = [CLICK, &click_name];
    let mut signals = desktop.inner().receive_all_signals().await?;
    let mut owners = desktop.inner().receive_owner_changed().await?;
    let mut id = pin!(desktop.notify(app_name, 0, "", &title, &body, &actions, hints, -1));
    // Some can come before the answer. The connection waits until each stream
    // took a signal, so the answer would never come after many.
    let mut early_signals = Vec::new();
    let id = loop {
        tokio::select! {
            id = &mut id => break id?,
            Some(signal) = signals.next() => early_signals.push(signal),
        }
    };
    let mut signals = stream::iter(early_signals).chain(signals);

    let mut activation_token = None;
    let outcome = async move {
        while let Some(signal) = signals.next().await {
            match Event::parse(&signal, id) {
                Some(Event::Token(token)) => activation_token = Some(token),
                Some(Event::Clicked) => return Outcome::Clicked { activation_token },
                Some(Event::Closed) => break,
                None => {}
            }
        }
        Outcome::Closed
    };
    tokio::select! {
        biased;
        // The program that showed the notification has ended. The next one can
        // use the same number for another notification.
        _ = owners.next() => Ok(Outcome::Closed),
        outcome = outcome => Ok(outcome),
        () = closed => {
            desktop.close_notification(id).await?;
            Ok(Outcome::Closed)
        }
    }
}

/// Returns the connection that all notifications share. Each connection needs
/// open files and a thread, and a page could show enough notifications to use
/// them all up.
async fn shared_connection(
    shared: &Mutex<Option<Connection>>,
    connect: impl AsyncFnOnce() -> zbus::Result<Connection>,
) -> zbus::Result<Connection> {
    let mut shared = shared.lock().await;
    if let Some(connection) = &*shared
        && !connection.is_closed()
    {
        return Ok(connection.clone());
    }
    let connection = connect().await?;
    *shared = Some(connection.clone());
    Ok(connection)
}

async fn connect() -> zbus::Result<Connection> {
    connection::Builder::session()?
        .method_timeout(ANSWER_TIMEOUT)
        .build()
        .await
}

/// What can happen to a notification.
#[cfg_attr(test, derive(Debug, Eq, PartialEq))]
enum Event {
    /// This comes before `Clicked`, from desktops that have it.
    Token(String),
    Clicked,
    Closed,
}

impl Event {
    /// Returns `None` for a signal about anything but the notification `id`.
    fn parse(signal: &zbus::Message, id: u32) -> Option<Self> {
        let header = signal.header();
        let body = signal.body();
        let (event_id, event) = match header.member()?.as_str() {
            "ActivationToken" => {
                let (event_id, token): (u32, _) = body.deserialize().ok()?;
                (event_id, Self::Token(token))
            }
            "ActionInvoked" => {
                let (event_id, action): (u32, &str) = body.deserialize().ok()?;
                if action != CLICK {
                    return None;
                }
                (event_id, Self::Clicked)
            }
            "NotificationClosed" => {
                let (event_id, _reason): (u32, u32) = body.deserialize().ok()?;
                (event_id, Self::Closed)
            }
            _ => return None,
        };
        (event_id == id).then_some(event)
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixStream;

    use zbus::Guid;

    use super::*;

    /// Returns both ends of a new connection.
    async fn connect_pair() -> (Connection, Connection) {
        let (app, desktop) = UnixStream::pair().unwrap();
        let app = connection::Builder::async_io_unix_stream(app).p2p();
        let desktop = connection::Builder::async_io_unix_stream(desktop)
            .server(Guid::generate())
            .unwrap()
            .p2p();
        tokio::try_join!(app.build(), desktop.build()).unwrap()
    }

    #[tokio::test]
    async fn a_closed_connection_is_replaced() {
        let shared = Mutex::new(None);
        let (first, desktop) = connect_pair().await;
        let _ = shared_connection(&shared, async || Ok(first.clone()))
            .await
            .unwrap();
        desktop.close().await.unwrap();
        first.closed().await;

        let (second, _desktop) = connect_pair().await;
        let connection = shared_connection(&shared, async || Ok(second))
            .await
            .unwrap();
        assert!(!connection.is_closed());
    }

    #[test]
    fn only_a_click_on_this_notification_counts() {
        let parse = |member: &str, body: (u32, &str)| {
            let message = zbus::Message::signal("/", "org.freedesktop.Notifications", member)
                .and_then(|signal| signal.build(&body))
                .unwrap();
            Event::parse(&message, 1)
        };
        assert_eq!(parse("ActionInvoked", (1, CLICK)), Some(Event::Clicked));
        assert_eq!(parse("ActionInvoked", (2, CLICK)), None);
        assert_eq!(parse("ActionInvoked", (1, "other")), None);
        let token = Event::Token("token".to_owned());
        assert_eq!(parse("ActivationToken", (1, "token")), Some(token));
        assert_eq!(parse("ActivationToken", (2, "token")), None);
    }

    #[test]
    fn a_message_cannot_add_markup() {
        assert_eq!(escape("a < b & <img>"), "a &lt; b &amp; &lt;img&gt;");
    }
}
