//! What Python's unittest writes about each test with `-v`.
//!
//! `test_adds (tests.test_money.TestMoney.test_adds) ... ok`, and before Python 3.11 without the
//! name at the end of the brackets. If the test has a text about itself, its first line comes
//! below the name, and the end behind that. What the test writes stands before its end.
//!
//! Only an end right behind the test counts as a pass. After an output of the test, nobody can
//! tell an end from more of this output. The test can also have written that end itself, and
//! then its real one comes below. So a pass only counts once the next test or the sum is there.

use crate::domain::proof::TestEnd;

/// Between a test and its end.
const DOTS: &str = " ...";
const LISTED: [&str; 3] = ["FAIL: ", "ERROR: ", "UNEXPECTED SUCCESS: "];

/// What a line says about tests, each with all that belongs to its name.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Told {
    pub ends: Vec<(String, TestEnd)>,
    /// Whether no other program can have written the line.
    pub is_ours: bool,
}

/// The test whose end hasn't surely come yet.
#[derive(Clone, Default)]
pub(super) struct Open(Option<Waiting>);

#[derive(Clone)]
struct Waiting {
    name: String,
    at: At,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum At {
    /// The line with its text comes next.
    BeforeText,
    Running,
    /// It has passed, or has written so.
    Passed,
}

impl Open {
    /// `is_cut` says that the line had more behind it.
    pub fn read(&mut self, line: &str, is_cut: bool) -> Told {
        let mut told = Told::default();
        let listed = LISTED.iter().find_map(|word| line.strip_prefix(word));
        if let Some((name, _)) = listed.and_then(named) {
            told.is_ours = true;
            told.ends.extend(self.passed());
            told.ends.push((name.into(), TestEnd::Failed));
        } else if let Some((name, rest)) =
            named(line).filter(|(_, rest)| rest.is_empty() || rest.contains(DOTS))
        {
            told.is_ours = true;
            told.ends = self.begin(name, rest);
        } else if is_unittest_sum(line) {
            told.is_ours = true;
            told.ends.extend(self.passed());
        } else if let Some(waiting) = self.0.take() {
            self.go_on(waiting, line, is_cut, &mut told);
        }
        told
    }

    /// Forgets the test, because its end can have been in a line that nobody could read. Says
    /// whether there was one.
    pub fn lose(&mut self) -> bool {
        self.0.take().is_some()
    }

    /// Whether it ends with a test that may have passed.
    pub fn is_unsure(&self) -> bool {
        let waiting = self.0.as_ref();
        waiting.is_some_and(|waiting| waiting.at == At::Passed)
    }

    /// The test that passed, now that something else begins.
    fn passed(&mut self) -> Option<(String, TestEnd)> {
        let waiting = self.0.take().filter(|waiting| waiting.at == At::Passed);
        waiting.map(|waiting| (waiting.name, TestEnd::Passed))
    }

    fn begin(&mut self, name: &str, rest: &str) -> Vec<(String, TestEnd)> {
        let (part, end) = match rest.split_once(DOTS) {
            Some((part, end)) => (part, Some(end)),
            None => (rest, None),
        };
        if !part.is_empty() {
            // Its test isn't over, whatever that has written.
            if self.0.as_ref().is_some_and(|waiting| waiting.name == name) {
                self.0 = None;
            }
            // Only a part that didn't pass has a line of its own.
            let end = end.and_then(bad_end);
            let end = end.map(|end| (format!("{name}{part}"), end));
            return end.into_iter().collect();
        }
        let before = self.passed();
        let bad = end.and_then(bad_end);
        if bad.is_none() {
            let at = match end {
                None => At::BeforeText,
                Some(PASS) => At::Passed,
                Some(_) => At::Running,
            };
            self.wait(name, at);
        }
        let bad = bad.map(|end| (name.into(), end));
        before.into_iter().chain(bad).collect()
    }

    fn go_on(&mut self, waiting: Waiting, line: &str, is_cut: bool, told: &mut Told) {
        let Waiting { name, at } = waiting;
        let end = match at {
            At::BeforeText => line.split_once(DOTS).map(|(_, end)| end),
            At::Running | At::Passed => Some(line),
        };
        if let Some(bad) = end.and_then(bad_end) {
            told.is_ours = at == At::BeforeText;
            // The setup of the next class can fail in the same words. Those that failed are
            // listed below with their names.
            if (at, bad) != (At::Passed, TestEnd::Failed) {
                told.ends.push((name, bad));
            }
            return;
        }
        let at = match (at, end) {
            // The text of a test has the dots behind it, so there was none.
            (At::BeforeText, None) if !is_cut => return,
            // A text can have dots too.
            (At::BeforeText, Some(PASS)) => {
                told.is_ours = true;
                At::Passed
            }
            (At::Running, Some("ok")) => return,
            (At::Passed, _) => At::Passed,
            _ => At::Running,
        };
        self.wait(&name, at);
    }

    fn wait(&mut self, name: &str, at: At) {
        self.0 = Some(Waiting {
            name: name.into(),
            at,
        });
    }
}

/// Behind the dots.
const PASS: &str = " ok";

/// `Ran 12 tests in 0.003s`, the first line after all tests and failures.
pub fn is_unittest_sum(line: &str) -> bool {
    let sum = line.trim().strip_prefix("Ran ");
    let sum = sum.and_then(|sum| sum.split_once(" test"));
    sum.is_some_and(|(count, rest)| count.parse::<u32>().is_ok() && rest.contains(" in "))
}

/// `test_adds (tests.test_money.TestMoney.test_adds)` at the start of a line, and what comes
/// behind it.
fn named(line: &str) -> Option<(&str, &str)> {
    let (test, rest) = line.split_once(" (")?;
    let (place, _) = rest.split_once(')')?;
    // `node (20.11.0)` is none.
    let is_word = |text: &str| {
        let mut letters = text.chars();
        !text.is_empty()
            && !text.starts_with(|c: char| c.is_ascii_digit())
            && letters.all(|c| c.is_alphanumeric() || c == '_')
    };
    let mut parts = place.split('.');
    // A class can be made in a function.
    let is_place = place.contains('.') && parts.all(|part| is_word(part) || part == "<locals>");
    (is_word(test) && is_place).then(|| line.split_at(test.len() + place.len() + " ()".len()))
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
