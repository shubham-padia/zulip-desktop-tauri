use std::{cell::Cell, path::Path, time::Duration};

use block2::RcBlock;
use mac_usernotifications::{
    Notification as NativeNotification, close_delivered, get_notification_settings,
};
use objc2::runtime::Bool;
use objc2_user_notifications::{UNAuthorizationOptions, UNUserNotificationCenter};
use tauri::AppHandle;
use tokio::sync::oneshot;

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
    // macOS ends an app that has no bundle, such as a development copy, if it
    // asks for permission. This gives an error first.
    get_notification_settings().await?;
    if !ask_for_permission().await {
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

/// Returns whether the user allows notifications. macOS asks them only the first
/// time.
///
/// `request_auth` of the library leaves out the badge. After that, macOS doesn't
/// show the unread count on the icon in the Dock either.
fn ask_for_permission() -> impl Future<Output = bool> {
    let (sender, answer) = oneshot::channel();
    let sender = Cell::new(Some(sender));
    UNUserNotificationCenter::currentNotificationCenter()
        .requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert
                | UNAuthorizationOptions::Badge
                | UNAuthorizationOptions::Sound,
            &RcBlock::new(move |is_allowed: Bool, _| {
                if let Some(sender) = sender.take() {
                    // The app may be about to quit.
                    let _ = sender.send(is_allowed.as_bool());
                }
            }),
        );
    async { answer.await.unwrap_or_default() }
}
