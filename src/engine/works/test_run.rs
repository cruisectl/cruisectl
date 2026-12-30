//! What our tests said about the files of a work, as it is kept.

use std::collections::HashSet;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::outside::{TestRun, Tested};
use crate::agent::{TestStop, is_unittest_sum, names_of_passed};
use crate::clean::{clean, clean_code, clean_lines};
use crate::domain::pr_text::TestsRun;
use crate::domain::proof::Written;
use crate::domain::work::{OutOfMemory, SeenTests, TestsEnd, Tree};
use crate::github::failing_row;
use crate::store::{Loaded, Note};

/// There is only one for each work: the last one counts.
const ID: &str = "tests";
/// The same for the setup of the work folder.
const SETUP: &str = "setup";
const VERSION: u32 = 1;
/// In bytes, of what the user sees of it.
const MOST_OUTPUT: usize = 64 * 1024;
/// In bytes, for a reviewer.
const MOST_NAMES: usize = 64 * 1024;

/// Older notes don't say it, since there was no setup.
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
enum What {
    #[default]
    Tests,
    /// It has failed, so the tests didn't run.
    Setup,
}

#[derive(Serialize, Deserialize)]
struct Kept {
    tree: Tree,
    /// `None` if the settings named none, so nobody has tested anything.
    command: Option<String>,
    #[serde(default)]
    what: What,
    /// `None` without a command.
    passed: Option<bool>,
    is_time_up: bool,
    code: Option<i32>,
    output: String,
    /// Only in older notes: the tests that passed, by their names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    names: Vec<String>,
    /// All that the output names, however they ended.
    #[serde(default)]
    tests: Vec<Written>,
    /// Whether nothing is missing in `tests`.
    #[serde(default)]
    is_whole: bool,
    blocked: Vec<String>,
    is_memory_open: bool,
    /// Then it has failed, but that says nothing about the files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    out_of_memory: Option<OutOfMemory>,
    at: Timestamp,
}

pub(super) fn note(tested: &Tested, at: Timestamp) -> Note {
    Note {
        id: ID.into(),
        version: VERSION,
        json: json!(keep(tested.tree.clone(), tested.run.clone(), at)),
    }
}

/// Of the setup in the work folder, before the first agent.
pub(super) fn setup_note(run: TestRun, at: Timestamp) -> Note {
    Note {
        id: SETUP.into(),
        version: VERSION,
        json: json!(keep(nowhere(), Some(run), at)),
    }
}

/// It is about no files in particular.
fn nowhere() -> Tree {
    Tree(String::new())
}

/// For the question to the user, who sees the output below it. `left` is what else is wrong
/// in the folder since then, and `to_know` is in whole sentences.
pub(in crate::engine) fn why_not_set_up(
    run: &TestRun,
    left: Option<String>,
    to_know: Option<String>,
) -> String {
    let why = match (run.end.how, run.end.code) {
        (TestStop::TimeUp, _) => "your setup took too long. If it needs more time, raise \
             \"setup_minutes\" in your settings"
            .into(),
        (TestStop::OutOfMemory(full), _) => out_of_memory(run, full),
        (_, Some(code)) => format!("your setup failed with exit code {code}"),
        (_, None) => "your setup was ended from outside".into(),
    };
    with_more(why, left, to_know)
}

/// Why a run of the tests, or the setup before them, says nothing about the files. For the
/// question to the user.
pub(super) fn why_not_known(run: &TestRun) -> Option<String> {
    match run.end.how {
        TestStop::OutOfMemory(full) => Some(out_of_memory(run, full)),
        _ => None,
    }
}

/// Why a trial says nothing about the app. For the question to the user.
pub fn why_app_not_known(full: OutOfMemory) -> String {
    let advice = full.advice("They");
    let of_code = maybe_of_code(full);
    format!(
        "the memory ran out while the app and its agent ran, so nobody knows whether the app \
         works. {advice}{of_code}"
    )
}

/// More memory would not help then, and only the user can see that.
fn maybe_of_code(full: OutOfMemory) -> &'static str {
    match full {
        OutOfMemory::Own { .. } | OutOfMemory::OwnOrShared { .. } => {
            ". If the code itself takes too much, tell the agent"
        }
        OutOfMemory::Shared => "",
    }
}

