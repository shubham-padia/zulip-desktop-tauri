use std::{path::Path, time::Duration};

use mac_usernotifications::{Notification as NativeNotification, close_delivered, request_auth};
use tauri::AppHandle;

use super::{Appearance, NativeResult, Notification, Outcome};

/// macOS doesn't tell when the user dismisses a notification. Without a limit,
/// the library would ask for it twice a second, for each notification.
const LIFETIME: Duration = Duration::from_hours(24);

pub(super) async fn show(
    _: &AppHandle,
    notification: Notification,
    picture: Option<&Path>,
    appearance: Appearance,
    closed: impl Future<Output = ()> + Send,
) -> NativeResult {
    // macOS asks the user only the first time.
    if !request_auth().await? {
        return Ok(Outcome::Closed);
    }
    let mut native = NativeNotification::new()
        .title(notification.title)
        .message(notification.body)
        .timeout(LIFETIME);
    if appearance.has_sound {
        native = native.default_sound();
    }
    if let Some(picture) = picture {
        native = native.image_path(picture.display());
    }
    let handle = native.send().await?;
    let id = handle.notification_id().to_owned();
    tokio::select! {
        response = handle.response() => Ok(if response?.is_default_action() {
            Outcome::Clicked { activation_token: None }
        } else {
            Outcome::Closed
        }),
        () = closed => {
            close_delivered(&id).await;
            Ok(Outcome::Closed)
        }
    }
}
