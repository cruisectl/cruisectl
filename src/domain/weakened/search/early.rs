//! Whether a test surely gets to a check of its own. A run shows nothing about that: a
//! test that returns early passes as well.
//!
//! The rule is small on purpose. A test is certain only if one of the plain forms in
//! [`sure`] stands directly in its body, and nothing in the body can leave the test,
//! except its last statement. Three places in the body are as good: a loop that [`loops`]
//! knows to run, a part of a test of Go that is written in place, see [`parts`], and a
//! `try` of Java that catches nothing. All the rest is a doubt.
//!
//! # What this doesn't see
//!
//! - What a check compares, and whether it is the one that matters. One is enough, also
//!   if others stand under a condition.
//! - Functions that end the whole program, or that skip the test. The runs show both.
//! - A panic of another reason in a test with `#[should_panic]`.
//! - What only another file says about the name of a check, see [`known`], and a mock
//!   that replaces a check while the tests run.
//!
//! [`known`]: super::known
//! [`loops`]: super::loops
//! [`parts`]: super::parts
//! [`sure`]: super::sure

use std::collections::HashSet;

use super::super::scan::{Scan, Tongue};
use super::super::statements::statements;
use super::inner::end_of_function;
use super::loops::code_of_loop;
use super::parts::{code_of_part, may_be_skipped, tester};
use super::runs::{Range, Runs, on_level};
use super::sure::{Sure, is_plain_end};
use super::tables::Tables;
use super::unclear::Unclear;

const RETURNS: Runs =
    Runs::Unknown("it may end before it checks anything, look for what could end it early");
const MAY_NOT_COUNT: Runs = Runs::Unknown(
    "it seems to have a check, but nobody can tell whether it always runs or counts, look at it",
);
const IN_OTHER: Runs =
    Runs::Unknown("it calls a function of this file that may have its checks, look there");
const UNCHECKED: Runs =
    Runs::Unknown("no check that is known here is in it, look whether it checks something");
const UNCLEAR: Runs = Runs::Unknown("only a parser could tell its texts from its code");

/// Looks for early ends in the tests of one file.
pub(super) struct Early<'a> {
    scan: &'a Scan<'a>,
    sure: Sure<'a>,
    unclear: Unclear,
    tables: Tables<'a>,
    /// The names of the functions of this file.
    functions: HashSet<&'a str>,
}

/// The names that stand for a test in its own code, as `t` in Go.
pub(super) type Own<'o> = &'o dyn Fn(&str) -> bool;

impl<'a> Early<'a> {
    pub(super) fn new(scan: &'a Scan<'a>) -> Self {
        Self {
            scan,
            sure: Sure::new(scan),
            unclear: Unclear::of(scan),
            tables: Tables::of(scan),
            functions: functions(scan),
        }
    }

    /// Whether a test with this list of statements surely checks something.
    pub(super) fn whole(&self, (from, to): Range, own: Own) -> Runs {
        let groups = joined(self.scan, (from, to));
        let mut is_checked = false;
        for (at, group) in groups.iter().enumerate() {
            let is_last = at + 1 == groups.len();
            if !is_last && self.may_leave(*group, own) {
                return RETURNS;
            }
            is_checked |= self.is_check(*group, (from, to), is_last, own);
        }
        if is_checked {
            self.clear((from, to))
        } else if groups.last().is_some_and(|last| self.may_leave(*last, own)) {
            RETURNS
        } else {
            self.unchecked((from, to))
        }
    }

    /// Where the user can look for the checks of a test that has none that surely runs.
    fn unchecked(&self, (from, to): Range) -> Runs {
        let scan = self.scan;
        let is_own = |i: usize| scan.code(i + 1) == "(" && self.functions.contains(scan.code(i));
        if (from..to).any(|i| self.sure.looks_like_check(i)) {
            MAY_NOT_COUNT
        } else if (from..to).any(is_own) {
            IN_OTHER
        } else {
            UNCHECKED
        }
    }

    /// The same for a test whose code is one value: `() => expect(1).toBe(2)`.
    pub(super) fn value(&self, value: Range, own: Own) -> Runs {
        if self.sure.is_check(value, true, own) {
            self.clear(value)
        } else {
            self.unchecked(value)
        }
    }

    /// What it means that nothing speaks against some code.
    fn clear(&self, code: Range) -> Runs {
        if self.unclear.is_in(code) {
            UNCLEAR
        } else {
            Runs::Always
        }
    }

