//! Typing with an input method, such as those for Japanese and Chinese.

use gtk::{glib::Propagation, prelude::WidgetExt};
use tauri::Webview;
use webkit2gtk::{InputMethodContextExt, WebViewExt};

/// Shows the text where it is typed, before the user confirms it. wry turns this
/// off for every web view.
pub(crate) fn show_unconfirmed_text(webview: &Webview) -> tauri::Result<()> {
    webview.with_webview(|webview| {
        let webview = webview.inner();
        if let Some(context) = webview.input_method_context() {
            context.set_enable_preedit(true);
        }
        // Without the focus, WebKitGTK confirms the text, and then the input method
        // does it once more. If the input method hears of it first, nothing is left
        // for WebKitGTK to confirm.
        webview.connect_focus_out_event(|webview, _| {
            if let Some(context) = webview.input_method_context() {
                context.notify_focus_out();
            }
            Propagation::Proceed
        });
    })
}
