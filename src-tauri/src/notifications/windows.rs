use tauri::{AppHandle, async_runtime};
use tauri_winrt_notification::{Toast, ToastDismissalReason};
use tokio::sync::mpsc;

use super::{NativeResult, Notification, Outcome};

pub(super) async fn show(
    app: &AppHandle,
    notification: Notification,
    closed: impl Future<Output = ()> + Send,
) -> NativeResult {
    let (clicked, mut outcomes) = mpsc::unbounded_channel();
    let dismissed = clicked.clone();
    let app_id = app.config().identifier.clone();
    async_runtime::spawn_blocking(move || {
        // Windows shows nothing for an app that isn't installed.
        Toast::new(&app_id)
            .title(&notification.title)
            .text1(&notification.body)
            .sound(None)
            .on_activated(move |_| {
                let _ = clicked.send(Outcome::Clicked);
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