    /// What the file says about the names of its checks.
    pub(super) fn sure(&self) -> &Sure<'a> {
        &self.sure
    }

    /// Whether some code surely gets to the token `part` in it.
    pub(super) fn before(&self, (from, to): Range, part: usize, own: Own) -> Runs {
        let scan = self.scan;
        let mut before = joined(scan, (from, to)).into_iter();
        let mut before = before.by_ref().take_while(|group| group.0 < part);
        let leaves = |(from, to): Range| {
            let jumps = |i: usize| matches!(scan.code(i), "break" | "continue");
            self.may_leave((from, to.min(part)), own)
                || to > part && self.words((from, part)).any(jumps)
        };
        if before.any(leaves) {
            RETURNS
        } else {
            self.clear((from, part))
        }
    }

    /// Whether a statement in the code of a test surely checks something.
    fn is_check(&self, code: Range, test: Range, is_last: bool, own: Own) -> bool {
        match code_of_loop(self.scan, (&self.sure, &self.tables), code, test) {
            Some(inner) => !self.may_leave(code, own) && self.checks_each(inner, own),
            None => self.is_plain_check(code, is_last, own) || self.is_part(code, own),
        }
    }

    /// `t.Run("visa", func(t *testing.T) { t.Error(1) })`
    fn is_part(&self, code: Range, own: Own) -> bool {
        let scan = self.scan;
        if scan.tongue() != Tongue::Go || !own(scan.code(code.0)) {
            return false;
        }
        let Some(inner) = code_of_part(scan, code) else {
            return false;
        };
        let Some(tester) = tester(scan, &self.sure, inner) else {
            return false;
        };
        let own = |name: &str| name == tester;
        let groups = joined(scan, inner);
        let last = groups.len();
        let is_check = |(at, it): (usize, &Range)| self.is_plain_check(*it, at + 1 == last, &own);
        let check = groups.iter().enumerate().find(|it| is_check((it.0, it.1)));
        let until = check.map(|(_, it)| it.1);
        let leaves = |it: &Range| self.may_leave(*it, &own);
        !groups[..last.saturating_sub(1)].iter().any(leaves)
            && until.is_some_and(|until| !may_be_skipped(scan, &self.sure, inner, (tester, until)))
    }

    /// Whether each round of a loop surely gets to a check.
    fn checks_each(&self, code: Range, own: Own) -> bool {
        let jumps = |i: usize| matches!(self.scan.code(i), "break" | "continue");
        let mut groups = joined(self.scan, code).into_iter();
        !self.words(code).any(jumps)
            && groups.any(|it| self.is_plain_check(it, false, own) || self.is_part(it, own))
    }

    fn is_plain_check(&self, (from, to): Range, is_last: bool, own: Own) -> bool {
        let scan = self.scan;
        if is_last && scan.code(from) == "return" {
            return !self.may_leave((from + 1, to), own)
                && self.sure.is_check((from + 1, to), true, own);
        }
        if scan.tongue() == Tongue::Go && scan.code(from) == "if" {
            return self.fails_if((from, to), own);
        }
        if let Some(inner) = code_of_try(scan, (from, to)) {
            let jumps = |i: usize| matches!(scan.code(i), "break" | "continue");
            let mut inside = statements(scan, inner.0, inner.1).into_iter();
            return !self.may_leave((from, to), own)
                && !self.words((from, to)).any(jumps)
                && inside.any(|it| self.sure.is_check((it.from, it.to), false, own));
        }
        // Only the last one could have a `return` in it.
        !(is_last && self.may_leave((from, to), own)) && self.sure.is_check((from, to), false, own)
    }

    /// `if got != want { t.Error(got) }`, which is how Go checks something.
    fn fails_if(&self, (from, to): Range, own: Own) -> bool {
        let scan = self.scan;
        let mut head = on_level(scan, (from + 1, to));
        let Some(open) = head.find(|&i| scan.code(i) == "{") else {
            return false;
        };
        // With an `&&` or a `!(...)`, a part of it can say that there is nothing to check.
        let is_split = (from..open).any(|i| {
            let signs = (scan.code(i), scan.code(i + 1));
            matches!(signs, ("&", "&") | ("!", "("))
        });
        let start = on_level(scan, (from, open)).filter(|&i| scan.code(i) == ";");
        let start = start.last().unwrap_or(from) + 1;
        if is_split || super::super::statements::fixed(scan, start, open).is_some() {
            return false;
        }
        for statement in statements(scan, scan.inside(open).0, scan.inside(open).1) {
            let it = (statement.from, statement.to);
            if self.sure.is_failure(it, own) {
                return true;
            }
            if self.may_leave(it, own) {
                return false;
            }
        }
        false
    }

    /// The tokens of some code, without those in functions in it.
    fn words(&self, (from, to): Range) -> impl Iterator<Item = usize> {
        let scan = self.scan;
        let mut i = from;
        std::iter::from_fn(move || {
            while i < to {
                match end_of_function(scan, i) {
                    Some(end) => i = end.max(i + 1),
                    None => {
                        i += 1;
                        return Some(i - 1);
                    }
                }
            }
            None
        })
    }

    /// Whether something in some code can end the test, so that it passes.
    fn may_leave(&self, code: Range, own: Own) -> bool {
        let scan = self.scan;
        self.words(code)
            .any(|i| is_end(scan, i) && !self.is_shown(i, own) || self.sure.is_leaving_macro(i))
    }

    /// Whether a run shows this `return`, as in `t.Skip(); return`.
    fn is_shown(&self, i: usize, own: Own) -> bool {
        let scan = self.scan;
        if scan.tongue() != Tongue::Go {
            return false;
        }
        let end = i - usize::from(scan.before(i) == ";");
        let close = end.checked_sub(1).filter(|_| scan.code(i) == "return");
        let open = close.and_then(|close| scan.partner(close));
        let Some(start) = open.and_then(|open| open.checked_sub(3)) else {
            return false;
        };
        let is_alone = scan.is_first(start) || matches!(scan.before(start), "{" | ";" | "}");
        is_alone && self.sure.is_shown((start, end), own)
    }
}

