use std::{error::Error, path::Path};

use notify_rust::{Hint, Notification as NativeNotification, NotificationResponse};
use tauri::{AppHandle, async_runtime};
use tokio::sync::Mutex;

use super::{Appearance, NativeResult, Notification, Outcome};
use crate::i18n::tr;

pub(super) async fn show(
    app: &AppHandle,
    notification: Notification,
    picture: Option<&Path>,
    appearance: Appearance,
    closed: impl Future<Output = ()> + Send,
) -> NativeResult {
    let capabilities = capabilities().await?;
    // Some desktops read the text as HTML. A message must not be able to add
    // a link or an image.
    let body = if capabilities.iter().any(|name| name == "body-markup") {
        escape(&notification.body)
    } else {
        notification.body
    };
    let sound = if appearance.has_sound {
        // The name is from the freedesktop.org sound theme.
        Hint::SoundName("complete-download".to_owned())
    } else {
        Hint::SuppressSound(true)
    };
    let mut native = NativeNotification::new();
    native
        .appname(&app.package_info().name)
        .summary(&notification.title)
        .body(&body)
        // The action of a click on the notification itself. Xfce shows it as a
        // button, so it needs a name.
        .action("default", &tr("Open"))
        .hint(Hint::DesktopEntry(app.config().identifier.clone()))
        .hint(sound);
    if let Some(picture) = picture {
        native.hint(Hint::ImagePath(picture.display().to_string()));
    }
    let handle = native.show_async().await?;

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

/// What the notifications of this desktop can show.
async fn capabilities() -> Result<Vec<String>, Box<dyn Error + Send + Sync>> {
    /// Each thread that asks keeps some files open for a while. Many at once
    /// could take all that the app may open, and WebKitGTK would end the app.
    static TURN: Mutex<()> = Mutex::const_new(());

    let _turn = TURN.lock().await;
    Ok(async_runtime::spawn_blocking(notify_rust::get_capabilities).await??)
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
