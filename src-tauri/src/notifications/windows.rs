use std::path::{Path, PathBuf};

use tauri::{AppHandle, async_runtime};
use tauri_winrt_notification::{IconCrop, Sound, Toast, ToastDismissalReason};
use tokio::sync::mpsc;

use super::{Appearance, NativeResult, Notification, Outcome};

pub(super) async fn show(
    app: &AppHandle,
    notification: Notification,
    picture: Option<&Path>,
    appearance: Appearance,
    closed: impl Future<Output = ()> + Send,
) -> NativeResult {
    let (clicked, mut outcomes) = mpsc::unbounded_channel();
    let dismissed = clicked.clone();
    let app_id = app.config().identifier.clone();
    let picture = picture.map(PathBuf::from);
    async_runtime::spawn_blocking(move || {
        // Windows shows nothing for an app that isn't installed.
        let toast = Toast::new(&app_id);
        let toast = match &picture {
            Some(picture) => toast.icon(picture, IconCrop::Square, ""),
            None => toast,
        };
        toast
            .title(&notification.title)
            .text1(&notification.body)
            .sound(appearance.has_sound.then_some(Sound::Default))
            .on_activated(move |_| {
                let _ = clicked.send(Outcome::Clicked {
                    activation_token: None,
                });
                Ok(())
            })
            .on_dismissed(move |reason| {
                // It goes on to the notification center, where the user can
                // still click it.
                if reason != Some(ToastDismissalReason::TimedOut) {
                    let _ = dismissed.send(Outcome::Closed);
                }
                Ok(())
            })
            .show()
    })
    .await??;
    tokio::select! {
        outcome = outcomes.recv() => Ok(outcome.unwrap_or(Outcome::Closed)),
        // The library can't close a notification.
        () = closed => Ok(Outcome::Closed),
    }
}
