//! Checking the spelling of what the user writes.
//!
//! The web views do this themselves. On macOS and Windows, the languages are in
//! the system's settings.

use serde::Serialize;
use tauri::{AppHandle, Manager, Webview};
use ts_rs::TS;

use crate::{
    app_state::{AppState, Shown},
    pages,
};

/// How the pages check spelling now.
#[derive(Default)]
pub(crate) struct Spelling(Shown<SpellingContent>);

#[derive(Debug, Default, PartialEq)]
struct SpellingContent {
    is_on: bool,
    languages: Option<Vec<String>>,
}

impl SpellingContent {
    fn new(app: &AppHandle) -> Self {
        app.state::<AppState>().read(|state| {
            let settings = state.settings().settings;
            Self {
                is_on: settings.check_spelling,
                languages: settings.spelling_languages,
            }
        })
    }
}

/// Follows the settings in every page.
pub(crate) fn update(app: &AppHandle) -> tauri::Result<()> {
    app.state::<Spelling>()
        .0
        .update(SpellingContent::new(app), |_| {
            #[cfg(target_os = "linux")]
            pages::for_each(app, choose_languages);
            pages::for_each(app, apply);
            Ok(())
        })
}

/// Follows the setting in a page that was just loaded.
pub(crate) fn apply(webview: &Webview) -> tauri::Result<()> {
    let is_on = SpellingContent::new(webview.app_handle()).is_on;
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
    use webkit2gtk::{WebContextExt, WebViewExt};

    let app = webview.app_handle();
    let default = default_languages(&dictionaries(app));
    let settings = app
        .state::<AppState>()
        .read(|state| state.settings().settings);
    webview.with_webview(move |webview| {
        let languages: Vec<String> = zulip_desktop_core::languages_to_check(&settings, default)
            .iter()
            // The names of dictionaries have an underscore.
            .map(|language| language.replace('-', "_"))
            .collect();
        let languages: Vec<&str> = languages.iter().map(String::as_str).collect();
        let Some(context) = webview.inner().context() else {
            return;
        };
        if languages.is_empty() {
            // Without languages, WebKitGTK would choose one by itself. This also
            // stops it in a text field that has its own `spellcheck` attribute.
            context.set_spell_checking_enabled(false);
        } else {
            context.set_spell_checking_languages(&languages);
            context.set_spell_checking_enabled(true);
        }
    })
}

#[cfg(target_os = "linux")]
fn default_languages(available: &[String]) -> Vec<String> {
    let names = webkit2gtk::glib::language_names();
    let names: Vec<&str> = names.iter().map(AsRef::as_ref).collect();
    zulip_desktop_core::default_spelling_languages(&names, available)
}

/// The languages that this computer has a dictionary for.
#[cfg(target_os = "linux")]
fn dictionaries(app: &AppHandle) -> Vec<String> {
    let mut folders: Vec<_> = webkit2gtk::glib::system_data_dirs()
        .iter()
        .flat_map(|folder| ["hunspell", "myspell"].map(|name| folder.join(name)))
        .collect();
    // Here, users can add their own.
    if let Ok(folder) = app.path().config_dir() {
        folders.push(folder.join("enchant/hunspell"));
    }
    zulip_desktop_core::find_dictionaries(&folders)
}

/// What the page needs for the setting. Both are empty on macOS and Windows,
/// where the system has that setting.
#[derive(Debug, Default, Serialize, TS)]
#[ts(export)]
pub(crate) struct SpellingLanguages {
    /// The languages that this computer has a dictionary for.
    available: Vec<String>,
    /// The languages that the app checks now, also if the user chose none.
    chosen: Vec<String>,
}

impl SpellingLanguages {
    #[cfg(target_os = "linux")]
    pub(crate) fn new(app: &AppHandle) -> Self {
        let available = dictionaries(app);
        let chosen = SpellingContent::new(app).languages.unwrap_or_else(|| {
            let mut languages = default_languages(&available);
            languages.retain(|language| available.contains(language));
            languages
        });
        Self { available, chosen }
    }

    #[cfg(not(target_os = "linux"))]
    pub(crate) fn new(_app: &AppHandle) -> Self {
        Self::default()
    }
}
