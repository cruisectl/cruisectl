//! Libraries of Python that have checks of their own.

use std::collections::{HashMap, HashSet};

use super::super::super::scan::{BYTES, Scan, without_quotes};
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
}

/// A call of such a check.
pub(in super::super) struct LibraryCheck {
    /// Its round bracket.
    pub open: usize,
    pub has_code: bool,
}

impl<'a> Libraries<'a> {
    pub(super) fn of(scan: &Scan<'a>, around: &[Around]) -> Self {
        let mut libraries = Self::default();
        for (i, around) in around.iter().enumerate() {
            // It can bring any name along.
            if *around != Around::Else && scan.code(i) == "*" {
                return Self::default();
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
                let is_module = text.contains('.') && leads_to_check(text);
                if is_module && !is_check(text) {
                    return Self::default();
                }
                let is_check = CHECKS.iter().any(|(_, all)| all.contains(&last));
                if is_check || libraries.paths.contains_key(last) {
                    libraries.others.insert(last);
                }
            } else if *around == Around::Else && scan.before(i) != "." {
                let name = scan.code(i);
                let path = libraries.paths.get(name);
                if path.is_some_and(|path| !is_used(scan, i, path)) {
                    libraries.others.insert(name);
                }
            }
        }
        libraries
    }

    /// `assert_equal(1, 2)`, `np.testing.assert_equal(1, 2)`
    pub(super) fn check(&self, scan: &Scan, from: usize) -> Option<LibraryCheck> {
        let name = scan.code(from);
        let mut path = self.paths.get(name)?.clone();
        if self.others.contains(name) || scan.before(from) == "." {
            return None;
        }
        let mut i = from + 1;
        while scan.code(i) == "." && leads_to_check(&path) {
            path = format!("{path}.{}", scan.code(i + 1));
            i += 2;
        }
        let word = scan.code(i - 1);
        let is_it = is_check(&path) && scan.code(i) == "(" && !self.others.contains(word);
        is_it.then(|| LibraryCheck {
            open: i,
            has_code: WITH_CODE.contains(&word),
        })
    }
}

fn is_check(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(module, word)| {
        let mut all = CHECKS.iter();
        all.any(|(it, words)| *it == module && words.contains(&word))
    })
}

/// Whether a path is a check, or a module on the way to one.
fn leads_to_check(path: &str) -> bool {
    let is_on_way = |module: &str| {
        let rest = module.strip_prefix(path);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    };
    is_check(path) || CHECKS.iter().any(|(module, _)| is_on_way(module))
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
    let path: String = (start..end).map(|i| scan.code(i)).collect();
    scan.count(path.len() / BYTES);
    path
}

/// Whether a name is only used here for what it stands for, so that it keeps it:
/// `np.zeros(1)`, but not `np = 1` or `np.testing = 1`.
fn is_used(scan: &Scan, i: usize, path: &str) -> bool {
    let mut path = path.to_string();
    let mut i = i;
    if matches!(scan.before(i), "def" | "class") {
        return false;
    }
    while !is_check(&path) {
        // `Card(owner=np)`
        let is_given = scan.before(i) == "=" && matches!(scan.code(i + 1), "," | ")");
        if scan.code(i + 1) != "." {
            return is_given;
        }
        path = format!("{path}.{}", scan.code(i + 2));
        i += 2;
        if !leads_to_check(&path) {
            return true;
        }
    }
    scan.code(i + 1) == "("
}
