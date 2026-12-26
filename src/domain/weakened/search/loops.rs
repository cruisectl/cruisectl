//! Loops that surely run at least once, because the list they go through is written in
//! their head: `for x in [1, 2] { ... }`. In Rust, Python and Go it can also be a table
//! that stands before the loop, see [`tables`].
//!
//! [`tables`]: super::tables

use super::super::scan::{Scan, Tongue};
use super::runs::{Range, on_level};
use super::tables::is_table;

/// The code of such a loop, if these tokens are one. `test` is the code of the test.
pub(super) fn code_of_loop(scan: &Scan, (from, to): Range, test: Range) -> Option<Range> {
    if scan.code(from) != "for" {
        return None;
    }
    match scan.tongue() {
        Tongue::Rust => {
            let list = behind(scan, (from, to), "in")?;
            let name = list + usize::from(scan.code(list) == "&");
            if is_table(scan, name, test) {
                return block(scan, name + 1, to);
            }
            block(scan, end_of_list(scan, list)?, to)
        }
        Tongue::Script => {
            let (first, end) = scan.inside(from + 1);
            let list = behind(scan, (first, end), "of")?;
            let is_whole = scan.skip(list) == end && is_filled(scan, list, "[");
            is_whole.then(|| block(scan, end + 1, to))?
        }
        Tongue::Python => {
            let list = behind(scan, (from, to), "in")?;
            let colon = if is_table(scan, list, test) {
                list + 1
            } else {
                end_of_list(scan, list)?
            };
            (scan.code(colon) == ":").then_some((colon + 1, to))
        }
        Tongue::Go => {
            let kind = behind(scan, (from, to), "range")?;
            if is_table(scan, kind, test) {
                return block(scan, kind + 1, to);
            }
            let open = last_block(scan, (from, to))?;
            is_list_of_go(scan, (kind, open)).then(|| block(scan, open, to))?
        }
        Tongue::Java => {
            // `new int[] {1, 2}`
            let (first, end) = scan.inside(from + 1);
            let start = behind(scan, (first, end), ":")?;
            let list = scan.partner(end.checked_sub(1)?)?;
            let is_list = scan.code(start) == "new"
                && (scan.code(start + 2), scan.code(start + 3)) == ("[", "]");
            (is_list && is_filled(scan, list, "{")).then(|| block(scan, end + 1, to))?
        }
    }
}

/// What follows a list of Rust or Python that has something in it.
pub(super) fn end_of_list(scan: &Scan, list: usize) -> Option<usize> {
    let is_python = scan.tongue() == Tongue::Python;
    let mut list = list;
    if !is_python {
        list += usize::from(scan.code(list) == "&");
        if scan.code(list) == "vec" && scan.code(list + 1) == "!" {
            list += 2;
        }
    }
    // `(cards)` is none.
    let is_list = is_filled(scan, list, "[")
        || is_python
            && is_filled(scan, list, "(")
            && on_level(scan, scan.inside(list)).any(|i| scan.code(i) == ",");
    is_list.then(|| scan.skip(list))
}

/// `[]int{1, 2}`, `[...]int{1, 2}` and `map[string]int{"visa": 1}`
pub(super) fn is_list_of_go(scan: &Scan, (from, to): Range) -> bool {
    let size = scan.inside(from);
    let is_kind = match scan.code(from) {
        "[" => (size.0..size.1).all(|i| scan.code(i) == "."),
        "map" => scan.code(from + 1) == "[",
        _ => false,
    };
    let list = to.checked_sub(1).and_then(|close| scan.partner(close));
    is_kind && list.is_some_and(|list| list > from && is_filled(scan, list, "{"))
}

/// The token behind the first one of these words.
fn behind(scan: &Scan, code: Range, word: &str) -> Option<usize> {
    let mut all = on_level(scan, code);
    all.find(|&i| scan.code(i) == word).map(|i| i + 1)
}

/// The inside of the braces that start here, if nothing follows them.
fn block(scan: &Scan, open: usize, to: usize) -> Option<Range> {
    (scan.code(open) == "{" && scan.skip(open) == to).then(|| scan.inside(open))
}

fn last_block(scan: &Scan, code: Range) -> Option<usize> {
    on_level(scan, code).filter(|&i| scan.code(i) == "{").last()
}

/// Whether this bracket has something in it that surely is one element. `[1; n]`,
/// `[...cards]` and `[x for x in cards]` can be empty.
fn is_filled(scan: &Scan, open: usize, bracket: &str) -> bool {
    let (from, to) = scan.inside(open);
    let spread = match scan.tongue() {
        Tongue::Script => Some("."),
        Tongue::Python => Some("*"),
        // `[#[cfg(windows)] 1]`
        Tongue::Rust => Some("#"),
        _ => None,
    };
    let is_made = |i: usize| matches!(scan.code(i), ";" | "for");
    let mut parts = scan.parts(from, to).into_iter();
    scan.code(open) == bracket
        && !on_level(scan, (from, to)).any(is_made)
        && parts.any(|(from, _)| Some(scan.code(from)) != spread)
}
