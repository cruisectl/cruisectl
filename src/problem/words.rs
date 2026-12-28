//! What a report is made of. Only this file can turn a text into [`Words`], so the
//! others have to go through [`Harmless`].

use std::fmt::{self, Display};
use std::io;

use jiff::Timestamp;

use super::build::Build;
use crate::ai::Version;
use crate::crash::Place;
use crate::pandoc::PandocVersion;

/// Something that gives nothing away, however it looks. Never implement this for a
/// type that can hold a text from outside.
pub(super) trait Harmless: Display {}

/// Only texts of this code live that long.
impl Harmless for &'static str {}
impl Harmless for u16 {}
impl Harmless for u32 {}
impl Harmless for u64 {}
impl Harmless for usize {}
impl Harmless for Version {}
/// Only numbers too.
impl Harmless for PandocVersion {}
impl Harmless for Build {}
/// One of the texts of the standard library.
impl Harmless for io::ErrorKind {}
impl Harmless for Place {}
impl Harmless for Words {}

/// A text of harmless parts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Words(String);

impl Words {
    pub fn of(parts: &[&dyn Harmless]) -> Self {
        Self(parts.iter().map(ToString::to_string).collect())
    }

    pub fn list(all: &[Self]) -> Self {
        let all: Vec<_> = all.iter().map(|words| words.0.as_str()).collect();
        Self(all.join(", "))
    }

    pub fn yes_or_no(is_so: bool) -> Self {
        if is_so { "yes" } else { "no" }.into()
    }

    /// When something happened, to the minute.
    pub fn time(at: Timestamp) -> Self {
        Self(at.strftime("%Y-%m-%d %H:%M UTC").to_string())
    }

    pub fn unread(why: io::ErrorKind) -> Self {
        Self::of(&[&"couldn't be read: ", &why])
    }
}

impl From<&'static str> for Words {
    fn from(text: &'static str) -> Self {
        Self(text.into())
    }
}

impl Display for Words {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The same text in our own list, if it is there.
pub(super) fn known(text: &str, list: &[&'static str]) -> &'static str {
    let found = list.iter().find(|known| **known == text);
    found.copied().unwrap_or("another one")
}
