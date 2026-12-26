//! What our tests said about the files of a work, as it is kept.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::outside::Tested;
use crate::agent::TestStop;
use crate::clean::{clean, clean_lines};
use crate::domain::pr_text::TestsRun;
use crate::domain::work::{SeenTests, TestsEnd, Tree};
use crate::store::{Loaded, Note};

/// There is only one for each work: the last one counts.
const ID: &str = "tests";
const VERSION: u32 = 1;
/// In bytes, of what the user sees of it.
const MOST_OUTPUT: usize = 64 * 1024;
/// In bytes, for a reviewer.
const MOST_NAMES: usize = 64 * 1024;

#[derive(Serialize, Deserialize)]
struct Kept {
    tree: Tree,
    /// `None` if the settings named none, so nobody has tested anything.
    command: Option<String>,
    /// `None` without a command.
    passed: Option<bool>,
    is_time_up: bool,
    code: Option<i32>,
    output: String,
    /// The tests that passed, by their names.
    names: Vec<String>,
    /// Those that were left out. `None` if nobody knows all of them.
    #[serde(default)]
    skipped: Option<Vec<String>>,
    blocked: Vec<String>,
    is_memory_open: bool,
    at: Timestamp,
}

pub(super) fn note(tested: &Tested, at: Timestamp) -> Note {
    let nothing = Kept {
        tree: tested.tree.clone(),
        command: None,
        passed: None,
        is_time_up: false,
        code: None,
        output: String::new(),
        names: Vec::new(),
        skipped: None,
        blocked: Vec::new(),
        is_memory_open: false,
        at,
    };
    let kept = match tested.run.clone() {
        None => nothing,
        Some(run) => Kept {
            passed: Some(run.has_passed()),
            command: Some(run.command),
            is_time_up: run.end.how == TestStop::TimeUp,
            code: run.end.code,
            output: run.end.output,
            names: run.end.passed,
            skipped: run.end.skipped,
            blocked: run.end.blocked,
            is_memory_open: run.end.is_memory_open,
            ..nothing
        },
    };
    Note {
        id: ID.into(),
        version: VERSION,
        json: json!(kept),
    }
}

/// What is known about the tests of these files. A run on others says nothing about them.
pub(super) fn state(notes: &Loaded<Note>, files: Option<&Tree>) -> TestsRun {
    let note = notes.items.iter().find(|note| note.id == ID);
    let note = note.filter(|note| note.version == VERSION);
    let kept = note.and_then(|note| serde_json::from_value::<Kept>(note.json.clone()).ok());
    match kept.filter(|kept| Some(&kept.tree) == files) {
        Some(Kept { command: None, .. }) => TestsRun::NoCommand,
        Some(Kept {
            passed: Some(true), ..
        }) => TestsRun::Passed,
        _ => TestsRun::Unknown,
    }
}

/// What the last run said, for a reviewer of exactly these files. `None` if it was about
/// others, or if nobody can read it.
pub(super) fn said_about(notes: &Loaded<Note>, files: &Tree) -> Option<Value> {
    let note = notes.items.iter().find(|note| note.id == ID)?;
    let note = (note.version == VERSION).then(|| note.json.clone())?;
    let kept: Kept = serde_json::from_value(note).ok()?;
    if kept.tree != *files {
        return None;
    }
    let mut size = 0;
    let fits = |name: &&String| {
        size += name.len();
        size <= MOST_NAMES
    };
    let names: Vec<&String> = kept.names.iter().take_while(fits).collect();
    Some(json!({
        "command": kept.command,
        "passed": kept.passed,
        "names": names,
        "more_names": kept.names.len() - names.len(),
    }))
}

/// What our own tests say about single tests.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Named {
    Passed {
        names: Vec<String>,
        /// `None` if nobody knows all of them.
        skipped: Option<Vec<String>>,
    },
    /// They ran and didn't pass.
    Failed,
    /// The settings name no command.
    NoCommand,
    /// Nobody has run them on these files.
    NotRun,
    Unread,
}

/// The tests that the last run on exactly these files has named.
pub(super) fn named(notes: &Loaded<Note>, files: &Tree) -> Named {
    match last(notes) {
        Err(()) => Named::Unread,
        Ok(Some(kept)) if kept.tree == *files => match kept.passed {
            None => Named::NoCommand,
            Some(false) => Named::Failed,
            Some(true) => Named::Passed {
                names: kept.names,
                skipped: kept.skipped,
            },
        },
        Ok(_) => Named::NotRun,
    }
}

/// The last run. An error means that nobody can read what it said.
fn last(notes: &Loaded<Note>) -> Result<Option<Kept>, ()> {
    let Some(note) = notes.items.iter().find(|note| note.id == ID) else {
        // It can be the one that couldn't be read.
        return if notes.problems.is_empty() {
            Ok(None)
        } else {
            Err(())
        };
    };
    if note.version != VERSION {
        return Err(());
    }
    serde_json::from_value(note.json.clone()).map_err(drop)
}

