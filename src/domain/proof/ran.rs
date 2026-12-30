//! Which tests of the head a run means with the names that it writes.
//!
//! Each runner puts something else around the name of a test: modules, a file, a class or
//! a case. That is only taken away in the way of the runner that runs such a file. What
//! looks different is no name of ours, since a wrong one would be a false proof.

use std::borrow::Cow;
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::{Confused, HeadTests, TestEnd, TestResult};

/// How a program writes the names of its tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Form {
    /// `test money::adds ... ok`
    Cargo,
    /// `PASS [   0.005s] shop money::adds`
    Nextest,
    /// `--- PASS: TestMoney`
    Go,
    /// `PASSED` or another word beside the name, as pytest and Gradle write it.
    Word,
    /// The same, but it only names the file in which a test or a part of one was left out,
    /// and nothing else in the run says which one.
    Unnamed,
    /// `test_adds (tests.test_money.TestMoney.test_adds) ... ok`, as Python's unittest writes it.
    Unittest,
    /// `✓ adds money`
    Mark,
    /// `1) adds money`, which can be any other list too.
    Numbered,
    /// `ok 1 - adds money`
    Tap,
}

/// A test as a run names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Written {
    pub form: Form,
    /// With all that can belong to it.
    pub name: String,
    /// How many bytes at the end of the name look like a time, such as ` 5ms`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub time: usize,
    pub end: TestEnd,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde asks for it")]
fn is_zero(count: &usize) -> bool {
    *count == 0
}

impl Written {
    /// The name without what looks like a time.
    pub fn short(&self) -> &str {
        let end = self.name.len().saturating_sub(self.time);
        self.name.get(..end).unwrap_or(&self.name)
    }

    /// The file that some runners write before the name. It begins at a folder of the run.
    pub fn file(&self) -> Option<&str> {
        let around = match self.form {
            Form::Cargo => " - ",
            Form::Word => "::",
            Form::Mark | Form::Numbered | Form::Tap => " > ",
            Form::Nextest | Form::Go | Form::Unnamed | Form::Unittest => return None,
        };
        let (file, _) = self.name.split_once(around)?;
        // Vitest writes a project before it: `|web| src/money.test.ts`
        let project = file.strip_prefix('|').and_then(|it| it.split_once("| "));
        let file = project.map_or(file, |(_, file)| file);
        (Runner::of(file) != Runner::Other).then_some(file)
    }

    /// What could be its own name, without what the runner writes around it. There are several
    /// if the name can have the same signs. That is no proof.
    pub fn own_names(&self) -> Vec<&str> {
        let name = self.short();
        match self.form {
            Form::Cargo | Form::Nextest => {
                let test = match self.file() {
                    // `src/money.rs - money::adds (line 3)`
                    Some(file) => name[file.len()..].trim_start_matches(" - "),
                    None => last_of(name.split(" - ").next().unwrap_or(name), " "),
                };
                vec![last_of(test.split(" (").next().unwrap_or(test), "::")]
            }
            // The method of a suite stands behind it: `TestPaySuite/TestVisa`
            Form::Go => name.split('/').map(without_count).collect(),
            Form::Unittest => vec![name.split(" (").next().unwrap_or(name)],
            Form::Word if name.contains("::") => {
                vec![last_of(name.split('[').next().unwrap_or(name), "::")]
            }
            Form::Word => {
                // `MoneyTest > adds(String) > [1] yen`
                let mut parts = name.rsplit(" > ").filter(|part| !part.starts_with('['));
                let part = parts.next().unwrap_or(name);
                vec![part.split('(').next().unwrap_or(part)]
            }
            // A title can be `rejects amounts > 1000`.
            Form::Mark | Form::Numbered | Form::Tap => {
                let title = self.file().and_then(|_| name.split_once(" > "));
                let title = title.map_or(name, |(_, title)| title);
                let inner = title.rmatch_indices(" > ");
                let inner = inner.map(|(at, around)| &title[at + around.len()..]);
                inner.chain([title]).collect()
            }
            Form::Unnamed => vec![name],
        }
    }

    /// Whether it leaves no doubt that a test has failed. Other tools put the same marks
    /// before a sum of what they found.
    pub fn is_failure(&self) -> bool {
        let is_test = match self.form {
            Form::Numbered => false,
            Form::Mark => self.time > 0 || self.name.contains(" > "),
            _ => true,
        };
        is_test && self.end == TestEnd::Failed
    }
}

