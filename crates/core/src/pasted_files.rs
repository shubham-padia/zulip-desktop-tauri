use crate::{downloads::changes_direction, isolate};

/// How many characters of a longer path stay at its start and its end. The
/// rest would push other files out of sight.
const LONGEST_START: usize = 60;
const LONGEST_END: usize = 140;

/// Lists the files that the app asks about, with one path on each line.
///
/// The name of a file can't look like another path, or like a second file.
#[must_use]
pub fn list_files(paths: &[String]) -> String {
    let lines: Vec<String> = paths
        .iter()
        .map(|path| isolate(&visible(&shorten(path))))
        .collect();
    lines.join("\n")
}

/// Leaves out the middle of a long path. The name of the file is at its end.
fn shorten(path: &str) -> String {
    let characters: Vec<char> = path.chars().collect();
    if characters.len() <= LONGEST_START + LONGEST_END {
        return path.to_owned();
    }
    let start = characters[..LONGEST_START].iter();
    let end = characters[characters.len() - LONGEST_END..].iter();
    start.chain(&['…']).chain(end).collect()
}

fn visible(path: &str) -> String {
    path.replace(
        |character: char| {
            character.is_control()
                || changes_direction(character)
                || matches!(character, '\u{2028}' | '\u{2029}')
        },
        "\u{fffd}",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(paths: &[&str]) -> String {
        let paths: Vec<_> = paths.iter().copied().map(ToOwned::to_owned).collect();
        list_files(&paths)
    }

    #[test]
    fn each_file_has_a_line() {
        assert_eq!(
            list(&["/home/a b", "/תמונה.png"]),
            "\u{2068}/home/a b\u{2069}\n\u{2068}/תמונה.png\u{2069}"
        );
        assert_eq!(list(&["/a"; 300]).lines().count(), 300);
    }

    #[test]
    fn a_long_path_keeps_its_start_and_its_end() {
        let path = format!("/home/{}/id_rsa", "é".repeat(187));
        assert_eq!(list(&[&path]), isolate(&path));

        let path = format!("/home/{}/id_rsa", "é".repeat(4000));
        let expected = format!("/home/{}…{}/id_rsa", "é".repeat(54), "é".repeat(133));
        assert_eq!(list(&[&path]), isolate(&expected));
    }

    #[test]
    fn a_name_shows_what_it_hides() {
        for name in ["/a\n/b", "/a\u{202e}/b", "/a\u{2069}/b", "/a\u{2028}/b"] {
            assert_eq!(list(&[name]), "\u{2068}/a\u{fffd}/b\u{2069}", "{name:?}");
        }
    }
}
