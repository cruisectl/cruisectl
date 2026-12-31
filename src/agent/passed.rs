//! Finds the names of the tests in what a test program writes, and how they ended.

mod unittest;

use std::collections::HashSet;

use super::lines::MOST_LINE;
use super::words::start_of;
use crate::clean::clean;
use crate::domain::LogLine;
use crate::domain::proof::{CUT, Form, TestEnd, Written, is_duration, split_time};
pub use unittest::is_unittest_sum;

/// Of those that failed, and of those that were left out. More names than that help nobody.
const MOST: usize = 10_000;
/// Nearly all tests of a large repo pass, and once one is lost, the run proves nothing.
const MOST_PASSED: usize = 100_000;
/// In bytes, for the names of all that passed.
const MOST_PASSED_BYTES: usize = 8 * 1024 * 1024;
/// In bytes, for a name.
const MOST_NAME: usize = 500;

/// The tests that a run names, in the order in which it names them.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Ran {
    /// Safe to show.
    pub tests: Vec<Written>,
    /// Whether a line about a test was lost: there were more than we can remember, or
    /// nobody could read it to its end.
    pub is_cut: bool,
}

/// The names of tests in the output of one run.
#[derive(Clone, Default)]
pub(super) struct Names {
    ran: Ran,
    passed: usize,
    passed_bytes: usize,
    failed: usize,
    skipped: usize,
    left_out: LeftOut,
    unittest: unittest::Open,
}

/// What a run of pytest has left out. With `-v` and `-rs` it says so twice: first with the
/// name of each test, and at the end only with the file.
#[derive(Clone, Default)]
struct LeftOut {
    named: HashSet<String>,
    unnamed: usize,
    /// Where the lines without a name are in [`Ran::tests`].
    lines: HashSet<usize>,
}

impl Names {
    pub fn add(&mut self, line: &str) {
        let is_long = line.len() > MOST_LINE;
        let line = without_codes(line);
        let line = line.trim();
        if line.starts_with('=') && line.contains(" test session starts ") {
            self.left_out = LeftOut::default();
            return;
        }
        if ends_pytest(line) {
            self.forget_repeated();
            return;
        }
        let is_cut = is_cut(line, is_long);
        let told = self.unittest.read(line, is_cut);
        for (name, end) in &told.ends {
            if let Some((test, left_out)) = written(&Said::new(Form::Unittest, name, *end)) {
                self.keep(test, left_out);
            }
        }
        if is_cut && self.unittest.lose() {
            self.ran.is_cut = true;
        }
        if told.is_ours {
            return;
        }
        match verdict(line) {
            Some((test, left_out)) => self.keep(test, left_out),
            None => self.ran.is_cut |= is_lost(line, is_long),
        }
    }

    fn keep(&mut self, test: Written, left_out: usize) {
        let (known, most) = match test.end {
            TestEnd::Passed => (&mut self.passed, MOST_PASSED),
            TestEnd::Failed => (&mut self.failed, MOST),
            TestEnd::Skipped => (&mut self.skipped, MOST),
        };
        let mut bytes = self.passed_bytes;
        if test.end == TestEnd::Passed {
            bytes += test.name.len();
        }
        if *known >= most || bytes > MOST_PASSED_BYTES {
            self.ran.is_cut = true;
            return;
        }
        *known += 1;
        self.passed_bytes = bytes;
        self.note(&test, left_out);
        self.ran.tests.push(test);
    }

    fn note(&mut self, test: &Written, left_out: usize) {
        if test.form == Form::Unnamed {
            self.left_out.unnamed = self.left_out.unnamed.saturating_add(left_out);
            self.left_out.lines.insert(self.ran.tests.len());
        } else if left_out > 0 {
            self.left_out.named.insert(test.name.clone());
        }
    }

    /// At the end of a run, forgets the lines without a name if all that was left out has
    /// one. If any is missing, nobody can tell which line is about it.
    fn forget_repeated(&mut self) {
        let LeftOut {
            named,
            unnamed,
            lines,
        } = std::mem::take(&mut self.left_out);
        if named.len() == unnamed {
            let mut at = 0..;
            let tests = &mut self.ran.tests;
            tests.retain(|_| at.next().is_none_or(|at| !lines.contains(&at)));
        }
    }

