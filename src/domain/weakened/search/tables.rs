//! Tables of a test: a list that is bound once to a name and that nothing can empty.
//!
//! A name can only be used for loops then. Whatever else is done with it could change it.
//!
//! # What this doesn't see
//!
//! - Another file of the same package of Go that changes a table at the top of this one.

use super::super::scan::{Scan, Tongue};
use super::super::statements::{statement_end, statements};
use super::loops::{end_of_list, is_list_of_go};
use super::runs::Range;

/// Whether the name in the head of a loop surely stands for a list with something in it.
/// `test` is the code around the loop.
pub(super) fn is_table(scan: &Scan, at: usize, (from, to): Range) -> bool {
    if !scan.is_word(at) || !is_in_head(scan, at) {
        return false;
    }
    let name = scan.code(at);
    // `f"{cards.clear()}"` is code in a text.
    let is_in_text = |i: usize| {
        scan.tongue() == Tongue::Python && scan.is_text(i) && scan.text(i).contains(name)
    };
    let is_other = |&i: &usize| scan.code(i) == name && !is_in_head(scan, i) || is_in_text(i);
    let mut others = (from..to).filter(is_other);
    match (others.next(), others.next()) {
        (Some(bound), None) if bound < at => {
            let mut all = statements(scan, from, to).into_iter();
            let it = all.find(|it| (it.from..it.to).contains(&bound));
            it.is_some_and(|it| binds(scan, (it.from, it.to), bound))
        }
        (None, None) if scan.tongue() == Tongue::Go => is_table_of_file(scan, name),
        _ => false,
    }
}

/// `var cards = []int{1, 2}` at the top of a file of Go.
fn is_table_of_file(scan: &Scan, name: &str) -> bool {
    let is_new = |i: usize| scan.code(i + 1) == ":" && scan.code(i + 2) == "=";
    // `cards := ...` in a function is another one.
    let is_other = |&i: &usize| scan.code(i) == name && !is_in_head(scan, i) && !is_new(i);
    let mut others = (0..scan.tokens.len()).filter(is_other);
    let (Some(bound), None) = (others.next(), others.next()) else {
        return false;
    };
    bound > 0 && scan.outer(bound).is_none() && {
        let from = bound - 1;
        binds(
            scan,
            (from, statement_end(scan, from, scan.tokens.len())),
            bound,
        )
    }
}

/// Whether a statement only gives a list with something in it to the name at `bound`.
fn binds(scan: &Scan, (from, to): Range, bound: usize) -> bool {
    let to = to - usize::from(scan.code(to - 1) == ";");
    let next = bound + 1;
    match scan.tongue() {
        Tongue::Rust => {
            // `let cards: [u8; 2] = [1, 2];`
            let mut value = std::iter::successors(Some(next), |&i| Some(scan.skip(i)));
            let value = value.by_ref().take_while(|&i| i < to);
            let value = value.into_iter().find(|&i| scan.code(i) == "=");
            let is_let = scan.code(from) == "let" && bound == from + 1;
            is_let && value.and_then(|i| end_of_list(scan, i + 1)) == Some(to)
        }
        Tongue::Python => {
            bound == from && scan.code(next) == "=" && end_of_list(scan, next + 1) == Some(to)
        }
        Tongue::Go => {
            let is_new = bound == from && scan.code(next) == ":" && scan.code(next + 1) == "=";
            let is_var = bound == from + 1 && scan.code(from) == "var" && scan.code(next) == "=";
            let value = next + if is_new { 2 } else { 1 };
            (is_new || is_var) && is_list_of_go(scan, (value, to))
        }
        Tongue::Script | Tongue::Java => false,
    }
}

/// `in cards {`, `in &cards {`, `in cards:` and `range cards {`
fn is_in_head(scan: &Scan, i: usize) -> bool {
    let (word, block) = match scan.tongue() {
        Tongue::Go => ("range", "{"),
        Tongue::Python => ("in", ":"),
        _ => ("in", "{"),
    };
    let is_lent = scan.tongue() == Tongue::Rust && scan.before(i) == "&";
    let before = i - usize::from(is_lent);
    scan.before(before) == word && scan.code(i + 1) == block
}
