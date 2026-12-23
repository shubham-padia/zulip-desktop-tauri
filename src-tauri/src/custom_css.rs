//! Changes how the pages of organizations look, with a CSS file of the user.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use serde_json::json;
use tauri::{AppHandle, Manager, Webview, async_runtime};
use tauri_plugin_dialog::{FileDialogBuilder, MessageDialogKind};
use zulip_desktop_core::StateError;

use crate::{
    app_state::{self, AppState, Shown},
    dialogs,
    i18n::{tr, tr_with},
    pages, shell, unsaved,
};

/// The page's rules about styles don't apply to a style sheet that a script
/// makes. This changes the same one again, so that the page doesn't have to
/// load again.
const SCRIPT: &str = r#"((css) => {
    const key = Symbol.for("zulip-desktop custom CSS");
    if (document[key] === undefined) {
        document[key] = new CSSStyleSheet();
        document.adoptedStyleSheets = [...document.adoptedStyleSheets, document[key]];
    }
    document[key].replaceSync(css);
})"#;

#[derive(Default)]
pub(crate) struct CustomCss {
    /// The file that the pages use now.
    shown: Shown<Option<PathBuf>>,
    /// Whether a page didn't find the file, and the user doesn't know yet.
    is_gone: AtomicBool,
}

fn file(app: &AppHandle) -> Option<PathBuf> {
    app.state::<AppState>().settings().custom_css_file
}

/// Follows the setting in every page.
pub(crate) fn update(app: &AppHandle) -> tauri::Result<()> {
    app.state::<CustomCss>().shown.update(file(app), |_| {
        apply_to_all(app);
        Ok(())
    })
}

fn apply_to_all(app: &AppHandle) {
    pages::for_each(app, |webview| {
        apply(webview);
        Ok(())
    });
}

/// Follows the setting in a page that was just loaded.
pub(crate) fn apply(webview: &Webview) {
    let webview = webview.clone();
    // The file can be on a slow disk.
    async_runtime::spawn_blocking(move || {
        let app = webview.app_handle();
        let result = read(file(app).as_deref()).and_then(|css| {
            webview
                .eval(format!("{SCRIPT}({})", json!(css)))
                .map_err(io::Error::other)
        });
        let Err(error) = result else { return };
        log::error!("Could not use the custom CSS: {error}");
        if error.kind() == io::ErrorKind::NotFound {
            app.state::<CustomCss>()
                .is_gone
                .store(true, Ordering::Relaxed);
            if shell::has_focus(app) {
                window_focused(app);
            }
        }
    });
}

/// Looks again for a file that was gone, now that the user can read a dialog.
/// Until then the setting stays, because the file can be on a disk that takes
/// a while to connect, and the app can quit before it tells the user.
pub(crate) fn window_focused(app: &AppHandle) {
    let custom_css = app.state::<CustomCss>();
    if !custom_css.is_gone.swap(false, Ordering::Relaxed) {
        return;
    }
    let Some(file) = file(app) else { return };
    let app = app.clone();
    async_runtime::spawn_blocking(move || {
        if matches!(fs::metadata(&file), Err(error) if error.kind() == io::ErrorKind::NotFound) {
            stop_using(&app, &file);
        } else {
            apply_to_all(&app);
        }
    });
}

/// Tells the user too, because nothing else would explain why the
/// organizations look different.
fn stop_using(app: &AppHandle, file: &Path) {
    match app_state::change(app, |state| state.forget_custom_css_file(file)) {
        Ok(true) => {}
        Ok(false) => return,
        Err(error) => return log::error!("Could not stop using the custom CSS: {error}"),
    }
    let title = tr("Custom CSS file not found.");
    let text = tr_with(
        "Zulip stopped using {path}.",
        &[("path", &file.to_string_lossy())],
    );
    dialogs::message(app, title, text)
        .kind(if cfg!(target_os = "macos") {
            // macOS shows its warning sign only for errors.
            MessageDialogKind::Error
        } else {
            MessageDialogKind::Warning
        })
        .show(|_| {});
}

fn read(file: Option<&Path>) -> io::Result<String> {
    // A user who removes the setting gets the look of the page back.
    file.map_or_else(|| Ok(String::new()), |file| Ok(decode(&fs::read(file)?)))
}

/// Reads CSS like a browser, except that it is always UTF-8. The mark that some
/// editors put at the start would break the first rule, and an old encoding
/// only matters for a few characters.
fn decode(css: &[u8]) -> String {
    let css = css.strip_prefix(b"\xef\xbb\xbf").unwrap_or(css);
    String::from_utf8_lossy(css).into_owned()
}

/// Whether there is a setting, and its file can't be read.
pub(crate) fn is_missing(app: &AppHandle) -> bool {
    read(file(app).as_deref()).is_err()
}

/// Asks for another file. Nothing changes if the user cancels.
pub(crate) async fn choose_file(app: &AppHandle) -> Result<(), StateError> {
    let answer = dialogs::choose_path(
        app,
        |dialog| dialog.add_filter("CSS", &["css"]),
        FileDialogBuilder::pick_file,
    );
    let Some(file) = answer.await else {
        return Ok(());
    };
    unsaved::attempt(app, move |app| {
        // The user can choose the same file again after changing it.
        app.state::<CustomCss>().shown.forget();
        app_state::change(app, |state| {
            state.change_setting("custom_css_file", json!(file))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_from_any_editor_works() {
        for css in [&b"a { color: red }"[..], b"\xef\xbb\xbfa { color: red }"] {
            assert_eq!(decode(css), "a { color: red }");
        }
        assert_eq!(decode(b"/* caf\xe9 */ a {}"), "/* caf\u{fffd} */ a {}");
    }
}