fn out_of_memory(run: &TestRun, full: OutOfMemory) -> String {
    if run.is_setup {
        let advice = full.advice("It");
        return format!("the memory ran out during your setup. {advice}");
    }
    let advice = full.advice("They");
    let of_code = maybe_of_code(full);
    format!(
        "the memory ran out during your tests, so nobody knows whether the code is fine. \
         {advice}{of_code}"
    )
}

/// Without a full stop, as every reason.
pub(super) fn with_more(why: String, left: Option<String>, to_know: Option<String>) -> String {
    let all: Vec<String> = [Some(why), left, to_know].into_iter().flatten().collect();
    all.join(". ").trim_end_matches('.').into()
}

fn keep(tree: Tree, run: Option<TestRun>, at: Timestamp) -> Kept {
    let nothing = Kept {
        tree,
        command: None,
        what: What::Tests,
        passed: None,
        is_time_up: false,
        code: None,
        output: String::new(),
        names: Vec::new(),
        tests: Vec::new(),
        is_whole: false,
        blocked: Vec::new(),
        is_memory_open: false,
        out_of_memory: None,
        at,
    };
    match run {
        None => nothing,
        Some(run) => Kept {
            passed: Some(run.has_passed()),
            command: Some(run.command),
            what: if run.is_setup {
                What::Setup
            } else {
                What::Tests
            },
            is_time_up: run.end.how == TestStop::TimeUp,
            code: run.end.code,
            output: run.end.output,
            tests: run.end.tests,
            is_whole: run.end.is_whole,
            blocked: run.end.blocked,
            is_memory_open: run.end.is_memory_open,
            out_of_memory: match run.end.how {
                TestStop::OutOfMemory(full) => Some(full),
                _ => None,
            },
            ..nothing
        },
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
/// others, if nobody can read it, or if the tests didn't run after a failed setup.
pub(super) fn said_about(notes: &Loaded<Note>, files: &Tree, first: &First) -> Option<Value> {
    let note = notes.items.iter().find(|note| note.id == ID)?;
    let note = (note.version == VERSION).then(|| note.json.clone())?;
    let kept: Kept = serde_json::from_value(note).ok()?;
    if kept.tree != *files || kept.what == What::Setup || kept.out_of_memory.is_some() {
        return None;
    }
    let mut size = 0;
    let fits = |name: &&String| {
        size += name.len();
        size <= MOST_NAMES
    };
    let all = [kept.names, names_of_passed(&kept.tests)].concat();
    // Only the order of a list for a reviewer: a doubtful name goes first all the same.
    let (mut ordered, rest): (Vec<&String>, Vec<&String>) =
        all.iter().partition(|name| first.has(name));
    ordered.extend(rest);
    let names: Vec<&String> = ordered.into_iter().take_while(fits).collect();
    Some(json!({
        "command": kept.command,
        "passed": kept.passed,
        "names": names,
        "more_names": all.len() - names.len(),
    }))
}

/// The words of the tests that a reviewer has to see first: those in the files that the story
/// has changed, in the files that its planned checks name, and the tests that earlier
/// proofs name. The runners write no file with a name, so a name belongs to them if its
/// words, or those of its last part, are all among these.
#[derive(Default)]
pub(super) struct First {
    words: HashSet<String>,
}

impl First {
    pub(super) fn add(&mut self, text: &str) {
        self.words.extend(words(text).map(String::from));
    }

    fn has(&self, name: &str) -> bool {
        let last = name.rsplit_once("::").map_or(name, |(_, last)| last);
        let last = last.rsplit_once(" > ").map_or(last, |(_, last)| last);
        let last = last.rsplit_once(['.', '/']).map_or(last, |(_, last)| last);
        [name, last].into_iter().any(|text| {
            let mut own = words(text).peekable();
            own.peek().is_some() && own.all(|word| self.words.contains(word))
        })
    }
}

/// Numbers are no words: they come from tables and counts.
fn words(text: &str) -> impl Iterator<Item = &str> {
    let words = text.split(|c: char| !(c.is_alphanumeric() || c == '_'));
    words.filter(|word| !word.is_empty() && word.chars().any(|c| !c.is_ascii_digit()))
}

/// What our own tests say about single tests.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Named {
    Ran {
        /// Whether the command ended well. A test can have failed all the same.
        has_passed: bool,
        tests: Vec<Written>,
        /// Whether these are all.
        is_whole: bool,
        /// Whether Python's unittest ran, and only wrote a dot for each test.
        has_dots: bool,
    },
    /// The settings name no command.
    NoCommand,
    /// Nobody has run them on these files.
    NotRun,
    Unread,
}

/// The tests that the last run on exactly these files has named.
pub(super) fn named(notes: &Loaded<Note>, files: &Tree) -> Named {
    match last(notes, ID) {
        Err(()) => Named::Unread,
        Ok(Some(kept)) if kept.out_of_memory.is_some() => Named::NotRun,
        Ok(Some(kept)) if kept.tree == *files && kept.what == What::Tests => match kept.passed {
            None => Named::NoCommand,
            Some(has_passed) => Named::Ran {
                has_passed,
                has_dots: has_dots(&kept),
                tests: kept.tests,
                is_whole: kept.is_whole,
            },
        },
        Ok(_) => Named::NotRun,
    }
}

/// Unittest writes one sign for each test, and says at the end how many there were.
fn has_dots(kept: &Kept) -> bool {
    let is_dots = |line: &str| {
        let line = line.trim();
        line.contains('.') && line.chars().all(|c| ".sxuFE".contains(c))
    };
    let mut lines = kept.output.lines();
    // The sum is the last of the two.
    lines.any(is_dots) && lines.any(is_unittest_sum)
}

/// The last run. An error means that nobody can read what it said.
fn last(notes: &Loaded<Note>, id: &str) -> Result<Option<Kept>, ()> {
    let Some(note) = notes.items.iter().find(|note| note.id == id) else {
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
    Ok(last(notes, ID)?.as_ref().map(show))
}

/// The last setup of the work folder, in the same way.
pub(super) fn seen_setup(notes: &Loaded<Note>) -> Result<Option<SeenTests>, ()> {
    Ok(last(notes, SETUP)?.as_ref().map(show))
}

/// A run that isn't kept, such as that of a setup before an agent in a terminal.
pub fn seen_now(run: TestRun, at: Timestamp) -> SeenTests {
    show(&keep(nowhere(), Some(run), at))
}

fn show(kept: &Kept) -> SeenTests {
    let how = match (kept.passed, kept.out_of_memory, kept.code) {
        (None, ..) => TestsEnd::NotRun,
        (Some(true), ..) => TestsEnd::Passed,
        (_, Some(full), _) => TestsEnd::OutOfMemory(full),
        _ if kept.is_time_up => TestsEnd::TimeUp,
        (.., Some(code)) => TestsEnd::Code(code),
        (.., None) => TestsEnd::Signal,
    };
    let output = clean_lines(end_of(&kept.output, MOST_OUTPUT));
    let has_failed = matches!(how, TestsEnd::Code(_));
    SeenTests {
        command: kept.command.as_deref().map(clean_code),
        is_setup: kept.what == What::Setup,
        how,
        failed_at: has_failed.then(|| failing_row(&output)).flatten(),
        output,
        blocked: kept.blocked.iter().map(|text| clean(text)).collect(),
        is_memory_open: kept.is_memory_open,
        at: kept.at,
    }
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
    let is_failure = |kept: &Kept| kept.passed == Some(false) && kept.out_of_memory.is_none();
    let failed = last(notes, ID)?.filter(is_failure);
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
        "is_setup": kept.what == What::Setup,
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
    use crate::domain::proof::{self, Form};
    use crate::engine::works::outside::TestRun;

    fn pays() -> Written {
        Written {
            form: Form::Cargo,
            name: "pays".into(),
            time: 0,
            end: proof::TestEnd::Failed,
        }
    }

    fn kept(end: Option<(TestStop, i32)>) -> Loaded<Note> {
        let run = end.map(|(how, code)| TestRun {
            command: "just test".into(),
            is_setup: false,
            end: TestEnd {
                how,
                code: Some(code),
                output: String::new(),
                tests: vec![pays()],
                is_whole: true,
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

    /// The tests didn't run then, so nobody may look for the reason in them.
    #[test]
    fn a_failed_setup_is_no_run_of_the_tests() {
        let now = Tree("now".into());
        for (end, how) in [
            ((TestStop::Ended, 1), TestsEnd::Code(1)),
            ((TestStop::TimeUp, 0), TestsEnd::TimeUp),
        ] {
            let mut notes = kept(Some(end));
            let is_setup = |notes: &Loaded<Note>| {
                let seen = seen(notes).expect("readable").expect("a run");
                assert_eq!(seen.how, how);
                let told = failure(notes).expect("readable").expect("it failed");
                assert_eq!(told["is_setup"], json!(seen.is_setup));
                seen.is_setup
            };
            assert!(!is_setup(&notes));
            assert!(said_about(&notes, &now, &First::default()).is_some());
            // As older notes are.
            let old = notes.items[0].json.as_object_mut().expect("an object");
            old.remove("what").expect("what it was");
            assert!(!is_setup(&notes));

            let old = notes.items[0].json.as_object_mut().expect("an object");
            old.insert("what".into(), json!(What::Setup));
            assert!(is_setup(&notes));
            assert_eq!(named(&notes, &now), Named::NotRun);
            assert_eq!(said_about(&notes, &now, &First::default()), None);
            assert_eq!(state(&notes, Some(&now)), TestsRun::Unknown);
        }
    }

    #[test]
    fn a_failed_run_says_where_its_error_stands() {
        let steps = "    Compiling serde v1.0.0\n".repeat(50);
        let error = "error[E0308]: mismatched types\n  --> src/pay.rs:4:5";
        let run = |how, code| {
            let mut notes = kept(Some((how, code)));
            let kept = notes.items[0].json.as_object_mut().expect("an object");
            kept.insert("output".into(), json!(format!("{steps}\n{error}\n")));
            seen(&notes).expect("readable").expect("a run").failed_at
        };
        assert_eq!(run(TestStop::Ended, 101), Some(51));
        assert_eq!(run(TestStop::Ended, 0), None);
        // What it wrote last was about something else.
        assert_eq!(run(TestStop::TimeUp, 0), None);
    }

    /// Neither an agent nor a reviewer may take it for a failure of the code.
    #[test]
    fn a_run_without_enough_memory_says_nothing_about_the_files() {
        let now = Tree("now".into());
        let full = OutOfMemory::Shared;
        let notes = kept(Some((TestStop::OutOfMemory(full), 0)));

        let seen = seen(&notes).expect("readable").expect("a run");
        assert_eq!(seen.how, TestsEnd::OutOfMemory(full));
        assert_eq!(failure(&notes), Ok(None));
        assert_eq!(said_about(&notes, &now, &First::default()), None);
        assert_eq!(named(&notes, &now), Named::NotRun);
        assert_eq!(state(&notes, Some(&now)), TestsRun::Unknown);
    }

    /// An agent can't do anything about what else runs on the computer.
    #[test]
    fn only_what_the_tests_take_themselves_is_for_an_agent() {
        let (most_mb, can_grow) = (8192, true);
        for (full, is_told) in [
            (OutOfMemory::Own { most_mb, can_grow }, true),
            (OutOfMemory::OwnOrShared { most_mb, can_grow }, true),
            (OutOfMemory::Shared, false),
        ] {
            let run = TestRun {
                command: "make test".into(),
                is_setup: false,
                end: TestEnd {
                    how: TestStop::OutOfMemory(full),
                    code: None,
                    output: String::new(),
                    tests: Vec::new(),
                    is_whole: true,
                    is_memory_open: false,
                    blocked: Vec::new(),
                },
            };
            let of_tests = why_not_known(&run).expect("a reason");
            for why in [of_tests, why_app_not_known(full)] {
                assert_eq!(why.contains("tell the agent"), is_told, "{why}");
            }
        }
    }

    /// Whoever reads it has to see what really ran.
    #[test]
    fn a_command_is_shown_as_it_is() {
        let mut run = TestRun {
            command: "cd web\nnpm\u{202e} ci".into(),
            is_setup: true,
            end: TestEnd {
                how: TestStop::Ended,
                code: Some(1),
                output: String::new(),
                tests: Vec::new(),
                is_whole: true,
                is_memory_open: false,
                blocked: Vec::new(),
            },
        };
        let shown = seen_now(run.clone(), at(1)).command;
        assert_eq!(shown.as_deref(), Some("cd web\nnpm<U+202E> ci"));
        run.command = "make".into();
        assert_eq!(seen_now(run, at(1)).command.as_deref(), Some("make"));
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

    #[test]
    fn unittest_without_names_is_noticed() {
        let has_dots = |output: &str| {
            let mut kept = kept(Some((TestStop::Ended, 0)));
            let note = kept.items[0].json.as_object_mut().expect("an object");
            note.insert("output".into(), json!(output));
            let Named::Ran { has_dots, .. } = named(&kept, &Tree("now".into())) else {
                panic!("it ran");
            };
            has_dots
        };
        let sum = "..s\n-----\nRan 3 tests in 0.003s\n\nOK (skipped=1)";
        assert!(has_dots(sum));
        assert!(has_dots("paid.\n.\nRan 2 tests in 0.003s"));
        for other in [
            "3 passed in 0.12s",
            "Ran all tests in 3s",
            "Ran 3 tests.",
            "...\nRan 3 tests.",
            "Ran 3 tests in 0.003s\n...",
            "test_a (a.B.test_a) ... ok\n\n-----\nRan 1 test in 0.003s",
            // With `-v`, but each test has written something itself.
            "test_a (a.B.test_a) ... paid\nok\n-----\nRan 1 test in 0.003s",
            "",
        ] {
            assert!(!has_dots(other), "{other}");
        }
    }

    /// Notes of an older version only name those that passed, and not how they are written.
    #[test]
    fn single_tests_are_known_from_a_run_on_the_same_files() {
        let (now, before) = (Tree("now".into()), Tree("before".into()));
        let mut passed = kept(Some((TestStop::Ended, 0)));
        let ran = |has_passed| Named::Ran {
            has_passed,
            tests: vec![pays()],
            is_whole: true,
            has_dots: false,
        };
        assert_eq!(named(&passed, &now), ran(true));
        assert_eq!(named(&passed, &before), Named::NotRun);
        for end in [(TestStop::Ended, 1), (TestStop::TimeUp, 0)] {
            assert_eq!(named(&kept(Some(end)), &now), ran(false));
        }
        assert_eq!(named(&kept(None), &now), Named::NoCommand);

        let old = passed.items[0].json.as_object_mut().expect("an object");
        old.remove("tests");
        old.remove("is_whole");
        old.insert("names".into(), json!(["pays"]));
        let unknown = Named::Ran {
            has_passed: true,
            tests: Vec::new(),
            is_whole: false,
            has_dots: false,
        };
        assert_eq!(named(&passed, &now), unknown);
        let said = said_about(&passed, &now, &First::default()).expect("it is about these files");
        assert_eq!(said["names"], json!(["pays"]));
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

        let said = said_about(&notes, &tree, &First::default()).expect("it is about these files");

        assert_eq!(said["names"], json!(vec![name; 64]));
        assert_eq!(said["more_names"], 6);
    }

    #[test]
    fn names_of_tests_in_changed_files_come_first_within_the_limit() {
        let tree = Tree("t1".into());
        let tested = Tested {
            tree: tree.clone(),
            run: None,
        };
        let mut note = note(&tested, Timestamp::UNIX_EPOCH);
        let filler = "a".repeat(1024);
        let mut names = vec![filler; 70];
        names.insert(69, "shop::money::pays_late".into());
        names.push("adds money".into());
        note.json["names"] = json!(names);
        let notes = Loaded {
            items: vec![note],
            problems: Vec::new(),
        };
        let mut first = First::default();
        first.add("#[test]\nfn pays_late() {}\n it('adds money', () => {})");

        let said = said_about(&notes, &tree, &first).expect("it is about these files");

        assert_eq!(said["names"][0], "shop::money::pays_late");
        assert_eq!(said["names"][1], "adds money");
        let shown = said["names"].as_array().expect("a list").len();
        assert!(shown < 70);
        assert_eq!(said["more_names"], 72 - shown);
        let size: usize = said["names"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|name| name.as_str().map_or(0, str::len))
            .sum();
        assert!(size <= MOST_NAMES);
    }
}
