//! The last errors in the engine's log, only with their places in the code.
//!
//! The messages can have paths, names and answers of services in them. With the version,
//! the place tells a developer which message it was.

use std::io;

use jiff::Timestamp;

use super::place::Place;
use super::{Part, Words};
use crate::engine::log::{CRASH, CRASH_FILE, recent};
use crate::paths::Paths;

pub(super) const TITLE: &str = "Last errors of the engine";
/// The newest ones say the most.
const MOST: usize = 20;

pub(super) fn part(paths: &Paths) -> Part {
    match recent(&paths.log_dir) {
        Ok(text) => read(&text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            Part::only(TITLE, "there is no log yet")
        }
        Err(error) => Part::only(TITLE, Words::unread(error.kind())),
    }
}

/// The same trouble at the same place, however often.
struct Trouble {
    kind: &'static str,
    place: Place,
    last: Timestamp,
    count: usize,
}

enum Line {
    Trouble(Trouble),
    /// Nothing went wrong.
    Quiet,
    /// The rest of a message, which can hold anything.
    More,
    Unknown,
}

fn read(text: &str) -> Part {
    let mut all: Vec<Trouble> = Vec::new();
    let mut unknown = 0_usize;
    for line in text.lines() {
        match line_of(line) {
            Line::Trouble(new) => {
                let same = |old: &Trouble| old.kind == new.kind && old.place == new.place;
                // At the end, so that the newest is the last.
                let count = all.iter().position(same).map(|at| all.remove(at).count);
                let count = count.unwrap_or(0) + 1;
                all.push(Trouble { count, ..new });
            }
            Line::Quiet | Line::More => {}
            Line::Unknown => unknown += 1,
        }
    }
    let mut part = Part::new(TITLE);
    let older = all.len().saturating_sub(MOST);
    for trouble in all.iter().rev().take(MOST) {
        part.lines.push(trouble.words());
    }
    if older > 0 {
        part.say("Older ones that are left out", Words::of(&[&older]));
    }
    if all.is_empty() {
        part.lines
            .push("none in the last two files of the log".into());
    }
    if unknown > 0 {
        part.say("Lines that couldn't be read", Words::of(&[&unknown]));
    }
    part
}

impl Trouble {
    fn words(&self) -> Words {
        let at = Words::time(self.last);
        let mut parts = vec![at, Words::of(&[&self.kind, &" at ", &self.place])];
        if self.count > 1 {
            parts.push(Words::of(&[&self.count, &" times"]));
        }
        Words::list(&parts)
    }
}

fn line_of(line: &str) -> Line {
    if line.is_empty() || line.starts_with(' ') {
        return Line::More;
    }
    entry(line).unwrap_or(Line::Unknown)
}

/// An entry begins with its time, its level and its place in the code.
fn entry(line: &str) -> Option<Line> {
    let (time, rest) = line.split_once(' ')?;
    let last = time.parse().ok()?;
    let (level, rest) = rest.trim_start().split_once(' ')?;
    let kind = match level {
        "ERROR" => "error",
        "WARN" => "warning",
        "INFO" => return Some(Line::Quiet),
        _ => return None,
    };
    let (place, message) = place_and_message(rest)?;
    let crash = message
        .strip_prefix(CRASH)
        .filter(|_| place.is_in(CRASH_FILE));
    let (kind, place) = match crash.map(Place::read) {
        None => (kind, place),
        Some(Some(place)) => ("crash", place),
        Some(None) => return None,
    };
    Some(Line::Trouble(Trouble {
        kind,
        place,
        last,
        count: 1,
    }))
}

fn place_and_message(text: &str) -> Option<(Place, &str)> {
    // The first one, since the message could have another.
    let end = text.find(".rs:")? + ".rs:".len();
    let digits = text[end..].find(|c: char| !c.is_ascii_digit())?;
    let (place, message) = text.split_at(end + digits);
    let message = message.strip_prefix(": ")?;
    Some((Place::read(place)?, message))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        read(text).lines.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn an_error_is_shown_with_its_place_but_without_its_message() {
        let text = "\
2026-12-01T10:20:30.123456Z  INFO src/engine/lifecycle.rs:85: engine 0.1.0 started
2026-12-01T10:21:30.123456Z  WARN src/jira/board.rs:174: the board of Secret is odd
2026-12-01T10:22:30.123456Z ERROR /home/secret/.cargo/registry/src/i/h2-1.0.0/src/a.rs:9: secret
";
        assert_eq!(
            lines(text),
            [
                "2026-12-01 10:22 UTC, error at h2-1.0.0/src/a.rs:9",
                "2026-12-01 10:21 UTC, warning at src/jira/board.rs:174",
            ]
        );
    }

    #[test]
    fn the_same_error_is_shown_once_with_its_number() {
        let text = "\
2026-12-01T10:20:00Z  WARN src/a.rs:1: one
2026-12-01T10:21:00Z  WARN src/b.rs:1: other
2026-12-01T10:22:00Z  WARN src/a.rs:1: two
2026-12-01T10:23:00Z ERROR src/a.rs:1: another level
";
        assert_eq!(
            lines(text),
            [
                "2026-12-01 10:23 UTC, error at src/a.rs:1",
                "2026-12-01 10:22 UTC, warning at src/a.rs:1, 2 times",
                "2026-12-01 10:21 UTC, warning at src/b.rs:1",
            ]
        );
    }

    #[test]
    fn a_crash_is_shown_with_the_place_where_it_was() {
        let crash = |file: &str, place: &str| {
            lines(&format!(
                "2026-12-01T10:20:00Z ERROR {file}:9: something went wrong at {place}\n"
            ))
        };

        assert_eq!(
            crash("src/engine/lifecycle.rs", "src/domain/rich.rs:7:5"),
            ["2026-12-01 10:20 UTC, crash at src/domain/rich.rs:7"]
        );
        assert_eq!(
            crash("src/engine/lifecycle.rs", "secret"),
            [
                "none in the last two files of the log",
                "Lines that couldn't be read: 1"
            ]
        );
        assert_eq!(
            crash("src/jira/board.rs", "src/secret.rs:7:5"),
            ["2026-12-01 10:20 UTC, error at src/jira/board.rs:9"]
        );
    }

    /// Such as those of a version that didn't write the place.
    #[test]
    fn lines_that_are_no_entries_are_only_counted() {
        let text = "\
2026-12-01T10:20:00Z  WARN the secret is odd
2026-12-01T10:20:00Z  WARN a secret at src/a.rs:5: odd
2026-12-01T10:20:00Z SECRET src/a.rs:5: odd
secret
 2026-12-01T10:20:00Z  WARN src/secret.rs:5: the rest of a message
";
        let expected = [
            "none in the last two files of the log",
            "Lines that couldn't be read: 4",
        ];
        assert_eq!(lines(text), expected);
    }

    #[test]
    fn only_the_newest_are_shown_and_the_others_counted() {
        let line = |at: usize| format!("2026-12-01T10:{at}:00Z  WARN src/a.rs:{at}: x\n");
        let text: String = (10..35).map(line).collect();

        let lines = lines(&text);

        assert_eq!(lines.len(), MOST + 1);
        assert_eq!(lines[0], "2026-12-01 10:34 UTC, warning at src/a.rs:34");
        assert_eq!(lines[MOST], "Older ones that are left out: 5");
    }
}
