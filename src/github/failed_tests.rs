//! The names of the tests that failed, as the tools that run tests write them. What
//! has no form that is known here is left out, never guessed.

use crate::domain::{LineKind, LogLine};

#[cfg(test)]
mod tests;

/// So many of one log.
pub const MOST: usize = 500;
/// Of a name. A cut one could stand for several tests, so longer ones are left out.
const MAX_CHARS: usize = 300;
/// Tests, and the texts whose examples pytest runs.
const PYTEST_FILES: [&str; 5] = [".py", ".txt", ".rst", ".md", ".ipynb"];
/// What Jest marks like a test, and what isn't one. A group of tests can have a name that
/// begins like one of these.
const JEST_NOTES: [&str; 2] = ["Console", "Test suite failed to run"];
/// These go on with more text.
const LONG_JEST_NOTES: [&str; 4] = [
    "Cannot log after tests are done.",
    "Validation Warning:",
    "Validation Error:",
    "Deprecation Warning:",
];

/// Every test once, in the order of the log.
pub fn failed_tests(lines: &[LogLine]) -> Vec<String> {
    let mut found = Found::default();
    let mut before = "";
    for line in lines {
        // The others are commands and marks of GitHub's own.
        if !matches!(line.kind, LineKind::Plain | LineKind::Error) {
            continue;
        }
        let text = line.text.trim();
        if let Some(name) = by_itself(text, before).or_else(|| found.after_others(text)) {
            found.add(name);
        }
        before = text;
        if found.names.len() == MOST {
            break;
        }
    }
    found.names
}

/// What the lines so far say about the next ones.
#[derive(Default)]
struct Found {
    names: Vec<String>,
    /// The tests of Go whose package comes below them.
    of_go: Vec<String>,
    /// The file that Jest talks about.
    of_jest: Option<String>,
    is_after_summary: bool,
    is_in_playwright: bool,
    is_in_phpunit: bool,
}

impl Found {
    fn add(&mut self, name: String) {
        let is_new = !self.names.contains(&name);
        if is_new && !name.is_empty() && name.chars().count() <= MAX_CHARS {
            self.names.push(name);
        }
    }

    /// The name in a line that needs others before it.
    fn after_others(&mut self, text: &str) -> Option<String> {
        self.go(text);
        self.is_after_summary |= text.starts_with("Summary [");
        self.nextest_again(text)
            .or_else(|| self.jest(text))
            .or_else(|| self.playwright(text))
            .or_else(|| self.phpunit(text))
    }

    /// `TRY 2 FAIL [ 0.1s] shop cart::adds`. Only the summary tells which try was the
    /// last one.
    fn nextest_again(&self, text: &str) -> Option<String> {
        let (number, rest) = text.strip_prefix("TRY ")?.split_once(' ')?;
        let is_last = self.is_after_summary && is_number(number);
        nextest(rest).filter(|_| is_last)
    }

    /// `--- FAIL: TestTotal/empty (0.00s)`, and below all of them
    /// `FAIL example.test/shop 0.003s`. A test with parts stands before them.
    fn go(&mut self, text: &str) {
        if let Some(rest) = text.strip_prefix("--- FAIL: ") {
            let name = rest.split_whitespace().next().unwrap_or_default();
            if let Some((parent, _)) = name.rsplit_once('/') {
                self.of_go.retain(|known| known != parent);
            }
            if self.of_go.len() < MOST {
                self.of_go.push(name.into());
            }
            return;
        }
        let words: Vec<&str> = text.split_whitespace().take(4).collect();
        let [outcome @ ("FAIL" | "ok"), package, time] = words[..] else {
            return;
        };
        let time = time.strip_suffix('s').unwrap_or_default();
        if time.parse::<f64>().is_err() {
            return;
        }
        for name in std::mem::take(&mut self.of_go) {
            if outcome == "FAIL" {
                self.add(format!("{package} {name}"));
            }
        }
    }

    /// `FAIL src/cart.test.js (5.1 s)`, and below it `● cart › adds`.
    fn jest(&mut self, text: &str) -> Option<String> {
        if let Some(rest) = text.strip_prefix("FAIL ") {
            let file = rest.split_once(" (").map_or(rest, |(file, _)| file);
            // The name of a project can stand before it.
            let file = file.split_whitespace().last();
            self.of_jest = file.filter(|file| file.contains('.')).map(String::from);
        } else if text.starts_with("PASS ") {
            self.of_jest = None;
        }
        let name = text.strip_prefix("● ")?;
        let is_note =
            JEST_NOTES.contains(&name) || LONG_JEST_NOTES.iter().any(|note| name.starts_with(note));
        let file = self.of_jest.as_ref().filter(|_| !is_note)?;
        Some(format!("{file} › {name}"))
    }

    /// `[chromium] › tests/cart.spec.ts:12:5 › cart › adds ───` below `1 failed`.
    fn playwright(&mut self, text: &str) -> Option<String> {
        let mut parts: Vec<&str> = text.split(" › ").collect();
        if parts.len() < 2 {
            let count = text.strip_suffix(" failed");
            self.is_in_playwright = count.is_some_and(is_number);
            return None;
        }
        let place = parts
            .iter_mut()
            .find(|part| part.contains(".spec.") || part.contains(".test."));
        let place = place.filter(|_| self.is_in_playwright)?;
        // A line can move from one commit to the next.
        *place = place.split(':').next().unwrap_or(place);
        let name = parts.join(" › ");
        Some(name.trim_end_matches(['─', ' ']).into())
    }

