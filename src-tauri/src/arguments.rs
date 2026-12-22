//! The options that the app takes on the command line.

/// Start without showing the window. This is for tests that need no window.
const HIDDEN: &str = "--hidden";
/// Start without taking the focus. This is for tests, which must not interrupt
/// whoever uses the computer.
const UNFOCUSED: &str = "--unfocused";
/// Keep settings, logs and the list of organizations apart from the normal app,
/// under this name. On macOS, all copies keep the data of pages in one folder,
/// but each organization in each copy has a part of its own there.
const PROFILE: &str = "--profile";

/// Without its profile, a copy for tests would use the data of the normal app.
const INVALID_PROFILE: &str =
    "--profile needs a name of letters and digits, such as --profile=test";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Arguments {
    pub(crate) is_hidden: bool,
    pub(crate) is_unfocused: bool,
    pub(crate) profile: Option<String>,
}

impl Arguments {
    pub(crate) fn parse(arguments: impl IntoIterator<Item = String>) -> Result<Self, &'static str> {
        let mut parsed = Self::default();
        for argument in arguments {
            if argument == HIDDEN {
                parsed.is_hidden = true;
            } else if argument == UNFOCUSED {
                parsed.is_unfocused = true;
            } else if let Some(rest) = argument.strip_prefix(PROFILE) {
                let profile = rest
                    .strip_prefix('=')
                    .filter(|profile| is_valid(profile))
                    .ok_or(INVALID_PROFILE)?;
                parsed.profile = Some(profile.to_owned());
            }
        }
        Ok(parsed)
    }

    pub(crate) const fn takes_focus(&self) -> bool {
        !self.is_hidden && !self.is_unfocused
    }

    /// The identifier decides where the app keeps its data, and which other
    /// running copy counts as the same app.
    pub(crate) fn identifier(&self, default: &str) -> String {
        match &self.profile {
            Some(profile) => format!("{default}.{profile}"),
            None => default.to_owned(),
        }
    }
}

/// The name becomes a part of a path.
fn is_valid(profile: &str) -> bool {
    !profile.is_empty()
        && profile
            .chars()
            .all(|character| character.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn try_parse(arguments: &[&str]) -> Result<Arguments, &'static str> {
        Arguments::parse(arguments.iter().map(|argument| (*argument).to_owned()))
    }

    fn parse(arguments: &[&str]) -> Arguments {
        try_parse(arguments).unwrap()
    }

    #[test]
    fn a_profile_has_its_own_identifier() {
        let arguments = parse(&["zulip", "--profile=test1"]);

        assert_eq!(arguments.identifier("org.example"), "org.example.test1");
    }

    #[test]
    fn the_window_can_be_hidden_or_unfocused() {
        assert!(parse(&["zulip", "--hidden"]).is_hidden);
        assert!(parse(&["zulip", "--unfocused"]).is_unfocused);
        assert!(!parse(&["zulip", "--hidden"]).takes_focus());
        assert!(!parse(&["zulip", "--unfocused"]).takes_focus());
        assert!(parse(&["zulip"]).takes_focus());
    }

    #[test]
    fn unknown_arguments_are_ignored() {
        let arguments = parse(&["zulip", "--hide", "zulip://example.com"]);

        assert_eq!(arguments, Arguments::default());
        assert_eq!(arguments.identifier("org.example"), "org.example");
    }

    #[test]
    fn an_unusable_profile_is_an_error() {
        for argument in [
            "--profile",
            "--profiles",
            "--profile=",
            "--profile=../other",
            "--profile=a/b",
            "--profile=a.b",
        ] {
            assert_eq!(
                try_parse(&[argument, "test"]),
                Err(INVALID_PROFILE),
                "{argument}"
            );
        }
    }
}
