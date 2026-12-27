//! Which tests of the head a run means with the names that it writes.
//!
//! Each runner puts something else around the name of a test: modules, a file, a class or
//! a case. That is only taken away in the way of the runner that runs such a file. What
//! looks different is no name of ours, since a wrong one would be a false proof.

use std::collections::BTreeSet;

use super::{HeadTests, TestEnd, TestResult};

/// The results for the tests that `tests` has found. `names` are those of one run, as it
/// writes them.
pub fn test_results<'a>(
    names: impl Iterator<Item = (&'a str, TestEnd)>,
    tests: &HeadTests,
) -> Vec<TestResult> {
    let wanted = tests.found.iter().map(|test| Wanted {
        name: &test.name,
        runner: Runner::of(&test.path),
    });
    let wanted: BTreeSet<Wanted> = wanted.collect();
    let mut results = Vec::new();
    for (written, end) in names {
        let mut meant: Vec<TestResult> = Vec::new();
        for test in &wanted {
            let Some(found) = test.runner.read(written, test.name, end) else {
                continue;
            };
            let result = TestResult {
                path: found
                    .path
                    .and_then(|path| sure_path(path, test.name, tests)),
                name: test.name.into(),
                case: found.case.map(Into::into),
                end,
            };
            if !meant.contains(&result) {
                meant.push(result);
            }
        }
        results.append(&mut meant);
    }
    results
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Wanted<'a> {
    name: &'a str,
    runner: Runner,
}

/// What stands around the name of a test.
#[derive(Default)]
struct Around<'a> {
    path: Option<&'a str>,
    case: Option<&'a str>,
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

    /// `None` if `written` isn't the test `name`.
    fn read<'a>(self, written: &'a str, name: &str, end: TestEnd) -> Option<Around<'a>> {
        if written == name {
            return Some(Around::default());
        }
        match self {
            Self::Rust => rust(written, name),
            Self::Python => python(written, name),
            Self::Go => go(written, name, end),
            Self::Script => script(written, name),
            Self::Java => java(written, name),
            Self::Other => None,
        }
    }
}

/// `money::adds`, `money::adds - should panic`, and with the program of the tests before it
/// `shop::pay money::adds`
fn rust<'a>(written: &str, name: &str) -> Option<Around<'a>> {
    let written = written.split(" - should panic").next().unwrap_or(written);
    let test = match written.rsplit_once(' ') {
        Some((program, test)) => {
            // Else it could be a sentence.
            let is_program = !program.contains(' ') && written.contains("::");
            is_program.then_some(test)?
        }
        None => written,
    };
    let is_word = |part: &str| {
        let mut letters = part.chars();
        !part.is_empty() && letters.all(|letter| letter.is_alphanumeric() || letter == '_')
    };
    let parts = test.split("::");
    let is_it = parts.clone().all(is_word) && parts.last() == Some(name);
    is_it.then(Around::default)
}

/// `tests/test_money.py::TestMoney::test_adds[a b]`
fn python<'a>(written: &'a str, name: &str) -> Option<Around<'a>> {
    let (test, case) = match written.split_once('[') {
        Some((test, case)) => (test, Some(case.strip_suffix(']')?)),
        None => (written, None),
    };
    let (path, inside) = test.split_once("::")?;
    let is_it = Runner::of(path) == Runner::Python && inside.split("::").last() == Some(name);
    let path = Some(path);
    is_it.then_some(Around { path, case })
}

/// `TestMoney/takes_visa`. A test passes although a part of it was left out, so that part
/// is a case of it.
fn go<'a>(written: &'a str, name: &str, end: TestEnd) -> Option<Around<'a>> {
    let as_written = name.replace(' ', "_");
    let outer = written.strip_suffix(&as_written);
    if outer.is_some_and(|outer| outer.ends_with('/') && outer.starts_with("Test")) {
        return Some(Around::default());
    }
    let part = written.strip_prefix(&as_written)?.strip_prefix('/')?;
    let case = Some(part);
    (end != TestEnd::Passed).then_some(Around { path: None, case })
}

/// `src/money.test.ts > sums > adds money`
fn script<'a>(written: &'a str, name: &str) -> Option<Around<'a>> {
    let (path, title) = written.split_once(" > ")?;
    let is_it = Runner::of(path) == Runner::Script
        && title
            .strip_suffix(name)
            .is_some_and(|outer| outer.is_empty() || outer.ends_with(" > "));
    let path = Some(path);
    is_it.then_some(Around { path, case: None })
}

/// `MoneyTest > Sums > adds()`
fn java<'a>(written: &str, name: &str) -> Option<Around<'a>> {
    let (_, test) = written.rsplit_once(" > ")?;
    let test = test.strip_suffix("()").unwrap_or(test);
    (test == name).then(Around::default)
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