/// Of several parts with one name, Go gives each a number: `takes_visa#01`.
fn without_count(part: &str) -> &str {
    let split = part.rsplit_once('#');
    let split = split.filter(|(_, count)| count.bytes().all(|byte| byte.is_ascii_digit()));
    split.map_or(part, |(name, _)| name)
}

/// Whether Go runs a function with such a name as a test.
pub fn is_go_test(name: &str) -> bool {
    let mut starts = ["Test", "Fuzz", "Example"].iter();
    starts.any(|start| name.starts_with(start))
}

fn last_of<'a>(text: &'a str, around: &str) -> &'a str {
    text.rsplit_once(around).map_or(text, |(_, last)| last)
}

/// Splits what looks like a time from the end, such as ` 5ms` or ` (1.2 s)`. It is empty if
/// there is none.
pub fn split_time(text: &str) -> (&str, &str) {
    let in_brackets = text
        .strip_suffix(')')
        .and_then(|text| text.rsplit_once(" ("));
    let split = in_brackets.or_else(|| text.rsplit_once(' '));
    let split = split.filter(|(_, time)| is_duration(time));
    split.map_or((text, ""), |(name, _)| text.split_at(name.len()))
}

/// Such as `5ms` or `1.2 s`.
pub fn is_duration(text: &str) -> bool {
    let number = text.strip_suffix("ms").or_else(|| text.strip_suffix('s'));
    number.is_some_and(|number| number.trim().parse::<f64>().is_ok())
}

/// Whether the tests of this file can have any text as their name.
pub(super) fn has_free_names(path: &str) -> bool {
    matches!(Runner::of(path), Runner::Script | Runner::Java)
}

/// The results for the tests that `tests` has found. `written` are the names of one run.
pub fn test_results(written: &[Written], tests: &HeadTests) -> Vec<TestResult> {
    let wanted = tests.found.iter().map(|test| Wanted {
        name: &test.name,
        runner: Runner::of(&test.path),
    });
    let wanted: BTreeSet<Wanted> = wanted.collect();
    let unnamed = Unnamed::of(written);
    let mut results = Vec::new();
    for test in &wanted {
        let found = written.iter().filter_map(|it| {
            let around = test.read(it, tests)?;
            Some((around, it.end))
        });
        let mut found: Vec<(Around, TestEnd)> = found.collect();
        if test.runner == Runner::Python {
            found.retain(|(around, end)| *end != TestEnd::Passed || !unnamed.may_have(around));
        }
        for (around, end) in found {
            let result = TestResult {
                path: around
                    .path
                    .and_then(|path| sure_path(&path, test.name, tests)),
                name: test.name.into(),
                case: around.case.map(Into::into),
                end,
            };
            results.push(result);
        }
    }
    results
}

/// The files in which pytest left out something without saying what.
struct Unnamed<'a>(Vec<&'a str>);

impl<'a> Unnamed<'a> {
    fn of(written: &'a [Written]) -> Self {
        let lines = written.iter().filter(|it| it.form == Form::Unnamed);
        Self(lines.map(|it| &*it.name).collect())
    }

    /// Whether a case or a part of this test can be among them.
    fn may_have(&self, around: &Around) -> bool {
        let mut files = self.0.iter();
        files.any(|file| around.path.as_deref() == Some(*file) || !is_file_of_tests(file))
    }
}

/// Whether pytest looks for tests in it by itself. A helper leaves out those of others.
fn is_file_of_tests(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.starts_with("test_") || name.ends_with("_test.py")
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Wanted<'a> {
    name: &'a str,
    runner: Runner,
}

impl Wanted<'_> {
    /// `None` if it isn't this test, or if it passed and could be another one.
    fn read<'a>(&self, written: &'a Written, tests: &HeadTests) -> Option<Around<'a>> {
        if !self.runner.writes(written.form) {
            return None;
        }
        let is_pass = written.end == TestEnd::Passed;
        let is_confused = |how: Confused| {
            let mut confused = tests.confused.iter();
            is_pass && confused.any(|(name, its)| name == self.name && *its == how)
        };
        if written.time > 0 && is_confused(Confused::ByTime) {
            return None;
        }
        if written.form == Form::Unittest {
            return unittest(&written.name, self.name, is_pass, tests);
        }
        let read = |name| self.runner.read(name, self.name, is_pass);
        // What looks like a time can be the end of the name.
        let found = read(&written.name).or_else(|| read(written.short()))?;
        let is_open = found.is_in_group && is_confused(Confused::ByGroup);
        (!is_open).then_some(found)
    }
}

