use std::time::Duration;

use mac_usernotifications::{Notification as NativeNotification, close_delivered, request_auth};
use tauri::AppHandle;

use super::{NativeResult, Notification, Outcome};

/// macOS doesn't tell when the user dismisses a notification. Without a limit,
/// the library would ask for it twice a second, for each notification.
const LIFETIME: Duration = Duration::from_hours(24);

pub(super) async fn show(
    _: &AppHandle,
    notification: Notification,
    closed: impl Future<Output = ()> + Send,
) -> NativeResult {
    // macOS asks the user only the first time.
    if !request_auth().await? {
        return Ok(Outcome::Closed);
    }
    let handle = NativeNotification::new()
        .title(notification.title)
        .message(notification.body)
        .timeout(LIFETIME)
        .send()
        .await?;
    let id = handle.notification_id().to_owned();
    tokio::select! {
        response = handle.response() => Ok(if response?.is_default_action() {
            Outcome::Clicked
        } else {
            Outcome::Closed
        }),
        () = closed => {
            close_delivered(&id).await;
            Ok(Outcome::Closed)
        }
    }
}
