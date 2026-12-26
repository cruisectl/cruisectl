//! Libraries of Python that have checks of their own.

use std::collections::{HashMap, HashSet};

use super::super::super::scan::{Scan, without_quotes};
use super::is_given_by_name;
use super::python::Around;

/// The checks that end a test at once if they fail, by the module that has them.
const CHECKS: [(&str, &[&str]); 4] = [
    (
        "numpy.testing",
        &[
            "assert_",
            "assert_allclose",
            "assert_almost_equal",
            "assert_array_almost_equal",
            "assert_array_equal",
            "assert_array_less",
            "assert_equal",
            "assert_raises",
            "assert_raises_regex",
        ],
    ),
    (
        // Pandas itself and some projects around it use this one.
        "pandas._testing",
        &[
            "assert_almost_equal",
            "assert_equal",
            "assert_extension_array_equal",
            "assert_frame_equal",
            "assert_index_equal",
            "assert_numpy_array_equal",
            "assert_series_equal",
        ],
    ),
    (
        "pandas.testing",
        &[
            "assert_extension_array_equal",
            "assert_frame_equal",
            "assert_index_equal",
            "assert_series_equal",
        ],
    ),
    (
        "sklearn.utils._testing",
        &[
            "assert_allclose",
            "assert_almost_equal",
            "assert_array_almost_equal",
            "assert_array_equal",
        ],
    ),
];
/// Those that need code behind them: `with assert_raises(NoMoney):`
const WITH_CODE: [&str; 2] = ["assert_raises", "assert_raises_regex"];

/// How many tokens stand at most between `from` and `import` where a check comes from.
/// Behind a longer path, a name is another one.
const MAX_PATH: usize = 8;

/// What the names of a file stand for: `np` for `numpy`, and `assert_equal` for
/// `numpy.testing.assert_equal`.
#[derive(Default)]
pub(super) struct Libraries<'a> {
    paths: HashMap<&'a str, String>,
    /// Names of checks and modules that can be another one in this file.
    others: HashSet<&'a str>,
    /// Paths of checks and modules that somebody could change, whatever name they have:
    /// `npt.assert_equal = print` changes `np.testing.assert_equal`, too.
    changed: HashSet<String>,
    /// Whether any of them can be another one.
    is_unclear: bool,
}

/// A call of such a check.
pub(in super::super) struct LibraryCheck {
    /// Its round bracket.
    pub open: usize,
    pub has_code: bool,
    /// Whether it only looks whether one value is true.
    pub has_value: bool,
}

impl<'a> Libraries<'a> {
    pub(super) fn of(scan: &Scan<'a>, around: &[Around], has_patterns: bool) -> Self {
        let mut libraries = Self::default();
        for (i, around) in around.iter().enumerate() {
            // It can bring any name along.
            if *around != Around::Else && scan.code(i) == "*" {
                libraries.is_unclear = true;
            }
            if let Some((name, path)) = import(scan, i, *around) {
                let old = libraries.paths.get(name);
                if old.is_some_and(|old| *old != path) {
                    libraries.others.insert(name);
                }
                libraries.paths.insert(name, path);
            }
        }
        libraries.paths.retain(|_, path| leads_to_check(path));
        for (i, around) in around.iter().enumerate() {
            if scan.is_text(i) {
                // `mock.patch("numpy.testing.assert_equal")`
                let text = without_quotes(scan.text(i));
                let last = text.rsplit('.').next().unwrap_or(text);
                // `mock.patch("cards.np.testing")` patches the same module.
                let mut modules = CHECKS.iter().map(|(module, _)| module.rsplit('.').next());
                let is_module = modules.any(|module| module == Some(last));
                if text.contains('.') && (is_module || leads_to_check(text) && !is_check(text)) {
                    libraries.is_unclear = true;
                }
                let is_check = CHECKS.iter().any(|(_, all)| all.contains(&last));
                if is_check || libraries.paths.contains_key(last) {
                    libraries.others.insert(last);
                }
            } else if scan.before(i) == "." {
                // `x = np` and then `x.testing.assert_equal = print`
                let is_check = CHECKS.iter().any(|(_, all)| all.contains(&scan.code(i)));
                if is_check && scan.code(i + 1) != "(" {
                    libraries.others.insert(scan.code(i));
                }
            } else if *around == Around::Else {
                let name = scan.code(i);
                let path = libraries.paths.get(name);
                if let Some(path) = path.and_then(|path| changed(scan, i, path, has_patterns)) {
                    libraries.others.insert(name);
                    libraries.changed.insert(path);
                }
            }
        }
        libraries
    }

