use std::path::{Path, PathBuf};

const FALLBACK_NAME: &str = "download";
/// Most systems allow 255. This leaves room for a number.
const LONGEST_NAME_IN_BYTES: usize = 200;
/// Windows opens a device instead of a file with these names, whatever the
/// extension is.
const DEVICES: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];

/// Returns a path in `folder` that isn't used yet, for a file whose name comes
/// from a server.
#[must_use]
pub fn download_path(folder: &Path, suggested_name: &str) -> PathBuf {
    let name = safe_file_name(suggested_name);
    let path = folder.join(&name);
    if !path.exists() {
        return path;
    }

    let (stem, extension) = split_name(&name);
    let mut number = 1;
    loop {
        let path = folder.join(format!("{stem} ({number}){extension}"));
        if !path.exists() {
            return path;
        }
        number += 1;
    }
}

/// Splits a name before its extension. Programs know a compressed archive only
/// by both ends of its name, such as `.tar.gz`.
fn split_name(name: &str) -> (&str, &str) {
    let Some(dot) = name.rfind('.') else {
        return (name, "");
    };
    let inner_dot = name[..dot]
        .rfind('.')
        .filter(|inner_dot| *inner_dot > 0 && name[*inner_dot..dot].eq_ignore_ascii_case(".tar"));
    name.split_at(inner_dot.unwrap_or(dot))
}

/// Removes what would put a file in another folder, or hide it.
fn safe_file_name(suggested_name: &str) -> String {
    let name: String = suggested_name
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            character if character.is_control() || changes_direction(character) => '_',
            character => character,
        })
        .collect();
    // Windows ignores dots and spaces at the end of a name.
    let name = name
        .trim()
        .trim_start_matches('.')
        .trim_end_matches(['.', ' ']);
    if name.is_empty() {
        return FALLBACK_NAME.to_owned();
    }
    let name = shorten(name);
    if is_device(&name) {
        format!("_{name}")
    } else {
        name
    }
}

/// These can show a name in another order, so that `exe` looks like `pdf`.
const fn changes_direction(character: char) -> bool {
    matches!(
        character,
        '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let numbered = |device: &str| {
        stem.len() == 4
            && stem.is_char_boundary(3)
            && stem[..3].eq_ignore_ascii_case(device)
            && stem.ends_with(|character: char| character.is_ascii_digit())
    };
    DEVICES
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device))
        || numbered("COM")
        || numbered("LPT")
}

/// Keeps the extension, unless it is what makes the name too long.
fn shorten(name: &str) -> String {
    if name.len() <= LONGEST_NAME_IN_BYTES {
        return name.to_owned();
    }
    let extension = name
        .rfind('.')
        .map(|dot| &name[dot..])
        .filter(|extension| extension.len() < LONGEST_NAME_IN_BYTES / 2)
        .unwrap_or_default();
    let end = name.floor_char_boundary(LONGEST_NAME_IN_BYTES - extension.len());
    format!("{}{extension}", &name[..end])
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn a_new_file_keeps_its_name() {
        let folder = TempDir::new().unwrap();

        let path = download_path(folder.path(), "Quarterly report.pdf");

        assert_eq!(path, folder.path().join("Quarterly report.pdf"));
    }

    #[test]
    fn an_existing_file_is_never_replaced() {
        let folder = TempDir::new().unwrap();
        for names in [
            ["report.v2.pdf", "report.v2 (1).pdf", "report.v2 (2).pdf"],
            ["report.tar.gz", "report (1).tar.gz", "report (2).tar.gz"],
            ["README", "README (1)", "README (2)"],
        ] {
            for expected in names {
                let path = download_path(folder.path(), names[0]);
                assert_eq!(path, folder.path().join(expected));
                fs::write(path, "").unwrap();
            }
        }
    }

    #[test]
    fn a_name_cannot_leave_the_folder() {
        for (name, expected) in [
            ("../../.bashrc", "_.._.bashrc"),
            ("/etc/passwd", "_etc_passwd"),
            (r"..\..\evil.exe", "_.._evil.exe"),
            (r"C:\evil.exe", "C__evil.exe"),
            ("a\0b\n.txt", "a_b_.txt"),
            ("CON", "_CON"),
            ("nul.txt", "_nul.txt"),
            ("com1.log", "_com1.log"),
            ("Console.txt", "Console.txt"),
        ] {
            assert_eq!(safe_file_name(name), expected, "{name:?}");
        }
    }

    #[test]
    fn an_extension_cannot_look_like_another() {
        assert_eq!(safe_file_name("a\u{202e}fdp.exe"), "a_fdp.exe");
    }

    #[test]
    fn a_long_name_keeps_its_extension() {
        let name = safe_file_name(&format!("{}.pdf", "ž".repeat(300)));
        assert_eq!(name, format!("{}.pdf", "ž".repeat(98)));

        let name = safe_file_name(&format!("a.{}", "b".repeat(300)));
        assert_eq!(name.len(), LONGEST_NAME_IN_BYTES);
    }

    #[test]
    fn a_name_is_never_hidden_or_empty() {
        for (name, expected) in [
            (".profile", "profile"),
            ("", "download"),
            ("...", "download"),
            (" .. ", "download"),
            ("setup.exe. ", "setup.exe"),
        ] {
            assert_eq!(safe_file_name(name), expected, "{name:?}");
        }
    }
}