    pub fn ran(mut self) -> Ran {
        self.ran.is_cut |= self.unittest.is_unsure();
        self.ran
    }
}

/// Those that passed and never failed. None if more have failed than we can remember, since any
/// of them could be among those.
pub fn surely_passed(tests: &[Written]) -> Vec<&Written> {
    let of = |end| tests.iter().filter(move |test| test.end == end);
    let failed: HashSet<&str> = of(TestEnd::Failed).map(Written::short).collect();
    if of(TestEnd::Failed).count() >= MOST {
        return Vec::new();
    }
    let passed = of(TestEnd::Passed);
    passed
        .filter(|test| !failed.contains(test.short()))
        .collect()
}

#[cfg(any(test, feature = "testing"))]
pub fn names_of_passed(tests: &[Written]) -> Vec<String> {
    let passed = surely_passed(tests).into_iter();
    passed.map(|test| test.short().into()).collect()
}

/// The tests that the lines of a log name.
pub fn tests_in<'a>(lines: impl Iterator<Item = &'a str>) -> Ran {
    let mut names = Names::default();
    lines.for_each(|line| names.add(line));
    names.ran()
}

/// What a line says about a test.
struct Said<'a> {
    form: Form,
    name: &'a str,
    /// What looks like a time behind the name.
    time: &'a str,
    end: TestEnd,
    /// How many tests pytest has left out. Parts only count in a line without a name.
    left_out: usize,
}

impl<'a> Said<'a> {
    fn new(form: Form, name: &'a str, end: TestEnd) -> Self {
        let time = "";
        Self {
            form,
            name,
            time,
            end,
            left_out: 0,
        }
    }
}

/// `==== 3 passed, 1 skipped in 0.12s ====`, the last line of a run of pytest.
fn ends_pytest(line: &str) -> bool {
    let line = line.trim_matches(['=', ' ']);
    let Some((counts, time)) = line.rsplit_once(" in ") else {
        return false;
    };
    let is_count = |text: &str| {
        let count = text.split_once(' ').map(|(count, _)| count.parse::<u32>());
        matches!(count, Some(Ok(_)))
    };
    let has_counts = counts == "no tests ran" || counts.split(", ").all(is_count);
    has_counts && time.split(' ').next().is_some_and(is_duration)
}

/// The test that this line is about, how it ended, and how many pytest has left out. It
/// knows Cargo, nextest, pytest, Go, Gradle, Jest, Vitest, Mocha, Node and TAP. Of unittest,
/// one line isn't enough: see [`unittest`].
fn verdict(line: &str) -> Option<(Written, usize)> {
    let said = cargo(line)
        .or_else(|| nextest(line))
        .or_else(|| go(line))
        .or_else(|| word(line))
        .or_else(|| mark(line))
        .or_else(|| numbered(line))
        .or_else(|| tap(line))?;
    written(&said)
}

/// The test, safe to show, and how many pytest has left out. `None` without a name.
fn written(said: &Said) -> Option<(Written, usize)> {
    let name = said.name.trim();
    if name.is_empty() {
        return None;
    }
    let is_cut = name.len() >= MOST_NAME;
    let mut shown = clean(start_of(name, MOST_NAME)).trim().to_string();
    if said.form == Form::Tap {
        // Else it would begin a note.
        shown = shown.replace("\\#", "#");
    }
    let time = clean(said.time);
    if is_cut {
        shown.push(CUT);
    } else {
        shown.push_str(&time);
    }
    let test = Written {
        form: said.form,
        name: shown,
        time: if is_cut { 0 } else { time.len() },
        end: said.end,
    };
    Some((test, said.left_out))
}

fn is_cut(line: &str, is_long: bool) -> bool {
    is_long || line.ends_with(LogLine::CUT)
}

/// Whether the line surely was about a test, but nobody can tell how it ended or which one
/// is meant.
fn is_lost(line: &str, is_long: bool) -> bool {
    let start = start_of(line, MOST_NAME);
    let has_name = start.starts_with("test ") || start.contains("::") || start.contains(" > ");
    let mut words = without_worker(line).split([' ', '[', '(']);
    let is_part = words.any(|word| PARTS.iter().any(|(part, _)| *part == word));
    is_cut(line, is_long) && has_name || is_part && line.contains(".py")
}

