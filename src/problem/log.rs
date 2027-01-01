//! The last errors in the engine's log, only with their places in the code.
//!
//! The messages can have paths, names and answers of services in them. With the version,
//! the place tells a developer which message it was. The engine goes on after an update,
//! and the log has entries of engines from before, so each error needs its own version.

use std::io;

use jiff::Timestamp;

use super::build::Build;
use super::{Part, Words};
use crate::cli::VERSION;
use crate::crash::Place;
use crate::engine::log::{BUILD_FILES, CRASH, CRASH_FILE, ENGINE, GOES_ON, STARTED};
use crate::paths::Paths;
use crate::running_engine::log::{Recent, recent};

pub(super) const TITLE: &str = "Last errors of the engine";
const NO_LOG: &str = "there is no log yet";
/// The newest ones say the most.
const MOST: usize = 20;

pub(super) fn part(paths: &Paths) -> Part {
    match recent(&paths.log_dir) {
        Ok(files) if files.is_empty() => Part::only(TITLE, NO_LOG),
        Ok(files) => read(&files, VERSION),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Part::only(TITLE, NO_LOG),
        Err(error) => Part::only(TITLE, Words::unread(error.kind())),
    }
}

/// The same trouble at the same place in the same build, however often.
struct Trouble {
    kind: &'static str,
    place: Place,
    build: Option<Build>,
    last: Timestamp,
    count: usize,
}

enum Line {
    Trouble(Trouble),
    /// This build has written what follows, or one that isn't known.
    Build(Option<Build>),
    /// Nothing went wrong.
    Quiet,
    /// The rest of a message, which can hold anything.
    More,
    Unknown,
}