    /// `assert_equal(1, 2)`, `np.testing.assert_equal(1, 2)`
    pub(super) fn check(&self, scan: &Scan, from: usize) -> Option<LibraryCheck> {
        let name = scan.code(from);
        let own = self.paths.get(name)?;
        let (path, open) = self.call(scan, from)?;
        // `from numpy.testing import assert_raises as fails` keeps what it needs.
        let word = path.rsplit('.').next().unwrap_or(&path);
        // A whole package that is given away, as in `getattr(np, name)`, only counts for
        // what is called through it.
        let is_changed =
            |it: &String| (path == *it || is_inside(&path, it)) && (it.contains('.') || own == it);
        let is_other = self.is_unclear
            || [name, word].iter().any(|it| self.others.contains(it))
            || self.changed.iter().any(is_changed);
        (!is_other).then(|| LibraryCheck {
            open,
            has_code: WITH_CODE.contains(&word),
            has_value: word == "assert_",
        })
    }

    /// The path of the check that is called at a token, and its round bracket. Somebody
    /// could have changed it.
    pub(super) fn call(&self, scan: &Scan, from: usize) -> Option<(String, usize)> {
        let mut path = self.paths.get(scan.code(from))?.clone();
        let mut i = from + 1;
        while scan.code(i) == "." && leads_to_check(&path) {
            path = format!("{path}.{}", scan.code(i + 1));
            i += 2;
        }
        (is_check(&path) && scan.code(i) == "(").then_some((path, i))
    }
}

/// Whether a path leads through another one: `numpy.testing` through `numpy`.
fn is_inside(path: &str, other: &str) -> bool {
    path.strip_prefix(other)
        .is_some_and(|rest| rest.starts_with('.'))
}

fn is_check(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(module, word)| {
        let mut all = CHECKS.iter();
        all.any(|(it, words)| *it == module && words.contains(&word))
    })
}

/// Whether a path is a check, or a module on the way to one.
fn leads_to_check(path: &str) -> bool {
    let mut modules = CHECKS.iter().map(|(module, _)| *module);
    is_check(path) || modules.any(|module| module == path || is_inside(module, path))
}

/// The name that an import gives to something at this token, and the whole path of it.
fn import<'a>(scan: &Scan<'a>, i: usize, around: Around) -> Option<(&'a str, String)> {
    let is_name = scan.is_word(i)
        && matches!(scan.before(i), "import" | "," | "(" | "as")
        && scan.code(i + 1) != "as";
    if !is_name {
        return None;
    }
    let name = scan.code(i);
    let is_renamed = scan.before(i) == "as";
    let path = match around {
        Around::Import if is_renamed => dotted(scan, i - 1),
        // `import numpy.testing` gives the name `numpy`.
        Around::Import => name.to_string(),
        Around::From(from, true) => {
            let words = from..i.min(from + MAX_PATH);
            let Some(end) = words.into_iter().find(|&i| scan.code(i) == "import") else {
                return Some((name, String::new()));
            };
            let thing = if is_renamed { scan.code(i - 2) } else { name };
            format!("{}.{thing}", dotted(scan, end))
        }
        Around::From(_, false) | Around::Else => return None,
    };
    Some((name, path))
}

/// The path that ends before a token: `numpy.testing` or `.cards`.
fn dotted(scan: &Scan, end: usize) -> String {
    let is_part = |&i: &usize| {
        let is_keyword = matches!(scan.code(i), "from" | "import");
        scan.code(i) == "." || scan.is_word(i) && !is_keyword
    };
    let start = (0..end).rev().take_while(is_part).last().unwrap_or(end);
    (start..end).map(|i| scan.code(i)).collect()
}

/// The path of what this use of a name could change, if it isn't a plain one:
/// `np.zeros(1)` changes nothing, but `np.testing = 1` changes `numpy.testing`.
fn changed(scan: &Scan, i: usize, path: &str, has_patterns: bool) -> Option<String> {
    let mut path = path.to_string();
    let mut i = i;
    if matches!(scan.before(i), "def" | "class") {
        return Some(path);
    }
    while !is_check(&path) {
        if scan.code(i + 1) != "." {
            return (!is_given_by_name(scan, i, has_patterns)).then_some(path);
        }
        path = format!("{path}.{}", scan.code(i + 2));
        i += 2;
        if !leads_to_check(&path) {
            return None;
        }
    }
    (scan.code(i + 1) != "(").then_some(path)
}
