//! Finds the version in what a program prints about itself.

use std::fmt;
use std::ops::Range;

use super::{AiError, Program};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// The first word of exactly three numbers. An address of the network has four, and
    /// a script around a program may print one.
    pub fn find_exact(text: &str) -> Option<Self> {
        let mut words = text.split(|c: char| !c.is_ascii_digit() && c != '.');
        words.find_map(|word| {
            // It may be the end of a sentence.
            let word = word.trim_matches('.');
            let is_exact = word.split('.').count() == 3;
            is_exact.then(|| Self::find(word)).flatten()
        })
    }

    /// The first three numbers with points between them.
    pub fn find(text: &str) -> Option<Self> {
        let mut words = text.split(|c: char| !c.is_ascii_digit() && c != '.');
        words.find_map(|word| {
            let mut numbers = word.split('.').map(|number| number.parse().ok());
            let mut next = || numbers.next().flatten();
            Some(Self(next()?, next()?, next()?))
        })
    }

    /// Refuses a version that nobody has looked at, since it may not keep to our settings.
    /// `text` is what the program prints about itself.
    pub fn check(
        text: &str,
        known: &Range<Self>,
        program: Program,
        advice: &'static str,
    ) -> Result<(), AiError> {
        let version = Self::find(text);
        if version.is_some_and(|version| known.contains(&version)) {
            return Ok(());
        }
        Err(AiError::WrongVersion {
            program,
            version: version.map(|version| version.to_string()),
            advice,
        })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_no_exact_version() {
        let cases = [
            ("10.20.30.40", None),
            ("10.20.30.40. 1.2.3.", Some(Version(1, 2, 3))),
            ("1.2.3 by 10.20.30.40:80", Some(Version(1, 2, 3))),
        ];
        for (text, version) in cases {
            assert_eq!(Version::find_exact(text), version, "{text}");
        }
    }

    #[test]
    fn only_a_version_that_somebody_looked_at_is_taken() {
        let known = Version(1, 2, 3)..Version(2, 0, 0);
        let check = |text| Version::check(text, &known, Program::Codex, "Get a newer one.");
        for good in ["1.2.3", "codex 1.2.4", "1.19.0 (abc)"] {
            assert_eq!(check(good), Ok(()), "{good}");
        }
        for (bad, found) in [
            ("1.2.2", Some("1.2.2")),
            ("codex 2.0.0", Some("2.0.0")),
            ("no number", None),
            ("", None),
        ] {
            let refused = AiError::WrongVersion {
                program: Program::Codex,
                version: found.map(Into::into),
                advice: "Get a newer one.",
            };
            assert_eq!(check(bad), Err(refused), "{bad}");
        }
    }

    #[test]
    fn a_version_is_found_in_what_programs_print() {
        let cases = [
            ("2.1.356 (Claude Code)\n", Some(Version(2, 1, 356))),
            ("GitHub Copilot CLI 1.0.129.\n", Some(Version(1, 0, 129))),
            ("opencode v2.6.7", Some(Version(2, 6, 7))),
            ("1.19.6-beta.2", Some(Version(1, 19, 6))),
            ("local", None),
            ("1.2", None),
            ("99999999999.1.1", None),
            ("", None),
        ];
        for (text, version) in cases {
            assert_eq!(Version::find(text), version, "{text}");
            assert_eq!(Version::find_exact(text), version, "{text}");
        }
    }
}