/// What stands around the name of a test.
#[derive(Default)]
struct Around<'a> {
    path: Option<Cow<'a, str>>,
    case: Option<&'a str>,
    /// Whether the end of a longer name was taken for its own.
    is_in_group: bool,
}

/// Who runs a file, as far as that says how names are written.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Runner {
    Rust,
    Python,
    Go,
    Script,
    Java,
    /// Nothing is known about what it writes around a name.
    Other,
}

impl Runner {
    fn of(path: &str) -> Self {
        match path.rsplit_once('.').map(|(_, ending)| ending) {
            Some("rs") => Self::Rust,
            Some("py") => Self::Python,
            Some("go") => Self::Go,
            Some("js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "mts" | "cts") => Self::Script,
            Some("java" | "kt" | "groovy") => Self::Java,
            _ => Self::Other,
        }
    }

    /// Whether the programs that run such files write so. A tool for builds writes
    /// `✓ build` as well.
    fn writes(self, form: Form) -> bool {
        match self {
            Self::Rust => matches!(form, Form::Cargo | Form::Nextest),
            Self::Python => matches!(form, Form::Word | Form::Unittest),
            Self::Java => form == Form::Word,
            Self::Go => form == Form::Go,
            Self::Script => matches!(form, Form::Mark | Form::Numbered | Form::Tap),
            Self::Other => form == Form::Tap,
        }
    }

    /// `None` if it isn't the test `name`. What didn't pass is also one if it is only a
    /// case of that test.
    fn read<'a>(self, written: &'a str, name: &str, is_pass: bool) -> Option<Around<'a>> {
        match self {
            Self::Rust => rust(written, name, is_pass),
            Self::Python => python(written, name, is_pass),
            Self::Go => go(written, name, is_pass),
            Self::Script => script(written, name),
            Self::Java => java(written, name, is_pass),
            Self::Other => (written == name).then(Around::default),
        }
    }
}

/// `money::adds`, `money::adds - should panic`, and with the program of the tests before it
/// `shop::pay money::adds`
fn rust<'a>(written: &str, name: &str, is_pass: bool) -> Option<Around<'a>> {
    let written = written.split(" - should panic").next().unwrap_or(written);
    let test = match written.rsplit_once(' ') {
        Some((program, test)) => {
            // Else it could be a sentence.
            let is_program = !program.contains(' ') && (!is_pass || written.contains("::"));
            is_program.then_some(test)?
        }
        None => written,
    };
    let is_word = |part: &str| {
        let mut letters = part.chars();
        !part.is_empty() && letters.all(|letter| letter.is_alphanumeric() || letter == '_')
    };
    // First what rules out nearly all of the many tests of a large repo.
    let is_it = last_of(test, "::") == name && test.split("::").all(is_word);
    is_it.then(Around::default)
}

/// `tests/test_money.py::TestMoney::test_adds[a b]`. A long case has lost its end.
fn python<'a>(written: &'a str, name: &str, is_pass: bool) -> Option<Around<'a>> {
    let (test, case) = match written.split_once('[') {
        Some((test, case)) => {
            let whole = case.strip_suffix(']');
            let is_known = whole.is_some() || !is_pass || case.ends_with(CUT);
            (test, Some(is_known.then(|| whole.unwrap_or(case))?))
        }
        None => (written, None),
    };
    let (path, inside) = test.split_once("::")?;
    let is_it = Runner::of(path) == Runner::Python && inside.split("::").last() == Some(name);
    let (path, is_in_group) = (Some(path.into()), false);
    is_it.then_some(Around {
        path,
        case,
        is_in_group,
    })
}

/// `test_adds (tests.test_money.TestMoney.test_adds)`, and before Python 3.11 without the name
/// at the end. Behind it, ` (i=1)` stands for a part, of which there is only a line if it didn't
/// pass.
fn unittest<'a>(
    written: &'a str,
    name: &str,
    is_pass: bool,
    tests: &HeadTests,
) -> Option<Around<'a>> {
    let (place, case) = written
        .strip_prefix(name)?
        .strip_prefix(" (")?
        .split_once(')')?;
    let case = Some(case.trim_start()).filter(|case| !case.is_empty());
    if is_pass && case.is_some() {
        return None;
    }
    Some(Around {
        path: Some(file_of(place, name, tests).into()),
        case,
        is_in_group: false,
    })
}