/// `test money::adds ... ok`, and with times `test money::adds ... ok <0.005s>`. What the
/// test itself writes can come before the word.
fn cargo(line: &str) -> Option<Said<'_>> {
    let (name, end) = line.strip_prefix("test ")?.split_once(" ... ")?;
    let end = match end {
        "ok" => TestEnd::Passed,
        _ if end.starts_with("ok <") && end.ends_with('>') => TestEnd::Passed,
        _ if end.contains("FAILED") => TestEnd::Failed,
        _ if end.starts_with("ignored") => TestEnd::Skipped,
        _ => return None,
    };
    Some(Said::new(Form::Cargo, name, end))
}

/// `PASS [   0.005s] (1/3) shop money::adds`, `TRY 2 TMT [   1.005s] shop money::adds`, or
/// `SIGSEGV [` and other words. A word that nobody knows is no pass.
fn nextest(line: &str) -> Option<Said<'_>> {
    let again = line.strip_prefix("TRY ").and_then(|line| {
        let (number, line) = line.split_once(' ')?;
        number.parse::<u32>().ok()?;
        Some(line.trim_start())
    });
    let (word, line) = again.unwrap_or(line).split_once(' ')?;
    let (time, name) = line.trim_start().strip_prefix('[')?.split_once(']')?;
    let name = name.trim_start();
    let counted = name
        .strip_prefix('(')
        .and_then(|name| name.split_once(") "));
    let name = counted.map_or(name, |(_, name)| name);
    let end = match word {
        "PASS" => TestEnd::Passed,
        "SKIP" => TestEnd::Skipped,
        // It passed, but left something running, or was allowed to take too long.
        "LEAK" | "TMPASS" => return None,
        "FAIL" | "ABORT" | "TIMEOUT" => TestEnd::Failed,
        _ if word.starts_with("SIG") => TestEnd::Failed,
        _ => {
            let mut letters = word.chars();
            let is_word = letters.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-');
            // As long as it runs, there is a `>` before the time.
            let is_over = is_duration(time.trim()) && (again.is_some() || name.contains("::"));
            (is_word && is_over).then_some(TestEnd::Failed)?
        }
    };
    Some(Said::new(Form::Nextest, name, end))
}

/// `--- PASS: TestMoney/adds (0.00s)`. What a test has written before it failed can stand in
/// the same line. gotestsum writes `=== FAIL: shop/money TestMoney/adds (0.00s)`.
fn go(line: &str) -> Option<Said<'_>> {
    let ends = [
        ("--- FAIL: ", TestEnd::Failed),
        ("--- SKIP: ", TestEnd::Skipped),
        ("=== FAIL: ", TestEnd::Failed),
        ("=== SKIP: ", TestEnd::Skipped),
    ];
    let open = ends
        .into_iter()
        .find_map(|(word, end)| Some((line.split_once(word)?.1, end)));
    let passed = || Some((line.strip_prefix("--- PASS: ")?, TestEnd::Passed));
    let (rest, end) = open.or_else(passed)?;
    let (name, _) = rest.rsplit_once(" (")?;
    // The name of a test has no spaces, but there can be a package before it.
    let name = name.rsplit(' ').next().unwrap_or(name);
    Some(Said::new(Form::Go, name, end))
}

const LEFT_OUT: &str = "SKIPPED";
const WORDS: [(&str, TestEnd); 6] = [
    ("PASSED", TestEnd::Passed),
    ("FAILED", TestEnd::Failed),
    ("ERROR", TestEnd::Failed),
    (LEFT_OUT, TestEnd::Skipped),
    ("XFAIL", TestEnd::Skipped),
    ("XPASS", TestEnd::Skipped),
];
/// About a part of a test in pytest, which calls the test passed all the same.
const PARTS: [(&str, TestEnd); 5] = [
    ("SUBFAILED", TestEnd::Failed),
    ("SUBFAIL", TestEnd::Failed),
    ("SUBSKIPPED", TestEnd::Skipped),
    ("SUBSKIP", TestEnd::Skipped),
    ("SUBXFAIL", TestEnd::Skipped),
];

