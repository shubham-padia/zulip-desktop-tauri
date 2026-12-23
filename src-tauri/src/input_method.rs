//! Typing with an input method, such as those for Japanese and Chinese.

use tauri::Webview;
use webkit2gtk::{InputMethodContextExt, WebViewExt};

/// Shows the text where it is typed, before the user confirms it. wry turns this
/// off for every web view.
pub(crate) fn show_unconfirmed_text(webview: &Webview) -> tauri::Result<()> {
    webview.with_webview(|webview| {
        if let Some(context) = webview.inner().input_method_context() {
            context.set_enable_preedit(true);
        }
    })
}