    /// `1) Shop\CartTest::testAdds` below `There was 1 failure:`.
    fn phpunit(&mut self, text: &str) -> Option<String> {
        if text.starts_with("There was ") || text.starts_with("There were ") {
            let kinds = [" failure:", " failures:", " error:", " errors:"];
            self.is_in_phpunit = kinds.iter().any(|kind| text.ends_with(kind));
        } else if ["FAILURES!", "ERRORS!"].contains(&text) {
            self.is_in_phpunit = false;
        }
        let (number, name) = text.split_once(") ")?;
        let is_test = self.is_in_phpunit && is_number(number) && name.contains("::");
        is_test.then(|| name.into())
    }
}

/// The name in a line that says everything itself.
fn by_itself(text: &str, before: &str) -> Option<String> {
    libtest(text)
        .or_else(|| nextest(text))
        .or_else(|| pytest(text))
        .or_else(|| gotestsum(text))
        .or_else(|| vitest(text))
        .or_else(|| unittest(text, before))
        .or_else(|| gradle(text))
        .or_else(|| maven(text))
        .or_else(|| rspec(text))
        .or_else(|| dotnet(text))
}

/// `test cart::adds ... FAILED`
fn libtest(text: &str) -> Option<String> {
    let name = text.strip_prefix("test ")?.strip_suffix(" ... FAILED")?;
    // An example in the docs is named after its line, which can move.
    let line = name.rsplit_once(" (line ").filter(|(_, line)| {
        let line = line.strip_suffix(')');
        line.is_some_and(is_number)
    });
    Some(line.map_or(name, |(name, _)| name).trim().into())
}

/// `FAIL [ 0.200s] ( 4/21) shop cart::adds`
fn nextest(text: &str) -> Option<String> {
    let (word, rest) = text.split_once(" [")?;
    let has_failed = ["FAIL", "ABORT", "TIMEOUT"].contains(&word) || word.starts_with("SIG");
    let (_, rest) = rest.split_once(']').filter(|_| has_failed)?;
    let rest = rest.trim();
    let count = rest.strip_prefix('(').and_then(|rest| rest.split_once(')'));
    let name = count.map_or(rest, |(_, name)| name.trim());
    name.contains(' ').then(|| name.into())
}

/// `FAILED tests/test_cart.py::test_total - assert 3 == 4`
fn pytest(text: &str) -> Option<String> {
    let rest = text.strip_prefix("FAILED ");
    let rest = rest.or_else(|| text.strip_prefix("ERROR "))?;
    let (file, _) = rest.split_once("::")?;
    // Programs log `ERROR cart::db: no connection`, and that is no test.
    let is_file = PYTEST_FILES.iter().any(|end| file.ends_with(end));
    if !is_file || file.contains(' ') {
        return None;
    }
    // The values of a test stand in brackets, with any text in them.
    let mut depth = 0_u32;
    let end = rest.char_indices().find(|(at, c)| {
        match c {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 0 && rest[*at..].starts_with(" - ")
    });
    Some(end.map_or(rest, |(at, _)| &rest[..at]).into())
}

/// `=== FAIL: cart TestTotal/empty (0.00s)`
fn gotestsum(text: &str) -> Option<String> {
    let rest = text.strip_prefix("=== FAIL: ")?;
    let (name, _) = rest.split_once(" (")?;
    name.contains(' ').then(|| name.into())
}

/// `FAIL  src/cart.test.ts > cart > adds`
fn vitest(text: &str) -> Option<String> {
    let name = text.strip_prefix("FAIL ")?.trim();
    name.contains(" > ").then(|| name.into())
}

/// `FAIL: test_total (tests.test_cart.CartTest)` below a line of `=`
fn unittest(text: &str, before: &str) -> Option<String> {
    let rest = text.strip_prefix("FAIL: ");
    let rest = rest.or_else(|| text.strip_prefix("ERROR: "))?;
    let end = rest.find(')').filter(|_| before.starts_with("====="))?;
    let name = &rest[..=end];
    name.contains(" (").then(|| name.into())
}

/// `CartTest > adds() FAILED`
fn gradle(text: &str) -> Option<String> {
    let name = text.strip_suffix(" FAILED")?;
    let is_test = name.contains(" > ") && !name.starts_with('>');
    is_test.then(|| name.into())
}

/// `[ERROR] shop.CartTest.adds -- Time elapsed: 0.012 s <<< FAILURE!`
fn maven(text: &str) -> Option<String> {
    let rest = text.strip_prefix("[ERROR] ")?;
    let is_end = rest.ends_with("<<< FAILURE!") || rest.ends_with("<<< ERROR!");
    let (name, _) = rest.split_once("Time elapsed:").filter(|_| is_end)?;
    let name = name.trim_end_matches([' ', '-']).trim();
    // The one for the whole class.
    (!name.starts_with("Tests run:")).then(|| name.into())
}

/// `rspec ./spec/cart_spec.rb:12 # Cart adds an item`
fn rspec(text: &str) -> Option<String> {
    let (place, name) = text.strip_prefix("rspec ")?.split_once(" # ")?;
    let place = place.trim_matches('\'').trim_start_matches("./");
    let file = place.split([':', '[']).next().unwrap_or(place);
    Some(format!("{file} {name}"))
}

/// `Failed Shop.CartTests.Adds [12 ms]`
fn dotnet(text: &str) -> Option<String> {
    let rest = text.strip_prefix("Failed ")?.strip_suffix(']')?;
    let (name, time) = rest.rsplit_once(" [")?;
    let is_time = |word: &str| ["<", "ms", "s", "m", "h"].contains(&word) || is_number(word);
    let mut words = name.split(' ');
    let first = words.next().unwrap_or_default();
    // Only values can bring spaces, and they come after the name.
    let is_name = words.next().is_none() || first.contains('(');
    (is_name && time.split(' ').all(is_time)).then(|| name.into())
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}