/// `money.py::adds PASSED [ 50%]`, `PASSED money.py::adds` and
/// `MoneyTest > adds() PASSED`. The same with the other words, and for a part of a test
/// `SUBFAILED[a b] (i=1) money.py::adds`.
fn word(line: &str) -> Option<Said<'_>> {
    let line = without_worker(line);
    // First where the word comes first: a reason can end with any other word.
    let mut words = WORDS.into_iter();
    let first = words.find_map(|(word, end)| Some((word, before(line.strip_prefix(word)?, end)?)));
    let mut parts = PARTS.into_iter();
    let of_part = || parts.find_map(|(word, end)| Some((word, part(line, word, end)?)));
    let mut words = WORDS.into_iter();
    let last = || words.find_map(|(word, end)| Some((word, after(line, word, end)?)));
    let (word, mut said) = first.or_else(of_part).or_else(last)?;
    // Neither a part nor a test that failed as expected is one of those, and Gradle has the
    // same word.
    if word == LEFT_OUT && said.form == Form::Word && said.name.contains(".py::") {
        said.left_out = 1;
    }
    Some(said)
}

/// The rest of a line that begins with such a word.
fn before(rest: &str, end: TestEnd) -> Option<Said<'_>> {
    let rest = rest.strip_prefix(' ')?;
    if let Some(said) = unnamed(rest).filter(|_| end == TestEnd::Skipped) {
        return Some(said);
    }
    let name = match end {
        TestEnd::Passed => rest,
        _ => rest.split(" - ").next().unwrap_or(rest),
    };
    let is_name = name.contains("::") && !name.starts_with('[');
    is_name.then(|| Said::new(Form::Word, name, end))
}

/// `[1] tests/test_money.py:3: no bank`
fn unnamed(rest: &str) -> Option<Said<'_>> {
    let (count, rest) = rest.strip_prefix('[')?.split_once("] ")?;
    let (path, line) = rest.split_once(".py:")?;
    let file = &rest[..path.len() + ".py".len()];
    // Else it is a name.
    line.starts_with(|c: char| c.is_ascii_digit() || c == ' ')
        .then_some(())?;
    Some(Said {
        left_out: count.parse().ok()?,
        ..Said::new(Form::Unnamed, file, TestEnd::Skipped)
    })
}

/// `SUBFAILED[a b] (i=1) money.py::adds`, `money.py::adds SUBFAILED(i=1)`, or with the older
/// plugin `[a b] (i=1) SUBFAIL money.py::adds`
fn part<'a>(line: &'a str, word: &str, end: TestEnd) -> Option<Said<'a>> {
    let mut places = line.match_indices(word);
    let (at, _) = places.find(|(at, _)| {
        let (before, after) = (&line[..*at], &line[at + word.len()..]);
        let is_end = after.is_empty() || after.starts_with(['[', '(', ' ']);
        is_end && (before.is_empty() || before.ends_with(' '))
    })?;
    let (before, after) = (&line[..at], &line[at + word.len()..]);
    if let Some(name) = node(before) {
        return Some(Said::new(Form::Word, name, end));
    }
    // If several were left out for one reason, only their file is named.
    let mut counts = after.match_indices(" [");
    let of_file = counts.find_map(|(at, _)| unnamed(&after[at + 1..]));
    of_file.or_else(|| Some(Said::new(Form::Word, node(after)?, end)))
}

/// The first word that can be the name of a test in pytest. A space in brackets belongs to
/// a case, or to what pytest writes about a part.
fn node(text: &str) -> Option<&str> {
    let mut depth = 0_usize;
    let is_space = |c: char| {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        c == ' ' && depth == 0
    };
    let mut words = text.split(is_space);
    words.find(|word| word.contains("::") && !word.starts_with(['[', '(']))
}

/// A line in which such a word comes last.
fn after<'a>(line: &'a str, word: &str, end: TestEnd) -> Option<Said<'a>> {
    let (name, rest) = line.rsplit_once(word)?;
    let name = name.strip_suffix(' ')?;
    let rest = rest.trim_start();
    let has_reason = end != TestEnd::Passed && rest.starts_with('(');
    let is_end = rest.is_empty() || rest.starts_with('[') || has_reason;
    // Else it can be about a whole build.
    let is_name = name.contains("::") || name.contains(" > ");
    (is_end && is_name).then(|| Said::new(Form::Word, name, end))
}

