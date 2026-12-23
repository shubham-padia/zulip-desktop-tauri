use std::collections::BTreeMap;

use icu_locale::{LanguageIdentifier, Locale, LocaleExpander};
use icu_plurals::{PluralCategory, PluralRules};
use serde::Serialize;
use ts_rs::TS;

/// The languages that the app has, and the JSON file of each.
const TRANSLATIONS: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/translations.rs"));
const ENGLISH: &str = "en";

/// The text of the app in one language.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Translation {
    /// Such as "pt" or "zh-Hans".
    pub locale: String,
    /// Each text by its English one. A text that nobody has translated yet is
    /// missing.
    #[ts(type = "Record<string, string>")]
    messages: BTreeMap<String, String>,
}

impl Translation {
    /// The translation for the first of these languages that the app has, or
    /// English.
    #[must_use]
    pub fn for_languages<'a>(wanted: impl IntoIterator<Item = &'a str>) -> Self {
        let (locale, json) = wanted
            .into_iter()
            .find_map(closest)
            .unwrap_or((ENGLISH, "{}"));
        let messages = serde_json::from_str(json).unwrap_or_else(|error| {
            log::error!("The translation for {locale} is damaged: {error}");
            BTreeMap::new()
        });
        Self {
            locale: locale.to_owned(),
            messages,
        }
    }

    /// Every language that the app has.
    #[must_use]
    pub fn locales() -> Vec<&'static str> {
        TRANSLATIONS.iter().map(|(locale, _)| *locale).collect()
    }

    /// Translates a text, and then replaces each `{name}` in it. Of a
    /// `{name, plural, one {# file} other {# files}}`, it keeps what fits the
    /// number.
    #[must_use]
    pub fn text(&self, english: &str, values: &[(&str, &str)]) -> String {
        let (text, locale) = match self.messages.get(english) {
            Some(text) => (text.as_str(), self.locale.as_str()),
            None => (english, ENGLISH),
        };
        let mut result = String::new();
        let mut rest = text;
        // A value can have braces too, so this goes over the text only once.
        while let Some((before, after)) = rest.split_once('{') {
            result.push_str(before);
            let value = split_at_closing_brace(after)
                .and_then(|(inside, after)| Some((fill_in(inside, values, locale)?, after)));
            if let Some((value, after)) = value {
                result.push_str(&value);
                rest = after;
            } else {
                result.push('{');
                rest = after;
            }
        }
        result.push_str(rest);
        result
    }
}

