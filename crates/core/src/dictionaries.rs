use std::{collections::BTreeSet, fs, path::PathBuf};

use crate::Settings;

/// Finds the languages of the Hunspell dictionaries in some folders, such as
/// "pt-BR".
#[must_use]
pub fn find_dictionaries(folders: &[PathBuf]) -> Vec<String> {
    let languages: BTreeSet<String> = folders
        .iter()
        // Most computers have only some of the folders.
        .filter_map(|folder| fs::read_dir(folder).ok())
        .flatten()
        .filter_map(|entry| language(entry.ok()?.path()))
        .collect();
    languages.into_iter().collect()
}

/// The languages to check for a user who has not chosen any. The names are those
/// of the system on Linux, such as `pt_BR.UTF-8`, `pt_BR` and `C`.
///
/// Linux can run without a real language, for example with `LANG=C.UTF-8`. Then
/// the app shows English text, so this returns English. It doesn't do that for a
/// language without a dictionary, because checking Basque text as English would
/// underline everything.
#[must_use]
pub fn default_spelling_languages(system_names: &[&str], available: &[String]) -> Vec<String> {
    let languages: Vec<String> = system_names
        .iter()
        // The ones with an encoding or a variant come again without it.
        .filter(|name| !matches!(**name, "C" | "POSIX") && !name.contains(['.', '@']))
        .map(|name| name.replace('_', "-"))
        .collect();
    if !languages.is_empty() {
        return languages;
    }
    let english = available
        .iter()
        .filter(|language| language.split('-').next() == Some("en"))
        .min_by_key(|language| *language != "en-US");
    english.cloned().into_iter().collect()
}

/// The languages to check, which are none if the user turned that off.
#[must_use]
pub fn languages_to_check(settings: &Settings, default: Vec<String>) -> Vec<String> {
    if settings.check_spelling {
        settings.spelling_languages.clone().unwrap_or(default)
    } else {
        Vec::new()
    }
}

fn language(mut path: PathBuf) -> Option<String> {
    if path.extension()? != "dic" {
        return None;
    }
    // A dictionary needs both files. Rules for hyphens have only this one.
    path.set_extension("aff");
    if !path.exists() {
        return None;
    }
    Some(path.file_stem()?.to_str()?.replace('_', "-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_finds_each_language_once() {
        let folders = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        for (folder, name) in [
            (0, "pt_BR.dic"),
            (0, "pt_BR.aff"),
            (0, "hyph_de.dic"),
            (0, "README"),
            (0, "fr.aff"),
            (1, "hr.dic"),
            (1, "hr.aff"),
            (1, "pt_BR.dic"),
            (1, "pt_BR.aff"),
        ] {
            fs::write(folders[folder].path().join(name), "").unwrap();
        }

        let mut paths = folders
            .each_ref()
            .map(|folder| folder.path().to_owned())
            .to_vec();
        paths.push("/missing".into());
        assert_eq!(find_dictionaries(&paths), ["hr", "pt-BR"]);
    }

    #[test]
    fn a_system_without_a_language_gets_english() {
        for (system_names, dictionaries, expected) in [
            (
                &["de_DE.UTF-8", "de_DE", "de.UTF-8", "de", "C"][..],
                &["de-DE", "en-US"][..],
                &["de-DE", "de"][..],
            ),
            (&["eu_ES", "eu", "C"], &["en-US"], &["eu-ES", "eu"]),
            (&["C.UTF-8", "C"], &["de-DE", "en-AU", "en-US"], &["en-US"]),
            (&["C"], &["de-DE", "en-AU", "en-GB"], &["en-AU"]),
            (&["POSIX", "C"], &["en"], &["en"]),
            (&["C"], &["de-DE"], &[]),
        ] {
            let available: Vec<_> = dictionaries.iter().map(|&each| each.to_owned()).collect();

            let languages = default_spelling_languages(system_names, &available);

            assert_eq!(languages, expected);
        }
    }

    #[test]
    fn it_checks_only_the_languages_that_the_user_wants() {
        for (check_spelling, chosen, expected) in [
            (true, None, &["en-US"][..]),
            (true, Some(&["de", "hr"][..]), &["de", "hr"]),
            (true, Some(&[]), &[]),
            (false, None, &[]),
            (false, Some(&["de"]), &[]),
        ] {
            let settings = Settings {
                check_spelling,
                spelling_languages: chosen
                    .map(|languages| languages.iter().map(|&each| each.to_owned()).collect()),
                ..Settings::default()
            };

            let languages = languages_to_check(&settings, vec!["en-US".to_owned()]);

            assert_eq!(languages, expected);
        }
    }
}