/// The file of a place such as `tests.test_money.TestMoney`, as a run in some folder names it.
/// Nobody can see where the module ends and the class begins, so the files that have such a test
/// tell it. If none or several fit, it is the place, which is no file.
fn file_of(place: &str, name: &str, tests: &HeadTests) -> String {
    let found = tests.found.iter().map(|test| (&test.path, &test.name));
    let unread = tests.unread.iter().map(|test| (&test.path, &test.name));
    let of_name = found.chain(unread).filter(|(_, its)| *its == name);
    let paths: Vec<&str> = of_name.map(|(path, _)| path.as_str()).collect();
    let modules = place.match_indices('.').flat_map(|(end, _)| {
        let module = place[..end].replace('.', "/");
        [format!("{module}.py"), format!("{module}/__init__.py")]
    });
    let mut fitting = modules.filter(|file| {
        let is_it = |path: &&str| {
            let outer = path.strip_suffix(file.as_str());
            outer.is_some_and(|outer| outer.is_empty() || outer.ends_with('/'))
        };
        paths.iter().any(is_it)
    });
    match (fitting.next(), fitting.next()) {
        (Some(file), None) => file,
        _ => place.into(),
    }
}

/// Ends a name that was too long.
pub const CUT: char = '…';

/// `TestMoney/takes_visa`. A test passes although a part of it was left out, and of several
/// parts with one name each has a number: `TestMoney/takes_visa#01`. So these are its cases.
fn go<'a>(written: &'a str, name: &str, is_pass: bool) -> Option<Around<'a>> {
    let name = name.replace(' ', "_");
    if name.is_empty() || !is_go_test(written) {
        return None;
    }
    let mut places = written.match_indices(&name).filter(|(at, _)| {
        let outer = &written[..*at];
        outer.is_empty() || outer.ends_with('/')
    });
    places.find_map(|(at, _)| {
        let case = &written[at + name.len()..];
        if case.is_empty() {
            return Some(Around::default());
        }
        let is_case = case.starts_with(['/', '#']) && !is_pass;
        is_case.then(|| Around {
            case: Some(case),
            ..Around::default()
        })
    })
}

/// `src/money.test.ts > sums > adds money`, or only `adds money`
fn script<'a>(written: &'a str, name: &str) -> Option<Around<'a>> {
    if written == name {
        return Some(Around::default());
    }
    let (path, title) = written.split_once(" > ")?;
    let outer = title.strip_suffix(name)?;
    let is_it = Runner::of(path) == Runner::Script && (outer.is_empty() || outer.ends_with(" > "));
    is_it.then_some(Around {
        path: Some(path.into()),
        case: None,
        is_in_group: !outer.is_empty(),
    })
}

/// `MoneyTest > Sums > adds()`, and `MoneyTest > adds(String) > [1] yen` for a case, of
/// which only a failure says something about the test.
fn java<'a>(written: &'a str, name: &str, is_pass: bool) -> Option<Around<'a>> {
    let (_, inside) = written.split_once(" > ")?;
    let whole = inside.strip_suffix("()").unwrap_or(inside);
    let outer = whole.strip_suffix(name);
    if let Some(outer) = outer.filter(|outer| outer.is_empty() || outer.ends_with(" > ")) {
        return Some(Around {
            is_in_group: !outer.is_empty(),
            ..Around::default()
        });
    }
    let mut parts = inside.split(" > ");
    let is_case = parts.any(|part| part.split('(').next() == Some(name));
    (is_case && !is_pass).then(|| Around {
        case: Some(inside),
        ..Around::default()
    })
}

/// A run starts the path at a folder of its own, which needn't be the top of the repo. So
/// it says nothing where the same end leads to another file with such a test.
fn sure_path(path: &str, name: &str, tests: &HeadTests) -> Option<String> {
    let found = tests.found.iter().map(|test| (&test.path, &test.name));
    let unread = tests.unread.iter().map(|test| (&test.path, &test.name));
    let mut named = found.chain(unread).filter(|(_, its)| *its == name);
    let is_below = |file: &str| {
        let outer = file.strip_suffix(path);
        outer.is_some_and(|outer| outer.ends_with('/'))
    };
    (!named.any(|(file, _)| is_below(file))).then(|| path.into())
}