/// `mine` is the version that the report has at its start.
fn read(files: &[Recent], mine: &str) -> Part {
    let mut all: Vec<Trouble> = Vec::new();
    let mut unknown = 0_usize;
    let mut build = None;
    let lines = files.iter().flat_map(|file| {
        // Another engine may have started in what is missing.
        let start = file.is_cut.then_some(Line::Build(None));
        start.into_iter().chain(file.text.lines().map(line_of))
    });
    for line in lines {
        match line {
            Line::Build(new) => build = new,
            Line::Trouble(new) => {
                let new = Trouble {
                    build: build.clone(),
                    ..new
                };
                let same = |old: &Trouble| {
                    (old.kind, &old.place, &old.build) == (new.kind, &new.place, &new.build)
                };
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
    let mine = Build::read(mine);
    for trouble in all.iter().rev().take(MOST) {
        part.lines.push(trouble.words(mine.as_ref()));
    }
    if older > 0 {
        part.say("Older ones that are left out", Words::of(&[&older]));
    }
    let is_cut = files.iter().any(|file| file.is_cut);
    if all.is_empty() && unknown == 0 && !is_cut {
        part.lines
            .push("none in the last two files of the log".into());
    }
    if unknown > 0 {
        part.say("Lines that couldn't be read", Words::of(&[&unknown]));
    }
    if is_cut {
        let why = "The log is long, so only its newest lines were read";
        part.lines.push(why.into());
    }
    part
}

impl Trouble {
    /// Names the build if it isn't `mine`: there, the place may be another line.
    fn words(&self, mine: Option<&Build>) -> Words {
        let at = Words::time(self.last);
        let mut parts = vec![at, Words::of(&[&self.kind, &" at ", &self.place])];
        if self.count > 1 {
            parts.push(Words::of(&[&self.count, &" times"]));
        }
        match &self.build {
            None => parts.push("from a version that isn't known".into()),
            Some(build) if mine != Some(build) => {
                parts.push(Words::of(&[&"from version ", build]));
            }
            Some(_) => {}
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
        "INFO" => return Some(build_of(rest).unwrap_or(Line::Quiet)),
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
        build: None,
        last,
        count: 1,
    }))
}

/// Which build goes on from here, if the entry is about that.
fn build_of(entry: &str) -> Option<Line> {
    let (place, message) = place_and_message(entry)?;
    let is_ours = BUILD_FILES.iter().any(|file| place.is_in(file));
    let rest = message.strip_prefix(ENGINE).filter(|_| is_ours)?;
    let build = rest.strip_suffix(STARTED).or(rest.strip_suffix(GOES_ON))?;
    Some(Line::Build(Build::read(build)))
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
    use std::fs;

    use tempfile::TempDir;

    use super::super::tests::{paths, write};
    use super::*;

    const MINE: &str = "0.2.0 (01234567)";

    fn file(text: &str, is_cut: bool) -> Recent {
        let text = text.into();
        Recent { text, is_cut }
    }

    fn lines_of(files: &[Recent]) -> Vec<String> {
        let part = read(files, MINE);
        part.lines.iter().map(ToString::to_string).collect()
    }

    fn start(version: &str) -> String {
        format!("2026-12-01T10:00:00Z  INFO src/engine/lifecycle.rs:85: engine {version} started\n")
    }

    /// Of an engine of this build.
    fn lines(text: &str) -> Vec<String> {
        lines_of(&[file(&(start(MINE) + text), false)])
    }

    const ERROR: &str = "2026-12-01T10:20:00Z ERROR src/a.rs:1: x\n";
    const SHOWN: &str = "2026-12-01 10:20 UTC, error at src/a.rs:1";
    const UNKNOWN: &str =
        "2026-12-01 10:20 UTC, error at src/a.rs:1, from a version that isn't known";

    /// The engine goes on after an update. In its build, the place can be another line.
    #[test]
    fn an_error_of_another_build_names_that_build() {
        let of = |version: &str| lines_of(&[file(&(start(version) + ERROR), false)]);
        assert_eq!(of(MINE), [SHOWN]);
        for other in ["0.2.0 (76543210)", "0.1.9 (01234567)", "0.2.0"] {
            assert_eq!(of(other), [format!("{SHOWN}, from version {other}")]);
        }
        for odd in ["secret", "0.2.0 (secret)", "0.2.0 (01234567) secret"] {
            assert_eq!(of(odd), [UNKNOWN], "{odd}");
        }
    }

    #[test]
    fn the_same_error_of_two_builds_is_shown_for_each() {
        let text = start("0.1.0") + ERROR + ERROR + &start(MINE) + ERROR;
        assert_eq!(
            lines_of(&[file(&text, false)]),
            [SHOWN, &format!("{SHOWN}, 2 times, from version 0.1.0")]
        );
    }

    #[test]
    fn a_build_that_the_log_does_not_tell_is_not_guessed() {
        assert_eq!(lines_of(&[file(ERROR, false)]), [UNKNOWN]);
        // Only the engine itself says it, and only about itself.
        let other = start(MINE).replace("lifecycle", "secret");
        assert_eq!(lines_of(&[file(&(other + ERROR), false)]), [UNKNOWN]);
        let other = start(MINE).replace("started", "stopped");
        assert_eq!(lines_of(&[file(&(other + ERROR), false)]), [UNKNOWN]);
    }

    #[test]
    fn a_build_counts_in_the_next_file_unless_something_is_missing_between() {
        let first = || file(&start(MINE), false);
        assert_eq!(lines_of(&[first(), file(ERROR, false)]), [SHOWN]);
        let left_out = "The log is long, so only its newest lines were read";
        assert_eq!(lines_of(&[first(), file(ERROR, true)]), [UNKNOWN, left_out]);
    }

    /// Cargo builds a package from a registry with whole paths.
    #[test]
    fn an_engine_from_a_registry_is_known_too() {
        let from = |package: &str| {
            let folder = format!("/home/secret/.cargo/registry/src/index/{package}/src/");
            let crash = "2026-12-01T10:20:00Z ERROR src/engine/lifecycle.rs:9: \
                         something went wrong at src/a.rs:7:5\n";
            let text = (start(MINE) + crash).replace("src/", &folder);
            lines_of(&[file(&text, false)])
        };
        let shown = "2026-12-01 10:20 UTC, crash at src/a.rs:7";
        assert_eq!(from("cruisectl-0.2.0"), [shown]);
        // Another package can have a file with the same name.
        let other = "2026-12-01 10:20 UTC, error at other-0.2.0/src/engine/lifecycle.rs:9, \
                     from a version that isn't known";
        assert_eq!(from("other-0.2.0"), [other]);
    }

    #[test]
    fn an_engine_that_goes_on_the_next_day_says_its_build_too() {
        let goes_on = start(MINE)
            .replace("started", "goes on")
            .replace("lifecycle", "log");
        assert_eq!(lines_of(&[file(&(goes_on + ERROR), false)]), [SHOWN]);
    }

    #[test]
    fn an_error_is_shown_with_its_place_but_without_its_message() {
        let text = "\
2026-12-01T10:20:30.123456Z  INFO src/engine/lifecycle.rs:85: engine 0.2.0 (01234567) started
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
            ["Lines that couldn't be read: 1"]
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
        assert_eq!(lines(text), ["Lines that couldn't be read: 4"]);
        assert_eq!(lines(""), ["none in the last two files of the log"]);
    }

    #[test]
    fn a_log_without_a_file_is_not_there_yet() {
        let folder = TempDir::new().expect("temp dir");
        let paths = paths(folder.path());
        let said = || part(&paths).to_string();
        assert!(said().contains("\n- there is no log yet\n"), "{}", said());

        fs::create_dir_all(&paths.log_dir).expect("create");
        assert!(said().contains("\n- there is no log yet\n"), "{}", said());
    }

    /// The error at the start isn't seen any more.
    #[test]
    fn a_log_that_is_not_read_as_a_whole_says_so() {
        let folder = TempDir::new().expect("temp dir");
        let paths = paths(folder.path());
        let error = "2026-12-01T10:20:00Z ERROR src/a.rs:1: x\n";
        let quiet = "2026-12-01T10:20:00Z  INFO src/a.rs:2: x\n".repeat(40_000);
        let log = paths.log_dir.join("engine-2026-12-01.log");
        let said = || {
            let part = part(&paths);
            let lines: Vec<_> = part.lines.iter().map(ToString::to_string).collect();
            lines
        };
        let left_out = "The log is long, so only its newest lines were read";

        write(&log, &format!("{error}{quiet}"));
        assert_eq!(said(), [left_out]);

        write(&log, &format!("{quiet}{error}"));
        assert_eq!(said(), [UNKNOWN, left_out]);

        // A short one after it doesn't make up for that.
        write(&log, &format!("{error}{quiet}"));
        let next = paths.log_dir.join("engine-2026-12-02.log");
        write(&next, "2026-12-02T10:20:00Z  INFO src/a.rs:2: x\n");
        assert_eq!(said(), [left_out]);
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
