//! The text outside of the web views, in the language of the user.
//!
//! `tools/extract-strings.ts` collects the strings for the translators. It
//! finds them by the names of `tr` and `tr_with`.

use std::{
    convert::Infallible,
    sync::{LazyLock, Mutex},
};

use sys_locale::get_locales;
use tauri::{AppHandle, Manager};
use zulip_desktop_core::{Account, Organization, State, Translation, isolate};

use crate::{
    app_state::{AppState, Shown, lock},
    menu, tray,
};

static TRANSLATION: LazyLock<Mutex<Translation>> =
    LazyLock::new(|| Mutex::new(translation_for(None)));

/// The language that the user chose, as the menu and the tray show it.
#[derive(Default)]
pub(crate) struct Language(Shown<Option<String>>);

/// Translates a text.
pub(crate) fn tr(english: &'static str) -> String {
    tr_with(english, &[])
}

/// Translates a text, and replaces each `{name}` in it.
pub(crate) fn tr_with(english: &'static str, values: &[(&str, &str)]) -> String {
    lock(&TRANSLATION).text(english, values)
}

/// The name of an organization, with the user if they have another account there.
/// `get_display_name` in `ui/organization_ui.ts` does the same.
pub(crate) fn display_name(state: &State, organization: &Organization) -> String {
    let name = isolate(&organization.name);
    match state.account(organization) {
        Some(Account::User { name: user, .. }) => tr_with(
            "{name} ({user})",
            &[("name", &name), ("user", &isolate(&user))],
        ),
        Some(Account::LoggedOut) => tr_with("{name} (not logged in)", &[("name", &name)]),
        Some(Account::Unknown) | None => organization.name.clone(),
    }
}

/// The translation for the setting, or for the languages of the system.
pub(crate) fn translation(app: &AppHandle) -> Translation {
    translation_for(chosen_language(app))
}

fn chosen_language(app: &AppHandle) -> Option<String> {
    app.state::<AppState>().settings().language
}

fn translation_for(language: Option<String>) -> Translation {
    let languages: Vec<String> = language.into_iter().chain(get_locales()).collect();
    Translation::for_languages(languages.iter().map(String::as_str))
}

/// Follows the setting. The menu and the tray have to update after this.
pub(crate) fn update(app: &AppHandle) {
    let Ok(()) = app
        .state::<Language>()
        .0
        .update(chosen_language(app), |language| {
            *lock(&TRANSLATION) = translation_for(language.clone());
            menu::forget(app);
            tray::forget(app);
            Ok::<_, Infallible>(())
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_knows_the_languages_of_the_app() {
        let information = include_str!("../Info.plist");
        for locale in Translation::locales() {
            assert!(
                information.contains(&format!("<string>{locale}</string>")),
                "Info.plist lacks {locale}"
            );
        }
    }
}
