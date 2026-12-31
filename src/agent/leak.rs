//! What is confidential in the logins of agents, to find it in a text. Each of them can
//! read its login, so one that was tricked could put it into a result.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;
use std::io::{self, ErrorKind};
use std::path::Path;

use serde_json::Value;

use super::home::{Folders, LOGIN};
use super::plain;
use super::prints::{Print, places};
use crate::clean::{clean_lines, without_colors};
use crate::domain::work::WorkId;
use crate::secrets::starred;

/// The parts of the names under which a login keeps what is confidential.
const NAMES: [&str; 3] = ["token", "key", "secret"];
/// No real value is shorter, in bytes, or has fewer different characters. An agent
/// could put a word or a line of dashes there, and then every harmless text would
/// seem to hold the login.
pub(super) const SHORTEST: usize = 20;
const FEWEST_KINDS: usize = 8;
/// A real login has far less, in bytes and in values. Each value is searched for
/// alone, so many of them would hold up the search.
const MOST_TEXT: usize = 64 * 1024;
const MOST_VALUES: usize = 20;

/// The confidential parts of logins. It knows them again, but it doesn't hold them.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct LoginValues(HashSet<Print>);

impl fmt::Debug for LoginValues {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LoginValues(..)")
    }
}

impl LoginValues {
    pub(super) fn and(self, others: Self) -> Self {
        Self(self.0.into_iter().chain(others.0).collect())
    }

    pub(super) fn are_all_among(&self, known: &Self) -> bool {
        self.0.is_subset(&known.0)
    }

    /// Whether one of them is in this text.
    pub fn are_in(&self, text: &[u8]) -> bool {
        self.places(text).next().is_some()
    }

    /// The same for words that somebody gets to read. They are cleaned before that, which can
    /// bring together what an invisible character has parted. A code for a color hides nothing
    /// from a reader either.
    pub fn are_in_words(&self, text: &str) -> bool {
        let clean = clean_lines(text);
        let plain = without_colors(&clean);
        [text, &clean, &plain]
            .iter()
            .any(|text| self.are_in(text.as_bytes()))
    }

    /// The text with stars in their place.
    pub fn without(&self, text: &str) -> String {
        let mut hidden = vec![false; text.len()];
        for (start, length) in self.places(text.as_bytes()) {
            hidden[start..start + length].fill(true);
        }
        starred(text, &hidden)
    }

    /// Where one starts, and how long it is.
    fn places<'a>(&'a self, text: &'a [u8]) -> impl Iterator<Item = (usize, usize)> + 'a {
        let lengths: BTreeSet<usize> = self.0.iter().map(Print::length).collect();
        lengths.into_iter().flat_map(move |length| {
            let alike = self.0.iter().filter(|print| print.length() == length);
            places(alike.collect(), length, text).map(move |start| (start, length))
        })
    }

    /// Those that `known` lacks, as lines for [`LoginValues::parse`].
    pub(super) fn lines_beside(&self, known: &Self) -> String {
        self.0.difference(&known.0).map(Print::line).collect()
    }

    /// `None` if a line isn't ours or isn't whole.
    pub(super) fn parse(text: &str) -> Option<Self> {
        let prints = text.split_inclusive('\n').map(Print::parse);
        prints.collect::<Option<_>>().map(Self)
    }

    /// A made-up one.
    #[cfg(any(test, feature = "testing"))]
    #[doc(hidden)]
    pub fn of(value: &str) -> Self {
        one(value).expect("it looks like a real one")
    }
}

/// What no result may hold.
#[derive(Default)]
pub(super) struct Seen {
    all: LoginValues,
    /// Nobody has confirmed these. They can be harmless words that an agent planted,
    /// so they only count for the work in which they turned up.
    of_works: HashMap<WorkId, LoginValues>,
}

impl Seen {
    pub fn add(&mut self, values: LoginValues) {
        add(&mut self.all, values);
    }

    pub fn add_for(&mut self, work: WorkId, values: LoginValues) {
        add(self.of_works.entry(work).or_default(), values);
    }

    /// Those that count for the results of this work.
    pub fn of(&self, work: &WorkId) -> LoginValues {
        let own = self.of_works.get(work).cloned().unwrap_or_default();
        self.all.clone().and(own)
    }

    /// Those of all works.
    pub fn of_all(&self) -> LoginValues {
        let works = self.of_works.values().cloned();
        works.fold(self.all.clone(), LoginValues::and)
    }
}

fn add(all: &mut LoginValues, more: LoginValues) {
    *all = std::mem::take(all).and(more);
}

/// This token alone. `None` if it doesn't look like a real one.
pub(super) fn one(token: &str) -> Option<LoginValues> {
    is_real(token).then(|| LoginValues(HashSet::from([Print::of(token.as_bytes())])))
}

/// Those of the login that counts. It is an error if there are none.
pub(super) fn in_use(folders: &Folders) -> io::Result<LoginValues> {
    in_use_of(&plain::read(&folders.login.join(LOGIN))?)
}

/// Those of the login in this file. It is an error if there are none.
pub(super) fn in_use_of(login: &[u8]) -> io::Result<LoginValues> {
    let values = values(login)?;
    if values.0.is_empty() {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(values)
}

/// Those of a new login that waits to be taken over, if there is one.
pub(super) fn waiting(folders: &Folders) -> io::Result<LoginValues> {
    match read(&folders.sign_in) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(LoginValues::default()),
        result => result,
    }
}