/// The line without `[gw0] [ 50%] `, which several workers of pytest write before it.
fn without_worker(line: &str) -> &str {
    let rest = line.strip_prefix("[gw").and_then(|line| {
        let (_, line) = line.split_once("] [")?;
        line.split_once("%] ")
    });
    rest.map_or(line, |(_, rest)| rest)
}

/// `✓ adds money (5 ms)`, and `✖ adds money (5 ms) # later` for one that doesn't count
fn mark(line: &str) -> Option<Said<'_>> {
    let marks = [
        ("○ skipped ", TestEnd::Skipped),
        ("↓", TestEnd::Skipped),
        ("﹣", TestEnd::Skipped),
        ("✓", TestEnd::Passed),
        ("✔", TestEnd::Passed),
        ("✕", TestEnd::Failed),
        ("✗", TestEnd::Failed),
        ("×", TestEnd::Failed),
        ("✖", TestEnd::Failed),
    ];
    let mut marks = marks.into_iter();
    let marked = marks.find_map(|(mark, end)| Some((line.strip_prefix(mark)?.trim(), end)));
    let of_vitest = || {
        let name = line.strip_prefix("FAIL  ")?.trim();
        name.contains(" > ").then_some((name, TestEnd::Failed))
    };
    // Jest writes the groups around it: `● sums › adds money`.
    let of_jest = || {
        let name = line.strip_prefix("● ")?;
        Some((name.rsplit(" › ").next()?, TestEnd::Failed))
    };
    let (line, end) = marked.or_else(of_vitest).or_else(of_jest)?;
    // Node writes why it doesn't count, or only `SKIP`.
    let reason = line.rsplit_once(" # ").filter(|(name, reason)| {
        is_directive(reason) || name.ends_with(')') && !split_time(name).1.is_empty()
    });
    let (line, end) = reason.map_or((line, end), |(name, _)| (name, TestEnd::Skipped));
    let (name, time) = split_time(without_tries(line));
    Some(Said {
        time,
        ..Said::new(Form::Mark, name, end)
    })
}

/// Vitest writes behind the time how often it has tried: ` (retry x2)`, and among those that
/// failed ` (initial run, 1st retry)`.
fn without_tries(line: &str) -> &str {
    let tries = line
        .strip_suffix(')')
        .and_then(|line| line.rsplit_once(" ("));
    let is_count = |text: &str| {
        let count = text
            .strip_prefix("retry x")
            .or_else(|| text.strip_prefix("repeat x"));
        count.is_some_and(|count| count.parse::<u32>().is_ok()) || text.starts_with("initial run")
    };
    tries
        .filter(|(_, tries)| is_count(tries))
        .map_or(line, |(name, _)| name)
}

/// `1) adds money`, as Mocha counts those that failed. It can be any other list too.
fn numbered(line: &str) -> Option<Said<'_>> {
    let (number, name) = line.split_once(") ")?;
    number.parse::<u32>().ok()?;
    Some(Said::new(Form::Numbered, name, TestEnd::Failed))
}

/// `ok 1 - adds money`, with `# SKIP` or `# TODO` behind one that doesn't count
fn tap(line: &str) -> Option<Said<'_>> {
    let failed = line.strip_prefix("not ");
    let line = failed.unwrap_or(line).strip_prefix("ok ")?;
    let (number, name) = line.split_once(' ')?;
    number.parse::<u64>().ok()?;
    // Some leave out the dash.
    let name = name.strip_prefix("- ").unwrap_or(name);
    let end = if failed.is_some() {
        TestEnd::Failed
    } else {
        TestEnd::Passed
    };
    let Some((short, note)) = name.split_once(" # ") else {
        return Some(Said::new(Form::Tap, name, end));
    };
    if is_directive(note) {
        return Some(Said::new(Form::Tap, short, TestEnd::Skipped));
    }
    let is_note = failed.is_some() || note.starts_with("time=");
    Some(Said::new(
        Form::Tap,
        if is_note { short } else { name },
        end,
    ))
}

fn is_directive(note: &str) -> bool {
    let word = note.split([' ', ':']).next().unwrap_or_default();
    word.eq_ignore_ascii_case("skip") || word.eq_ignore_ascii_case("todo")
}

