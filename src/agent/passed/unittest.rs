//! What Python's unittest writes about each test with `-v`.
//!
//! `test_adds (tests.test_money.TestMoney.test_adds) ... ok`, and before Python 3.11 without the
//! name at the end of the brackets. If the test has a text about itself, its first line comes
//! below the name, and the end behind that. What the test writes stands before its end.
//!
//! Only an end right behind the test counts as a pass. After an output of the test, nobody can
//! tell an end from more of this output.

use crate::domain::proof::TestEnd;

/// Between a test and its end.
const DOTS: &str = " ...";
const LISTED: [&str; 3] = ["FAIL: ", "ERROR: ", "UNEXPECTED SUCCESS: "];

/// The test whose end hasn't come yet.
#[derive(Clone, Default)]
pub(super) struct Open(Option<Waiting>);

#[derive(Clone)]
struct Waiting {
    name: String,
    /// Whether the line with its text comes next.
    is_before_text: bool,
}

impl Open {
    /// The test whose end this line tells, with all that belongs to its name.
    pub fn read(&mut self, line: &str) -> Option<(String, TestEnd)> {
        let listed = LISTED.iter().find_map(|word| line.strip_prefix(word));
        if let Some((name, _)) = listed.and_then(named) {
            self.0 = None;
            return Some((name.into(), TestEnd::Failed));
        }
        if let Some((name, rest)) = named(line) {
            return self.begin(name, rest);
        }
        let waiting = self.0.take()?;
        if line.starts_with("Ran ") {
            return None;
        }
        let end = if waiting.is_before_text {
            let (_, end) = line.split_once(DOTS)?;
            // A text can have dots too.
            sure_end(end).or_else(|| bad_end(end))
        } else {
            bad_end(line)
        };
        let is_over = end.is_some() || line == "ok";
        let Waiting { name, .. } = waiting;
        if !is_over {
            self.wait(&name, false);
        }
        Some((name, end?))
    }

    fn begin(&mut self, name: &str, rest: &str) -> Option<(String, TestEnd)> {
        self.0 = None;
        if rest.is_empty() {
            self.wait(name, true);
            return None;
        }
        let (part, end) = rest.split_once(DOTS)?;
        if !part.is_empty() {
            // Only a part that didn't pass has a line of its own.
            let name = format!("{name}{part}");
            return bad_end(end).map(|end| (name, end));
        }
        let end = sure_end(end).or_else(|| bad_end(end));
        if end.is_none() {
            self.wait(name, false);
        }
        Some((name.into(), end?))
    }

    fn wait(&mut self, name: &str, is_before_text: bool) {
        self.0 = Some(Waiting {
            name: name.into(),
            is_before_text,
        });
    }
}

/// `test_adds (tests.test_money.TestMoney.test_adds)` at the start of a line, and what comes
/// behind it.
fn named(line: &str) -> Option<(&str, &str)> {
    let (test, rest) = line.split_once(" (")?;
    let (place, _) = rest.split_once(')')?;
    let is_word = |text: &str| {
        let mut letters = text.chars();
        !text.is_empty() && letters.all(|c| c.is_alphanumeric() || c == '_')
    };
    let mut parts = place.split('.');
    // A class can be made in a function.
    let is_place = place.contains('.') && parts.all(|part| is_word(part) || part == "<locals>");
    (is_word(test) && is_place).then(|| line.split_at(test.len() + place.len() + " ()".len()))
}

fn sure_end(end: &str) -> Option<TestEnd> {
    (end == " ok").then_some(TestEnd::Passed)
}

/// Any end but a pass. An output of the test can stand right before it.
fn bad_end(text: &str) -> Option<TestEnd> {
    let is_end = |word: &str| text.ends_with(word);
    if ["FAIL", "ERROR"].iter().any(|word| text.trim() == *word) {
        Some(TestEnd::Failed)
    } else if ["expected failure", "unexpected success"]
        .into_iter()
        .any(is_end)
        || text.contains("skipped '")
        || text.contains("skipped \"")
    {
        Some(TestEnd::Skipped)
    } else {
        None
    }
}

#[cfg(test)]
#[path = "unittest_tests.rs"]
mod tests;