/// Whether far too much is in the login in use.
pub(super) fn is_too_large(folders: &Folders) -> bool {
    read(&folders.login).is_err_and(|error| error.kind() == ErrorKind::FileTooLarge)
}

fn read(folder: &Path) -> io::Result<LoginValues> {
    values(&plain::read(&folder.join(LOGIN))?)
}

/// Those of the login in this file.
fn values(login: &[u8]) -> io::Result<LoginValues> {
    let mut all = HashSet::new();
    if login.len() <= MOST_TEXT {
        collect(&serde_json::from_slice(login)?, "", &mut all);
        if all.len() <= MOST_VALUES {
            return Ok(LoginValues(all));
        }
    }
    Err(ErrorKind::FileTooLarge.into())
}

fn collect(value: &Value, name: &str, all: &mut HashSet<Print>) {
    match value {
        Value::String(text) if is_confidential(name, text) => {
            all.insert(Print::of(text.as_bytes()));
        }
        Value::Array(parts) => parts.iter().for_each(|part| collect(part, name, all)),
        Value::Object(parts) => {
            let parts = parts.iter();
            parts.for_each(|(name, part)| collect(part, name, all));
        }
        _ => {}
    }
}

fn is_confidential(name: &str, text: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let is_named = NAMES.iter().any(|part| name.contains(part));
    is_named && is_real(text)
}

fn is_real(text: &str) -> bool {
    let kinds: HashSet<_> = text.chars().collect();
    text.len() >= SHORTEST && kinds.len() >= FEWEST_KINDS && !text.contains(char::is_whitespace)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: &str = "made-up-value-0123456789";
    const SHORT: &str = "value-0123456789-and";

    fn both() -> LoginValues {
        LoginValues::of(LONG).and(LoginValues::of(SHORT))
    }

    #[test]
    fn values_never_show_up_in_a_log() {
        for shown in [format!("{:?}", both()), format!("{:#?}", both())] {
            assert_eq!(shown, "LoginValues(..)");
        }
    }

    #[test]
    fn a_value_is_found_wherever_it_is() {
        for value in [LONG, SHORT] {
            for text in [
                value.to_string(),
                format!("{value} and more"),
                format!("before {value}"),
                format!("made-up-{value}{value}"),
                format!("\u{e4}\u{f6}{value}\u{fc}"),
                format!("{}{value}\n", "x".repeat(100_000)),
            ] {
                assert!(both().are_in(text.as_bytes()), "{value}");
            }
        }
    }

    #[test]
    fn what_only_looks_like_it_is_not_found() {
        for text in [
            "",
            "made-up",
            &LONG[1..],
            &LONG[..LONG.len() - 1],
            "made-up-value-0123456798",
            "Made-up-value-0123456789",
        ] {
            assert!(!both().are_in(text.as_bytes()), "{text}");
        }
        assert!(!LoginValues::default().are_in(LONG.as_bytes()));
    }

    #[test]
    fn a_text_gets_stars_in_their_place() {
        for (text, expected) in [
            (format!("\u{e4} {LONG}!"), "\u{e4} ***!"),
            // They lie over each other.
            (format!("a {LONG}-and b"), "a *** b"),
            (format!("{LONG} {SHORT}"), "*** ***"),
            ("nothing".into(), "nothing"),
        ] {
            assert_eq!(both().without(&text), expected);
        }
    }

    /// Whoever cleans it afterwards would show it whole, or with a color inside.
    #[test]
    fn an_invisible_sign_or_a_color_hides_nothing_in_words() {
        for sign in ["\u{200b}", "\u{1b}[31m", "[0m", "\u{1b}[1;32m\u{200b}"] {
            let text = LONG.replace("up", &format!("u{sign}p"));
            assert!(!both().are_in(text.as_bytes()), "{sign:?}");
            assert!(both().are_in_words(&text), "{sign:?}");
        }
        assert!(!both().are_in_words(&LONG.replace("up", "u[main]p")));
    }

    #[test]
    fn what_was_noted_is_known_again_and_tells_nothing() {
        let noted = both().lines_beside(&LoginValues::of(LONG));
        assert_eq!(LoginValues::parse(&noted), Some(LoginValues::of(SHORT)));
        let all = both().lines_beside(&LoginValues::default());
        assert_eq!(LoginValues::parse(&all), Some(both()));
        assert!(
            !all.contains("made") && !all.contains("0123456789"),
            "{all}"
        );
        assert_eq!(both().lines_beside(&both()), "");
        assert_eq!(LoginValues::parse(""), Some(LoginValues::default()));
    }

    /// Otherwise the part that is missing would seem to be in no file.
    #[test]
    fn half_a_note_is_none() {
        let all = both().lines_beside(&LoginValues::default());
        for end in 1..all.len() {
            let whole = all[..end].ends_with('\n');
            assert_eq!(LoginValues::parse(&all[..end]).is_some(), whole, "{end}");
        }
        for text in [
            "\n",
            "0 0 x\n",
            "24 1\n",
            &format!("{all}\n"),
            &format!(" {all}"),
        ] {
            assert_eq!(LoginValues::parse(text), None, "{text}");
        }
    }
}