/// The text without the codes for colors, of which [`crate::clean`] would leave
/// the visible part.
pub(super) fn without_codes(text: &str) -> String {
    let mut parts = text.split("\u{1b}[");
    let mut plain = parts.next().unwrap_or_default().to_string();
    for part in parts {
        // The first letter ends a code.
        let end = part.find(|c: char| ('@'..='~').contains(&c));
        plain.push_str(end.map_or("", |end| &part[end + 1..]));
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSED: TestEnd = TestEnd::Passed;
    const FAILED: TestEnd = TestEnd::Failed;
    const SKIPPED: TestEnd = TestEnd::Skipped;

    /// The name without a time.
    fn read(line: &str) -> Option<(String, TestEnd)> {
        let line = without_codes(line);
        let (test, _) = verdict(line.trim())?;
        Some((test.short().into(), test.end))
    }

    #[test]
    fn names_of_passed_tests_are_found() {
        for (line, name) in [
            ("test money::adds ... ok", "money::adds"),
            (
                "test money::adds - should panic ... ok",
                "money::adds - should panic",
            ),
            (
                "        PASS [   0.005s] shop money::adds",
                "shop money::adds",
            ),
            (
                "        PASS [   0.005s] (1/3) shop money::adds",
                "shop money::adds",
            ),
            (
                "tests/test_money.py::test_adds[a b] PASSED    [ 50%]",
                "tests/test_money.py::test_adds[a b]",
            ),
            (
                "PASSED tests/test_money.py::test_adds",
                "tests/test_money.py::test_adds",
            ),
            ("    --- PASS: TestMoney/adds (0.00s)", "TestMoney/adds"),
            ("  ✓ adds money (5 ms)", "adds money"),
            (
                " ✓ src/money.test.ts > adds money 5ms",
                "src/money.test.ts > adds money",
            ),
            ("  \u{1b}[32m✔\u{1b}[0m adds money", "adds money"),
            ("MoneyTest > adds() PASSED", "MoneyTest > adds()"),
            ("ok 1 - adds money", "adds money"),
        ] {
            assert_eq!(read(line), Some((name.into(), PASSED)), "{line}");
        }
    }

    #[test]
    fn names_of_failed_tests_are_found() {
        for (line, name) in [
            ("test money::adds ... FAILED", "money::adds"),
            (
                "        FAIL [   0.005s] (1/3) shop money::adds",
                "shop money::adds",
            ),
            (
                "     SIGSEGV [   0.005s] shop money::adds",
                "shop money::adds",
            ),
            (
                "     TIMEOUT [   0.005s] shop money::adds",
                "shop money::adds",
            ),
            (
                "tests/test_money.py::adds FAILED [ 50%]",
                "tests/test_money.py::adds",
            ),
            (
                "tests/test_money.py::adds ERROR",
                "tests/test_money.py::adds",
            ),
            (
                "FAILED tests/test_money.py::adds - assert 1 == 2",
                "tests/test_money.py::adds",
            ),
            ("    --- FAIL: TestMoney/adds (0.00s)", "TestMoney/adds"),
            ("  ✕ adds money (5 ms)", "adds money"),
            (
                " × src/money.test.ts > adds money 5ms",
                "src/money.test.ts > adds money",
            ),
            ("MoneyTest > adds() FAILED", "MoneyTest > adds()"),
            ("not ok 1 - adds money", "adds money"),
        ] {
            assert_eq!(read(line), Some((name.into(), FAILED)), "{line}");
        }
    }

    /// Some of the cases of a test can be left out while the others pass.
    #[test]
    fn names_of_tests_that_were_left_out_are_found() {
        for (line, name) in [
            ("test money::adds ... ignored", "money::adds"),
            ("test money::adds ... ignored, needs a bank", "money::adds"),
            (
                "        SKIP [         ] (1/3) shop money::adds",
                "shop money::adds",
            ),
            (
                "tests/test_money.py::test_adds[a b] SKIPPED (no bank) [ 50%]",
                "tests/test_money.py::test_adds[a b]",
            ),
            (
                "tests/test_money.py::test_adds XFAIL (later) [ 50%]",
                "tests/test_money.py::test_adds",
            ),
            (
                "tests/test_money.py::test_adds XPASS [ 50%]",
                "tests/test_money.py::test_adds",
            ),
            ("    --- SKIP: TestMoney/adds (0.00s)", "TestMoney/adds"),
            ("  ○ skipped adds money", "adds money"),
            (
                " ↓ src/money.test.ts > adds money",
                "src/money.test.ts > adds money",
            ),
            ("MoneyTest > adds() SKIPPED", "MoneyTest > adds()"),
            ("ok 2 - adds money # SKIP no bank", "adds money"),
            ("ok 3 - adds money # TODO later", "adds money"),
            ("not ok 4 - adds money # TODO later", "adds money"),
        ] {
            assert_eq!(read(line), Some((name.into(), SKIPPED)), "{line}");
        }
    }

    #[test]
    fn a_run_with_too_many_names_says_so() {
        let ran = |most: usize, line: fn(usize) -> String| {
            let mut names = Names::default();
            names.add("test money::adds ... ok");
            for number in 1..most {
                names.add(&line(number));
            }
            let is_cut = names.clone().ran().is_cut;
            names.add(&line(most));
            [is_cut, names.ran().is_cut]
        };
        assert_eq!(
            ran(MOST_PASSED, |number| format!("test a{number} ... ok")),
            [false, true]
        );
        assert_eq!(
            ran(MOST, |number| format!("test a{number} ... ignored")),
            [false; 2]
        );
        let mut names = Names::default();
        for number in 0..=MOST {
            names.add(&format!("test a{number} ... ignored"));
        }
        assert!(names.ran().is_cut);
    }

    #[test]
    fn a_large_repo_can_have_more_passed_tests_than_failed_ones() {
        let mut names = Names::default();
        for number in 0..25_000 {
            names.add(&format!("test a{number} ... ok"));
        }
        let ran = names.ran();
        assert!(!ran.is_cut);
        assert_eq!(ran.tests.len(), 25_000);

        let mut names = Names::default();
        for number in 0..=MOST {
            names.add(&format!("test a{number} ... FAILED"));
        }
        assert!(names.ran().is_cut);
    }

    #[test]
    fn the_names_of_passed_tests_are_bounded_in_bytes_too() {
        let mut names = Names::default();
        let name = "a".repeat(MOST_NAME - 1);
        for number in 0..MOST_PASSED_BYTES / MOST_NAME + 100 {
            names.add(&format!("test {number}{name} ... ok"));
        }
        assert!(names.ran().is_cut);
    }

    #[test]
    fn other_lines_have_no_name() {
        for line in [
            "",
            "test result: ok. 3 passed; 0 failed",
            "ok  \tshop/money\t0.003s",
            "BUILD FAILED",
            "> Task :shop:test FAILED",
            "pays PASSED",
            " PASSED",
            " FAILED",
            "PASS",
            "ok",
        ] {
            assert_eq!(read(line), None, "{line}");
        }
    }

    #[test]
    fn what_looks_like_a_time_stays_apart() {
        for (line, name, short) in [
            ("✔ waits 5ms", "waits 5ms", "waits"),
            ("✔ waits (1.2 s)", "waits (1.2 s)", "waits"),
            ("✔ waits 5ms (0.88ms)", "waits 5ms (0.88ms)", "waits 5ms"),
            ("✓ waits 5ms (retry x2)", "waits 5ms", "waits"),
            ("✔ waits 5", "waits 5", "waits 5"),
        ] {
            let (test, _) = verdict(line).expect(line);
            assert_eq!((&*test.name, test.short()), (name, short), "{line}");
        }
    }

    /// Any of the passed ones could be among those that nobody remembers.
    #[test]
    fn with_too_many_failures_nobody_has_surely_passed() {
        let ran = |failures: usize| {
            let failures = (0..failures).map(|n| format!("test a{n} ... FAILED"));
            let lines: Vec<String> = ["test a0 ... ok".into(), "test pays ... ok".into()]
                .into_iter()
                .chain(failures)
                .collect();
            tests_in(lines.iter().map(String::as_str)).tests
        };
        assert_eq!(names_of_passed(&ran(3)), ["pays"]);
        assert!(names_of_passed(&ran(MOST)).is_empty());
    }
}
