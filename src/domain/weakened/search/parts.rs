//! Parts of a test of Go whose code is written in place:
//! `t.Run("visa", func(t *testing.T) { ... })`. A failure in one fails the test around
//! it, but a skip doesn't show there.
//!
//! # What this doesn't see
//!
//! - A run that only starts some of the parts, as `go test -run TestPay/visa` does.

use super::super::scan::Scan;
use super::known::is_argument;
use super::runs::Range;
use super::sure::Sure;

/// The name that a function with this code has for its test, if nothing in it can give
/// that another value: `func(t *testing.T) {`.
pub(super) fn tester<'a>(scan: &Scan<'a>, sure: &Sure, (from, to): Range) -> Option<&'a str> {
    let close = from.checked_sub(2).filter(|&i| scan.code(i) == ")")?;
    let given = scan.partner(close)? + 1;
    let name = scan.code(given);
    let kind = [1, 2, 3, 4].map(|next| scan.code(given + next));
    let is_tester = matches!(kind, ["*", package, ".", "T" | "F"] if sure.is_testing(package));
    let is_kept = |i: usize| {
        let next = scan.code(i + 1);
        let is_typed = next == "*" && scan.code(i + 2) == "testing";
        scan.code(i) != name || scan.before(i) == "." || next == "." || is_typed || {
            is_argument(scan, i)
        }
    };
    (is_tester && (from..to).all(is_kept)).then_some(name)
}

/// The code of a part that is a whole statement.
pub(super) fn code_of_part(scan: &Scan, (from, to): Range) -> Option<Range> {
    let to = to - usize::from(to > from && scan.code(to - 1) == ";");
    let words = [1, 2, 3].map(|next| scan.code(from + next));
    if words != [".", "Run", "("] || scan.skip(from + 3) != to {
        return None;
    }
    let (first, end) = scan.inside(from + 3);
    let parts = scan.parts(first, end);
    let [_, (func, last)] = parts.as_slice() else {
        return None;
    };
    let open = scan.skip(func + 1);
    let is_whole = scan.code(*func) == "func"
        && scan.code(func + 1) == "("
        && scan.code(open) == "{"
        && scan.skip(open) == *last;
    is_whole.then(|| scan.inside(open))
}

/// Whether a part can be skipped before it gets to the token `until`.
pub(super) fn may_be_skipped(
    scan: &Scan,
    sure: &Sure,
    (from, to): Range,
    (tester, until): (&str, usize),
) -> bool {
    let is_skip = |i: usize| matches!(scan.code(i), "Skip" | "SkipNow" | "Skipf" | "Goexit");
    // `needsDocker(t)` could skip it.
    let is_given = |i: usize| {
        let is_it = scan.code(i) == tester && scan.before(i) != "." && scan.code(i + 1) != ".";
        is_it && !sure.is_given_to_check(i)
    };
    (from..to).any(is_skip) || (from..until).any(is_given)
}
