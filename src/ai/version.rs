//! Finds the version in what a program prints about itself.

use std::fmt;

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
