//! Finds the names of the tests in what a test program writes, and how they ended.

use std::collections::BTreeSet;

use super::words::name;

/// More names than that help nobody.
const MOST: usize = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Passed,
    Failed,
    /// It didn't run, or its result doesn't count.
    Skipped,
}

/// The tests that a run names, each as the program writes it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Ran {
    /// Those that passed and never failed. None if more have failed than we can remember,
    /// since any of them could be among those.
    pub passed: Vec<String>,
    pub failed: Vec<String>,
    /// Those that were left out, or whose result doesn't count.
    pub skipped: Vec<String>,
    /// Whether there were more than we can remember.
    pub is_cut: bool,
}

/// The names of tests in the output of one run.
#[derive(Clone, Default)]
pub(super) struct Names {
    passed: Vec<String>,
    failed: BTreeSet<String>,
    skipped: Vec<String>,
    is_cut: bool,
}

impl Names {
    pub fn add(&mut self, line: &str) {
        let Some((name, end)) = verdict(line) else {
            return;
        };
        let known = match end {
            End::Passed => self.passed.len(),
            End::Failed => self.failed.len(),
            End::Skipped => self.skipped.len(),
        };
        if known >= MOST {
            self.is_cut = true;
            return;
        }
        match end {
            End::Passed => self.passed.push(name),
            End::Failed => {
                self.failed.insert(name);
            }
            End::Skipped => self.skipped.push(name),
        }
    }

    pub fn ran(self) -> Ran {
        let mut passed = self.passed;
        if self.failed.len() >= MOST {
            passed.clear();
        }
        passed.retain(|name| !self.failed.contains(name));
        Ran {
            passed,
            failed: self.failed.into_iter().collect(),
            skipped: self.skipped,
            is_cut: self.is_cut,
        }
    }
}

/// The tests that the lines of a log name.
pub fn tests_in<'a>(lines: impl Iterator<Item = &'a str>) -> Ran {
    let mut names = Names::default();
    lines.for_each(|line| names.add(line));
    names.ran()
}

/// The test that this line is about, and how it ended. It knows Cargo, nextest, pytest,
/// Go, Gradle, Jest, Vitest, Mocha and TAP. Mocha numbers those that failed, and that
/// looks like any other list.
fn verdict(line: &str) -> Option<(String, End)> {
    let line = without_codes(line);
    let line = line.trim();
    let (found, end) = cargo(line)
        .or_else(|| nextest(line))
        .or_else(|| go(line))
        .or_else(|| word(line))
        .or_else(|| mark(line))
        .or_else(|| tap(line))?;
    let found = name(found);
    (!found.is_empty()).then_some((found, end))
}

/// `test money::adds ... ok`
fn cargo(line: &str) -> Option<(&str, End)> {
    let (name, end) = line.strip_prefix("test ")?.rsplit_once(" ... ")?;
    let end = match end {
        "ok" => End::Passed,
        "FAILED" => End::Failed,
        _ if end == "ignored" || end.starts_with("ignored, ") => End::Skipped,
        _ => return None,
    };
    Some((name, end))
}

/// `PASS [   0.005s] (1/3) shop money::adds`, or `SIGSEGV [` and other words
fn nextest(line: &str) -> Option<(&str, End)> {
    let (word, line) = line.split_once(' ')?;
    let end = match word {
        "PASS" => End::Passed,
        "SKIP" => End::Skipped,
        "FAIL" | "ABORT" | "TIMEOUT" => End::Failed,
        _ if word.starts_with("SIG") => End::Failed,
        _ => return None,
    };
    let (_, name) = line.trim_start().strip_prefix('[')?.split_once(']')?;
    let name = name.trim_start();
    let counted = name
        .strip_prefix('(')
        .and_then(|name| name.split_once(") "));
    Some((counted.map_or(name, |(_, name)| name), end))
}

/// `--- PASS: TestMoney/adds (0.00s)`
fn go(line: &str) -> Option<(&str, End)> {
    let (word, rest) = line.strip_prefix("--- ")?.split_once(": ")?;
    let end = match word {
        "PASS" => End::Passed,
        "FAIL" => End::Failed,
        "SKIP" => End::Skipped,
        _ => return None,
    };
    let (name, _) = rest.rsplit_once(" (")?;
    Some((name, end))
}