/// The last run, for the user. An error means the same as in [`failure`].
pub(super) fn seen(notes: &Loaded<Note>) -> Result<Option<SeenTests>, ()> {
    let Some(kept) = last(notes)? else {
        return Ok(None);
    };
    let how = match (kept.passed, kept.code) {
        (None, _) => TestsEnd::NotRun,
        (Some(true), _) => TestsEnd::Passed,
        _ if kept.is_time_up => TestsEnd::TimeUp,
        (_, Some(code)) => TestsEnd::Code(code),
        (_, None) => TestsEnd::Signal,
    };
    Ok(Some(SeenTests {
        command: kept.command.as_deref().map(clean),
        how,
        output: clean_lines(end_of(&kept.output, MOST_OUTPUT)),
        blocked: kept.blocked.iter().map(|text| clean(text)).collect(),
        is_memory_open: kept.is_memory_open,
        at: kept.at,
    }))
}

/// At most so many bytes from the end.
fn end_of(text: &str, most: usize) -> &str {
    let from = text.len().saturating_sub(most);
    let from = (from..=text.len()).find(|at| text.is_char_boundary(*at));
    &text[from.unwrap_or(0)..]
}

/// How the last run failed, for the agent that has to repair it. An error means that
/// nobody can read what it said.
pub(super) fn failure(notes: &Loaded<Note>) -> Result<Option<Value>, ()> {
    let failed = last(notes)?.filter(|kept| kept.passed == Some(false));
    let Some(kept) = failed else {
        return Ok(None);
    };
    let how = match kept.code {
        _ if kept.is_time_up => "It took too long and was ended".into(),
        Some(code) => format!("It ended with the code {code}"),
        None => "A signal ended it".into(),
    };
    Ok(Some(json!({
        "command": kept.command,
        "how": how,
        "output": kept.output,
        "blocked": kept.blocked,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::TestEnd;
    use crate::domain::fixtures::at;
    use crate::engine::works::outside::TestRun;

    fn kept(end: Option<(TestStop, i32)>) -> Loaded<Note> {
        let run = end.map(|(how, code)| TestRun {
            command: "just test".into(),
            end: TestEnd {
                how,
                code: Some(code),
                output: String::new(),
                passed: vec!["pays".into()],
                skipped: Some(vec!["refunds".into()]),
                is_memory_open: false,
                blocked: Vec::new(),
            },
        });
        let tree = Tree("now".into());
        Loaded {
            items: vec![note(&Tested { tree, run }, at(1))],
            problems: Vec::new(),
        }
    }

    /// Colleagues trust what a pull request says about the tests.
    #[test]
    fn only_a_run_on_the_same_files_says_that_the_tests_passed() {
        let (now, before) = (Tree("now".into()), Tree("before".into()));
        let passed = kept(Some((TestStop::Ended, 0)));
        assert_eq!(state(&passed, Some(&now)), TestsRun::Passed);
        assert_eq!(state(&passed, Some(&before)), TestsRun::Unknown);
        assert_eq!(state(&passed, None), TestsRun::Unknown);
        for end in [(TestStop::Ended, 1), (TestStop::TimeUp, 0)] {
            assert_eq!(state(&kept(Some(end)), Some(&now)), TestsRun::Unknown);
        }
        assert_eq!(state(&kept(None), Some(&now)), TestsRun::NoCommand);
        assert_eq!(state(&kept(None), Some(&before)), TestsRun::Unknown);

        let mut newer = passed;
        newer.items[0].version += 1;
        assert_eq!(state(&newer, Some(&now)), TestsRun::Unknown);
        newer.items.clear();
        assert_eq!(state(&newer, Some(&now)), TestsRun::Unknown);
    }

    /// Notes of an older version don't say which tests were left out.
    #[test]
    fn single_tests_are_known_from_a_run_on_the_same_files() {
        let (now, before) = (Tree("now".into()), Tree("before".into()));
        let mut passed = kept(Some((TestStop::Ended, 0)));
        let names = |skipped| Named::Passed {
            names: vec!["pays".into()],
            skipped,
        };
        assert_eq!(named(&passed, &now), names(Some(vec!["refunds".into()])));
        assert_eq!(named(&passed, &before), Named::NotRun);
        for end in [(TestStop::Ended, 1), (TestStop::TimeUp, 0)] {
            assert_eq!(named(&kept(Some(end)), &now), Named::Failed);
        }
        assert_eq!(named(&kept(None), &now), Named::NoCommand);

        let old = passed.items[0].json.as_object_mut().expect("an object");
        old.remove("skipped");
        assert_eq!(named(&passed, &now), names(None));
        passed.items[0].version += 1;
        assert_eq!(named(&passed, &now), Named::Unread);
        passed.items.clear();
        assert_eq!(named(&passed, &now), Named::NotRun);
        passed.problems.push("a line can't be read".into());
        assert_eq!(named(&passed, &now), Named::Unread);
    }

    /// The rest is counted, so that nobody takes a test for missing.
    #[test]
    fn a_reviewer_gets_only_so_many_names_of_tests() {
        let tree = Tree("t1".into());
        let run = None;
        let tested = Tested {
            tree: tree.clone(),
            run,
        };
        let mut note = note(&tested, Timestamp::UNIX_EPOCH);
        let name = "a".repeat(1024);
        note.json["names"] = json!(vec![name.clone(); 70]);
        let notes = Loaded {
            items: vec![note],
            problems: Vec::new(),
        };

        let said = said_about(&notes, &tree).expect("it is about these files");

        assert_eq!(said["names"], json!(vec![name; 64]));
        assert_eq!(said["more_names"], 6);
    }
}