/// The names behind `fn`, `func`, `def` and `function`, those of methods, and of what gets
/// a function in JavaScript.
fn functions<'a>(scan: &Scan<'a>) -> HashSet<&'a str> {
    let is_named = |i: usize| match scan.before(i) {
        "fn" | "func" | "def" | "function" => true,
        "const" | "let" => {
            let start = i + 2 + usize::from(scan.code(i + 2) == "async");
            scan.code(i + 1) == "=" && matches!(scan.code(start), "(" | "function")
        }
        // `void pays() {` and `void pays() throws Exception {`
        _ => {
            scan.tongue() == Tongue::Java
                && scan.code(i + 1) == "("
                && matches!(scan.code(scan.skip(i + 1)), "{" | "throws")
        }
    };
    let all = (0..scan.tokens.len()).filter(|&i| scan.is_word(i) && is_named(i));
    all.map(|i| scan.code(i)).collect()
}

/// The code of a `try` of Java that catches nothing: `try (Card card = pay()) { ... }`.
fn code_of_try(scan: &Scan, (from, to): Range) -> Option<Range> {
    let is_try =
        scan.tongue() == Tongue::Java && scan.code(from) == "try" && scan.code(from + 1) == "(";
    let open = is_try.then(|| scan.skip(from + 1))?;
    (scan.code(open) == "{" && scan.skip(open) == to).then(|| scan.inside(open))
}

/// Whether this word ends the function around it, or the whole program.
fn is_end(scan: &Scan, i: usize) -> bool {
    matches!(scan.code(i), "return" | "goto") || is_plain_end(scan, i)
}

/// The statements of some code. What belongs together is one of them: an `if` and its
/// `else`, a `try` and its `except`.
fn joined(scan: &Scan, (from, to): Range) -> Vec<Range> {
    let mut groups: Vec<(Range, usize)> = Vec::new();
    for it in statements(scan, from, to) {
        let goes_on = matches!(
            scan.code(it.from),
            "else" | "elif" | "except" | "catch" | "finally"
        );
        // `for i := 0; i < 9; i++ {`
        let is_head = |((start, _), parts): (Range, usize)| {
            matches!(scan.code(start), "for" | "if" | "switch")
                && scan.tongue() == Tongue::Go
                && parts < 3
                && on_level(scan, (start, it.from)).all(|i| scan.code(i) != "{")
        };
        // `for _, card := range []Card{{1}, {2}} {`
        let is_list = |((start, _), _): (Range, usize)| {
            scan.tongue() == Tongue::Go
                && scan.code(start) != "{"
                && scan.code(it.from) == "{"
                && !scan.is_first(it.from)
        };
        match groups.last_mut() {
            Some(group) if goes_on || is_head(*group) || is_list(*group) => {
                group.0.1 = it.to;
                group.1 += 1;
            }
            _ => groups.push(((it.from, it.to), 1)),
        }
    }
    groups.into_iter().map(|(group, _)| group).collect()
}
