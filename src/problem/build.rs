//! Which build of cruisectl wrote something.

use std::fmt;

use crate::ai::Version;

/// The version, and the commit if the build knew it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Build {
    version: Version,
    /// Only the digits of a commit.
    commit: Option<String>,
}

impl Build {
    /// Reads it as `cruisectl --version` shows it. `None` if this is something else.
    pub fn read(text: &str) -> Option<Self> {
        let (version, commit) = match text.split_once(' ') {
            Some((version, rest)) => (version, Some(rest.strip_prefix('(')?.strip_suffix(')')?)),
            None => (text, None),
        };
        let is_digit = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
        let is_commit = |text: &str| (7..=8).contains(&text.len()) && text.bytes().all(is_digit);
        if !commit.is_none_or(is_commit) {
            return None;
        }
        let commit = commit.map(str::to_string);
        // It finds a version anywhere in a text.
        let exact = Version::find_exact(version).filter(|found| found.to_string() == version)?;
        let version = exact;
        Some(Self { version, commit })
    }
}

impl fmt::Display for Build {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.version)?;
        let commit = self.commit.iter();
        commit
            .into_iter()
            .try_for_each(|commit| write!(f, " ({commit})"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::VERSION;

    #[test]
    fn a_build_is_read_as_it_is_shown() {
        for text in ["0.1.0", "10.2.3 (01234567)", "0.1.0 (0123abc)", VERSION] {
            let build = Build::read(text).expect("a build");
            assert_eq!(build.to_string(), text);
        }
    }

    #[test]
    fn a_text_is_no_build() {
        for text in [
            "",
            "0.1",
            "secret",
            "0.1.0-secret",
            "secret 0.1.0",
            "0.1.0 secret",
            "0.1.0 (secret)",
            "0.1.0 ()",
            "0.1.0 (012345)",
            "0.1.0 (012345678)",
            "0.1.0 (0123456g)",
            "0.1.0 (01234567",
            "0.1.0 (01234567) secret",
            "00.1.0",
        ] {
            assert_eq!(Build::read(text), None, "{text}");
        }
    }
}
