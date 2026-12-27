//! What is confidential in the logins of agents, to find it in a text. Each of them can
//! read its login, so one that was tricked could put it into a result.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io::{self, ErrorKind};
use std::path::Path;

use serde_json::Value;

use super::home::{Folders, LOGIN};
use super::plain;
use crate::domain::work::WorkId;

/// The parts of the names under which a login keeps what is confidential.
const NAMES: [&str; 3] = ["token", "key", "secret"];
/// No real value is shorter, in bytes, or has fewer different characters. An agent
/// could put a word or a line of dashes there, and then every harmless text would
/// seem to hold the login.
const SHORTEST: usize = 20;
const FEWEST_KINDS: usize = 8;
/// A real login has far less, in bytes and in values. Each value is searched for
/// alone, so many of them would hold up the search.
const MOST_TEXT: usize = 64 * 1024;
const MOST_VALUES: usize = 20;

/// The confidential parts of logins. Nothing may write them down.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct LoginValues(HashSet<Vec<u8>>);

impl fmt::Debug for LoginValues {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LoginValues(..)")
    }
}

impl LoginValues {
    pub(super) fn and(self, others: Self) -> Self {
        Self(self.0.into_iter().chain(others.0).collect())
    }

    /// Whether one of them is in this text.
    pub fn are_in(&self, text: &[u8]) -> bool {
        let is_in = |value: &Vec<u8>| text.windows(value.len()).any(|part| part == value);
        self.0.iter().any(is_in)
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
}

fn add(all: &mut LoginValues, more: LoginValues) {
    *all = std::mem::take(all).and(more);
}

/// This token alone. `None` if it doesn't look like a real one.
pub(super) fn one(token: &str) -> Option<LoginValues> {
    is_real(token).then(|| LoginValues(HashSet::from([token.as_bytes().to_vec()])))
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

fn collect(value: &Value, name: &str, all: &mut HashSet<Vec<u8>>) {
    match value {
        Value::String(text) if is_confidential(name, text) => {
            all.insert(text.as_bytes().into());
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

    #[test]
    fn values_never_show_up_in_a_log() {
        let value = "made-up-value-0123456789";
        let values = LoginValues(HashSet::from([value.as_bytes().to_vec()]));
        for shown in [format!("{values:?}"), format!("{values:#?}")] {
            assert_eq!(shown, "LoginValues(..)");
        }
    }
}