/// `money.py::adds PASSED [ 50%]`, `PASSED money.py::adds` and
/// `MoneyTest > adds() PASSED`. The same with `FAILED`, which pytest follows with
/// the reason, with `ERROR` and with the words for those that were left out.
fn word(line: &str) -> Option<(&str, End)> {
    let words = [
        ("PASSED", End::Passed),
        ("FAILED", End::Failed),
        ("ERROR", End::Failed),
        ("SKIPPED", End::Skipped),
        ("XFAIL", End::Skipped),
        ("XPASS", End::Skipped),
    ];
    words.into_iter().find_map(|(word, end)| {
        if let Some(name) = line
            .strip_prefix(word)
            .and_then(|rest| rest.strip_prefix(' '))
        {
            let name = match end {
                End::Passed => name,
                _ => name.split(" - ").next().unwrap_or(name),
            };
            let is_name = name.contains("::") && !name.starts_with('[');
            return is_name.then_some((name, end));
        }
        let (name, rest) = line.rsplit_once(word)?;
        let name = name.strip_suffix(' ')?;
        let rest = rest.trim_start();
        let has_reason = end == End::Skipped && rest.starts_with('(');
        (rest.is_empty() || rest.starts_with('[') || has_reason).then_some((name, end))
    })
}

/// `✓ adds money (5 ms)`
fn mark(line: &str) -> Option<(&str, End)> {
    let left_out = line
        .strip_prefix("○ skipped ")
        .or_else(|| line.strip_prefix('↓'));
    if let Some(name) = left_out {
        return Some((name.trim(), End::Skipped));
    }
    let passed = line
        .strip_prefix(['✓', '✔'])
        .map(|name| (name, End::Passed));
    let failed = || Some((line.strip_prefix(['✕', '✗', '×', '✖'])?, End::Failed));
    let (name, end) = passed.or_else(failed)?;
    let name = name.trim();
    let in_brackets = name
        .strip_suffix(')')
        .and_then(|name| name.rsplit_once(" ("));
    let (short, time) = in_brackets
        .or_else(|| name.rsplit_once(' '))
        .unwrap_or((name, ""));
    let name = if is_duration(time) { short } else { name };
    Some((name, end))
}

/// Such as `5ms` or `1.2 s`.
fn is_duration(text: &str) -> bool {
    let number = text.strip_suffix("ms").or_else(|| text.strip_suffix('s'));
    number.is_some_and(|number| number.trim().parse::<f64>().is_ok())
}

/// `ok 1 - adds money`, with `# SKIP` or `# TODO` behind one that doesn't count
fn tap(line: &str) -> Option<(&str, End)> {
    let failed = line.strip_prefix("not ");
    let line = failed.unwrap_or(line).strip_prefix("ok ")?;
    let (number, name) = line.split_once(" - ")?;
    number.parse::<u64>().ok()?;
    if let Some((name, _)) = name.split_once(" # ") {
        return Some((name, End::Skipped));
    }
    let end = if failed.is_some() {
        End::Failed
    } else {
        End::Passed
    };
    Some((name, end))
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
            assert_eq!(verdict(line), Some((name.into(), End::Passed)), "{line}");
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
            assert_eq!(verdict(line), Some((name.into(), End::Failed)), "{line}");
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
            assert_eq!(verdict(line), Some((name.into(), End::Skipped)), "{line}");
        }
    }

    #[test]
    fn a_run_with_too_many_names_says_so() {
        let ran = |line: fn(usize) -> String| {
            let mut names = Names::default();
            names.add("test money::adds ... ok");
            for number in 1..MOST {
                names.add(&line(number));
            }
            let is_cut = names.clone().ran().is_cut;
            names.add(&line(MOST));
            [is_cut, names.ran().is_cut]
        };
        assert_eq!(
            ran(|number| format!("test a{number} ... ok")),
            [false, true]
        );
        assert_eq!(
            ran(|number| format!("test a{number} ... ignored")),
            [false; 2]
        );
        let mut names = Names::default();
        for number in 0..=MOST {
            names.add(&format!("test a{number} ... ignored"));
        }
        assert!(names.ran().is_cut);
    }

    #[test]
    fn other_lines_have_no_name() {
        for line in [
            "",
            "test result: ok. 3 passed; 0 failed",
            "ok  \tshop/money\t0.003s",
            "SKIPPED [1] tests/test_money.py:3: no a::b",
            " PASSED",
            " FAILED",
            "PASS",
            "ok",
        ] {
            assert_eq!(verdict(line), None, "{line}");
        }
    }
}
