//! Tables of a test: a list that is bound once to a name and that nothing can empty.
//!
//! A name can only be used for loops then. Whatever else is done with it could change it.
//!
//! # What this doesn't see
//!
//! - Another file of the same package of Go that changes a table at the top of this one.

use std::cell::RefCell;
use std::collections::HashMap;

use super::super::scan::{Scan, Tongue};
use super::super::statements::statement_end;
use super::loops::{end_of_list, is_list_of_go};
use super::runs::{Range, on_level};
use super::sure::Sure;

/// The names that loops of a file go through.
pub(super) struct Tables<'a> {
    /// Where else each of them stands than in the head of a loop, in the order of the file.
    others: HashMap<&'a str, Vec<usize>>,
    /// Those of them that aren't `cards := ...`, which could be a new name.
    old: HashMap<&'a str, Vec<usize>>,
    /// Whether a statement binds a list, by its first token. Many loops can share one.
    lists: RefCell<HashMap<usize, bool>>,
}

impl<'a> Tables<'a> {
    pub(super) fn of(scan: &Scan<'a>) -> Self {
        let mut others: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut old: HashMap<&str, Vec<usize>> = HashMap::new();
        if matches!(scan.tongue(), Tongue::Rust | Tongue::Go) {
            let all = 0..scan.tokens.len();
            let heads = all.clone().filter(|&i| is_in_head(scan, i));
            others.extend(heads.map(|i| (scan.code(i), Vec::new())));
            for i in all.filter(|&i| !is_in_head(scan, i)) {
                if let Some(others) = others.get_mut(scan.code(i)) {
                    others.push(i);
                    if scan.code(i + 1) != ":" || scan.code(i + 2) != "=" {
                        old.entry(scan.code(i)).or_default().push(i);
                    }
                }
            }
        }
        Self {
            others,
            old,
            lists: RefCell::default(),
        }
    }

    /// Whether the name in the head of a loop surely stands for a list with something in
    /// it. `test` is the code that the loop is a statement of.
    pub(super) fn has(&self, scan: &Scan, sure: &Sure, at: usize, test: Range) -> bool {
        if !is_in_head(scan, at) {
            return false;
        }
        let others = self
            .others
            .get(scan.code(at))
            .map_or(&[][..], Vec::as_slice);
        let of_test = &others[others.partition_point(|i| *i < test.0)..];
        let of_test = &of_test[..of_test.partition_point(|i| *i < test.1)];
        match of_test {
            [bound] => {
                let is_beside = scan.outer(*bound) == scan.outer(at);
                *bound < at && is_beside && self.binds(scan, sure, *bound)
            }
            [] => scan.tongue() == Tongue::Go && self.has_in_file(scan, sure, at, others),
            _ => false,
        }
    }

    /// `var cards = []int{1, 2}` at the top of a file of Go.
    fn has_in_file(&self, scan: &Scan, sure: &Sure, at: usize, others: &[usize]) -> bool {
        let around = std::iter::successors(Some(at), |&i| scan.outer(i)).last();
        let function = around.map_or((0, 0), |open| scan.inside(open));
        let inside = others.partition_point(|i| *i < function.0);
        let is_inside = others.get(inside).is_some_and(|i| *i < function.1);
        // In another function, `cards := ...` is another one.
        let old = self.old.get(scan.code(at)).map_or(&[][..], Vec::as_slice);
        let [bound] = *old else {
            return false;
        };
        !is_inside && scan.outer(bound).is_none() && self.binds(scan, sure, bound)
    }

    /// Whether a statement only gives a list with something in it to the name at `bound`.
    fn binds(&self, scan: &Scan, sure: &Sure, bound: usize) -> bool {
        let known = self.lists.borrow().get(&bound).copied();
        known.unwrap_or_else(|| {
            let is_list = binds_list(scan, sure, bound);
            self.lists.borrow_mut().insert(bound, is_list);
            is_list
        })
    }
}

fn binds_list(scan: &Scan, sure: &Sure, bound: usize) -> bool {
    let is_let = matches!(scan.before(bound), "let" | "var");
    let from = bound - usize::from(is_let);
    // `if cards := pay(); ok {` and `#[cfg(windows)] let cards = ...` are none.
    let is_start = from == 0
        || matches!(scan.before(from), ";" | "{" | "}")
        || scan.tongue() == Tongue::Go && scan.is_first(from);
    let to = statement_end(scan, from, scan.tokens.len());
    let to = to - usize::from(scan.code(to - 1) == ";");
    let next = bound + 1;
    let is_list = if scan.tongue() == Tongue::Rust {
        // `let cards: [u8; 2] = [1, 2];`
        let value = on_level(scan, (next, to)).find(|&i| scan.code(i) == "=");
        is_let && value.and_then(|i| end_of_list(scan, sure, i + 1)) == Some(to)
    } else if is_let {
        scan.code(next) == "=" && is_list_of_go(scan, (next + 1, to))
    } else {
        scan.code(next) == ":" && scan.code(next + 1) == "=" && is_list_of_go(scan, (next + 2, to))
    };
    is_start && is_list
}

/// `in cards {`, `in &cards {` and `range cards {`
fn is_in_head(scan: &Scan, i: usize) -> bool {
    let word = match scan.tongue() {
        Tongue::Go => "range",
        Tongue::Rust => "in",
        _ => return false,
    };
    let is_lent = scan.tongue() == Tongue::Rust && scan.before(i) == "&";
    let before = i - usize::from(is_lent);
    scan.is_word(i) && scan.code(i + 1) == "{" && scan.before(before) == word
}
