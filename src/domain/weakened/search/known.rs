//! Which names of a file surely are the checks they are called like. A file can give any
//! of them another meaning, and then none of its checks with this name counts.
//!
//! Everywhere a name stands, it has to have one of a few plain forms: where it comes from,
//! and where it is used. Any other place could change what it means.
//!
//! # What this doesn't see
//!
//! - What only another file says: macros that `use cards::*` or `#[macro_use]` bring along,
//!   a class of the same package that is called `Assert`, and methods that a class of Java
//!   has from its base class.
//! - Names that change without standing there by themselves. In JavaScript, these are
//!   `vi.stubGlobal('expect', fake)`, `globalThis['expect'] = fake`,
//!   `globalThis.expect &&= fake` and `Object.defineProperty(globalThis, 'expect', ...)`.
//!   In Python, it is `pytest.fail, x = print, 1`, a text that has code in it, such as
//!   `exec("assert_equal = noop")` and `f"{(assert_equal := noop)}"`, what `sys.modules`
//!   puts in place of a module, `np.testing.__dict__.update(assert_equal=noop)`, and
//!   what is done with a whole package that is given away, if no check is named there:
//!   `setattr(x.testing, name, noop)` behind `x = np`, or `off(np)` from another file.
//! - Other ways of Python to replace a test: `globals()["test_visa"] = noop`, a metaclass,
//!   and `run = noop` or a `_callTestMethod` in a class of `unittest`.
//! - Conditions of Go that turn around what they ask: `if (paid || !up()) == false {`.
//!
//! Only somebody who wants to deceive writes the last three. `assert!(true)` does the same
//! for less, and it counts as a check, too.

mod go;
mod java;
mod libraries;
mod python;
mod rust;
mod script;

pub(super) use go::Packages;
pub(super) use java::Classes;
pub(super) use python::Modules;
pub(super) use rust::Macros;
pub(super) use script::Globals;

use super::super::scan::{Scan, Tongue};

pub(super) enum Known<'a> {
    Rust(Macros<'a>),
    Script(Globals),
    Python(Modules<'a>),
    Go(Packages),
    Java(Classes<'a>),
}

impl<'a> Known<'a> {
    pub(super) fn of(scan: &Scan<'a>) -> Self {
        match scan.tongue() {
            Tongue::Rust => Self::Rust(Macros::of(scan)),
            Tongue::Script => Self::Script(Globals::of(scan)),
            Tongue::Python => Self::Python(Modules::of(scan)),
            Tongue::Go => Self::Go(Packages::of(scan)),
            Tongue::Java => Self::Java(Classes::of(scan)),
        }
    }
}

/// Whether a name gets a value here: `name = 1`, but not `name == 1`.
fn is_set(scan: &Scan, i: usize) -> bool {
    scan.code(i + 1) == "=" && scan.code(i + 2) != "="
}

/// Whether a name is given to a parameter of a call here: `Card(owner=name)`. In the
/// pattern of a `case`, the same would give the name another value.
fn is_given_by_name(scan: &Scan, i: usize, has_patterns: bool) -> bool {
    // `x = name, 1` is none.
    let is_in_call = scan.outer(i).is_some_and(|open| scan.code(open) == "(");
    !has_patterns && is_in_call && scan.before(i) == "=" && matches!(scan.code(i + 1), "," | ")")
}

/// Whether a file of Python has a `match` with its patterns.
fn has_patterns(scan: &Scan) -> bool {
    let is_case = |i: usize| scan.code(i) == "case" && scan.is_first(i) && !is_set(scan, i);
    (0..scan.tokens.len()).any(is_case)
}

/// Whether this name is one of the things that a call is given: `pay(name, 1)`.
pub(super) fn is_argument(scan: &Scan, i: usize) -> bool {
    let Some(open) = scan.outer(i).filter(|open| scan.code(*open) == "(") else {
        return false;
    };
    let is_whole = matches!(scan.before(i), "(" | ",") && matches!(scan.code(i + 1), "," | ")");
    // In Go and Python, a new line can begin with `(name) = 1`.
    let is_call = open.checked_sub(1).is_some_and(|name| scan.is_word(name));
    let is_call = is_call && !scan.is_first(open);
    is_whole && is_call && !matches!(scan.before(open), "as" | "for" | "func" | "lambda")
}
