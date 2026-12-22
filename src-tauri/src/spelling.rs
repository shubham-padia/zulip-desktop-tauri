//! Checking the spelling of what the user writes.
//!
//! The web views do this themselves, in the languages of the system.

use tauri::{AppHandle, Manager, Webview};

use crate::{
    app_state::{AppState, Shown},
    pages,
};

/// Whether the pages check spelling now.
#[derive(Default)]
pub(crate) struct Spelling(Shown<bool>);

fn is_on(app: &AppHandle) -> bool {
    app.state::<AppState>()
        .read(|state| state.settings().settings.check_spelling)
}

/// Follows the setting in every page.
pub(crate) fn update(app: &AppHandle) -> tauri::Result<()> {
    app.state::<Spelling>().0.update(is_on(app), |_| {
        #[cfg(target_os = "linux")]
        pages::for_each(app, choose_languages);
        pages::for_each(app, apply);
        Ok(())
    })
}

/// Follows the setting in a page that was just loaded.
pub(crate) fn apply(webview: &Webview) -> tauri::Result<()> {
    let is_on = is_on(webview.app_handle());
    webview.eval(format!("document.documentElement.spellcheck = {is_on}"))
}

/// Turns on the system's own switch, which is off for a new app. The user can
/// change it in the context menu of a text.
#[cfg(target_os = "macos")]
pub(crate) fn turn_on_in_system() {
    use objc2_foundation::{NSUserDefaults, ns_string};

    let name = ns_string!("WebContinuousSpellCheckingEnabled");
    let defaults = NSUserDefaults::standardUserDefaults();
    if defaults.objectForKey(name).is_none() {
        defaults.setBool_forKey(true, name);
    }
}

/// `WebKitGTK` checks nothing until it knows the languages.
#[cfg(target_os = "linux")]
pub(crate) fn choose_languages(webview: &Webview) -> tauri::Result<()> {
    use webkit2gtk::{WebContextExt, WebViewExt, glib};

    let is_on = is_on(webview.app_handle());
    webview.with_webview(move |webview| {
        let names = glib::language_names();
        // The others are the same languages with an encoding, and "C".
        let languages: Vec<&str> = names
            .iter()
            .map(glib::GString::as_str)
            .filter(|name| *name != "C" && !name.contains(['.', '@']))
            .collect();
        let Some(context) = webview.inner().context() else {
            return;
        };
        if is_on && !languages.is_empty() {
            context.set_spell_checking_languages(&languages);
            context.set_spell_checking_enabled(true);
        } else {
            // Without languages, WebKitGTK would choose one by itself. This also
            // stops it in a text field that has its own `spellcheck` attribute.
            context.set_spell_checking_enabled(false);
        }
    })
}
