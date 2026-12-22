use notify_rust::{Hint, Notification as NativeNotification, NotificationResponse};
use tauri::{AppHandle, async_runtime};

use super::{NativeResult, Notification, Outcome};

pub(super) async fn show(
    app: &AppHandle,
    notification: Notification,
    closed: impl Future<Output = ()> + Send,
) -> NativeResult {
    let capabilities = async_runtime::spawn_blocking(notify_rust::get_capabilities).await??;
    // Some desktops read the text as HTML. A message must not be able to add
    // a link or an image.
    let body = if capabilities.iter().any(|name| name == "body-markup") {
        escape(&notification.body)
    } else {
        notification.body
    };
    let handle = NativeNotification::new()
        .appname(&app.package_info().name)
        .summary(&notification.title)
        .body(&body)
        // The action of a click on the notification itself.
        .action("default", "")
        .hint(Hint::DesktopEntry(app.config().identifier.clone()))
        .hint(Hint::SuppressSound(true))
        .show_async()
        .await?;

    let mut outcome = Outcome::Closed;
    let response = handle.wait_for_action_async(|response: &NotificationResponse| {
        if matches!(response, NotificationResponse::Default) {
            outcome = Outcome::Clicked;
        }
    });
    tokio::select! {
        () = response => {}
        () = closed => handle.close_async().await,
    }
    Ok(outcome)
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_cannot_add_markup() {
        assert_eq!(escape("a < b & <img>"), "a &lt; b &amp; &lt;img&gt;");
    }
}