/// Splits a text after a `{` at the `}` that belongs to it.
fn split_at_closing_brace(text: &str) -> Option<(&str, &str)> {
    let mut depth = 0_usize;
    for (index, character) in text.char_indices() {
        match character {
            '{' => depth += 1,
            '}' if depth == 0 => return Some((text.get(..index)?, text.get(index + 1..)?)),
            '}' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// What to show in place of the braces and the text inside them.
fn fill_in(inside: &str, values: &[(&str, &str)], locale: &str) -> Option<String> {
    let mut parts = inside.splitn(3, ',').map(str::trim);
    let name = parts.next()?;
    let (_, value) = values.iter().find(|(known, _)| *known == name)?;
    match (parts.next(), parts.next()) {
        (None, _) => Some((*value).to_owned()),
        (Some("plural"), Some(forms)) => {
            let form = plural_form(forms, value.parse().ok()?, locale)?;
            Some(form.replace('#', value))
        }
        _ => None,
    }
}

/// Chooses from forms such as "one {# file} other {# files}". A translation can
/// leave out all but the last.
fn plural_form<'a>(forms: &'a str, number: u64, locale: &str) -> Option<&'a str> {
    let locale: Locale = locale.parse().ok()?;
    let category = PluralRules::try_new_cardinal(locale.into())
        .ok()?
        .category_for(number);
    let mut fallback = None;
    let mut rest = forms;
    while let Some((name, after)) = rest.split_once('{') {
        let (form, after) = split_at_closing_brace(after)?;
        match PluralCategory::get_for_cldr_string(name.trim()) {
            Some(found) if found == category => return Some(form),
            Some(PluralCategory::Other) => fallback = Some(form),
            _ => {}
        }
        rest = after;
    }
    fallback
}

/// Finds a language that the app has, also from another country. The script has
/// to be the same: people who read "zh-HK" can read "zh-TW", but maybe not
/// "zh-Hans".
fn closest(wanted: &str) -> Option<(&'static str, &'static str)> {
    let wanted_script = with_script(wanted)?;
    TRANSLATIONS
        .iter()
        .copied()
        .filter(|(locale, _)| with_script(locale).as_ref() == Some(&wanted_script))
        // "en" fits every country better than "en-GB" does.
        .min_by_key(|(locale, _)| (*locale != wanted, locale.len()))
}

/// The language and the script, without the country. Returns `None` for
/// something else than a language, which can come from a file or the system.
fn with_script(locale: &str) -> Option<LanguageIdentifier> {
    let mut language: LanguageIdentifier = locale.parse().ok()?;
    LocaleExpander::new_extended().maximize(&mut language);
    language.region = None;
    language.variants.clear();
    Some(language)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_finds_the_closest_language() {
        for (wanted, expected) in [
            (&["de"][..], "de"),
            (&["de-AT"], "de"),
            (&["en-GB"], "en-GB"),
            (&["en-IN"], "en"),
            (&["zh-HK"], "zh-TW"),
            (&["zh-CN"], "zh-Hans"),
            (&["pt-BR"], "pt"),
            (&["tlh", "not a language", "fr"], "fr"),
            (&["tlh"], "en"),
            (&[], "en"),
        ] {
            let translation = Translation::for_languages(wanted.iter().copied());
            assert_eq!(translation.locale, expected, "{wanted:?}");
        }
    }

    #[test]
    fn every_translation_can_be_read() {
        for (locale, json) in TRANSLATIONS {
            let messages: BTreeMap<String, String> = serde_json::from_str(json).unwrap();
            for (english, text) in messages {
                assert_eq!(names(&english), names(&text), "{locale}: {english}");
            }
        }
    }

    #[test]
    fn the_user_can_choose_every_language() {
        let locales = Translation::locales();

        assert_eq!(locales.len(), TRANSLATIONS.len());
        for locale in locales {
            assert_eq!(Translation::for_languages([locale]).locale, locale);
        }
    }

    #[test]
    fn values_go_into_the_text() {
        let messages = [("Hide {name}", "{name} ausblenden {")]
            .map(|(english, text)| (english.to_owned(), text.to_owned()));
        let translation = Translation {
            locale: "de".to_owned(),
            messages: messages.into(),
        };

        let values = [("name", "{name}"), ("other", "x")];
        assert_eq!(
            translation.text("Hide {name}", &values),
            "{name} ausblenden {"
        );
        assert_eq!(
            translation.text("New {other}, {name", &values),
            "New x, {name"
        );
    }

    #[test]
    fn each_number_has_the_form_that_its_language_needs() {
        const UNREAD: &str = "{count, plural, one {# unread message} other {# unread messages}}";
        for (locale, count, expected) in [
            ("en", "1", "1 unread message"),
            ("en", "3", "3 unread messages"),
            ("ru", "3", "3 непрочитанных сообщения"),
            ("ru", "5", "5 непрочитанных сообщений"),
            // It has no form of its own for this number.
            ("pl", "3", "3 nieprzeczytanych wiadomości"),
        ] {
            let translation = Translation::for_languages([locale]);
            assert_eq!(translation.locale, locale);
            assert_eq!(translation.text(UNREAD, &[("count", count)]), expected);
        }

        // French counts 0 as one, but this text is still in English.
        let untranslated = Translation {
            locale: "fr".to_owned(),
            messages: BTreeMap::new(),
        };
        assert_eq!(
            untranslated.text(UNREAD, &[("count", "0")]),
            "0 unread messages"
        );
    }

    #[test]
    fn a_damaged_plural_is_shown_as_it_is() {
        let translation = Translation::for_languages(["en"]);
        for text in [
            "{count, plural, one {# file}",
            "{count, plural, one {# file}}",
            "{count, number}",
        ] {
            assert_eq!(translation.text(text, &[("count", "2")]), text);
        }
    }

    /// The names in braces, in any order.
    fn names(text: &str) -> Vec<&str> {
        let mut names: Vec<&str> = text
            .split('{')
            .skip(1)
            .filter_map(|part| part.split(['}', ',']).next())
            // The rest is text inside a plural.
            .filter(|name| name.chars().all(|c| c.is_ascii_lowercase() || c == '_'))
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    }
}
