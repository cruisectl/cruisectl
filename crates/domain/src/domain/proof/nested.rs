//! Finds a test of Python that is named with its class, its module or its file.
//!
//! A test has only its own name here. But a reviewer can also name it as the programs do that
//! run it: `TestMoney.test_adds`, `tests/test_money.py::TestMoney::test_adds` or
//! `test_adds (tests.test_money.TestMoney.test_adds)`. The class counts: another one can have
//! a test of the same name that shows something else.

/// Whether a file has tests that can be named so.
fn is_python(path: &str) -> bool {
    path.strip_suffix(".py").is_some()
}

/// The classes around a test, from outside, and its own name. `None` if the name is of another
/// file, has another form, or is nothing but the own name.
pub(super) fn split<'a>(path: &str, name: &'a str) -> Option<(Vec<&'a str>, &'a str)> {
    if !is_python(path) {
        return None;
    }
    if let Some((own, place)) = name.split_once(" (") {
        let mut parts: Vec<&str> = place.strip_suffix(')')?.split('.').collect();
        // Before Python 3.11, the name isn't at the end.
        parts.pop_if(|last| *last == own);
        parts.push(own);
        return without_module(path, parts);
    }
    // Some mix the ways of the programs.
    let parts_of = |name: &'a str| -> Vec<&'a str> {
        let parts = name.split("::").flat_map(|part| part.split('.'));
        parts.collect()
    };
    if let Some(end) = name.find(".py::") {
        let (file, rest) = name.split_at(end + ".py".len());
        let parts = parts_of(rest.trim_start_matches("::"));
        return is_end(path, file).then(|| nested(parts))?;
    }
    let parts = parts_of(name);
    (parts.len() > 1).then(|| without_module(path, parts))?
}

/// Leaves out the parts at the start that lead to the file, such as `tests.test_money`.
fn without_module<'a>(path: &str, mut parts: Vec<&'a str>) -> Option<(Vec<&'a str>, &'a str)> {
    let mut counts = (1..parts.len()).rev();
    let module = counts.find(|count| is_end(path, &format!("{}.py", parts[..*count].join("/"))));
    parts.drain(..module.unwrap_or_default());
    nested(parts)
}

fn nested(mut parts: Vec<&str>) -> Option<(Vec<&str>, &str)> {
    let is_word = |part: &&str| {
        let mut letters = part.chars();
        !part.is_empty() && letters.all(|letter| letter.is_alphanumeric() || letter == '_')
    };
    if !parts.iter().all(is_word) {
        return None;
    }
    let own = parts.pop()?;
    Some((parts, own))
}

/// Whether the path is this file, as somebody names it from a folder of the repo.
fn is_end(path: &str, file: &str) -> bool {
    let outer = path.strip_suffix(file);
    outer.is_some_and(|outer| outer.is_empty() || outer.ends_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "shop/tests/test_pay.py";

    #[test]
    fn a_test_can_be_named_in_the_words_of_each_program() {
        for (name, classes) in [
            ("TestPay.test_visa", vec!["TestPay"]),
            ("TestPay::test_visa", vec!["TestPay"]),
            ("Outer.Inner.test_visa", vec!["Outer", "Inner"]),
            ("test_pay.py::TestPay::test_visa", vec!["TestPay"]),
            (
                "shop/tests/test_pay.py::TestPay::test_visa",
                vec!["TestPay"],
            ),
            ("tests/test_pay.py::TestPay.test_visa", vec!["TestPay"]),
            ("tests.test_pay::TestPay::test_visa", vec!["TestPay"]),
            ("tests/test_pay.py::test_visa", vec![]),
            ("test_pay.TestPay.test_visa", vec!["TestPay"]),
            ("tests.test_pay.TestPay.test_visa", vec!["TestPay"]),
            ("tests.test_pay.test_visa", vec![]),
            (
                "test_visa (tests.test_pay.TestPay.test_visa)",
                vec!["TestPay"],
            ),
            ("test_visa (tests.test_pay.TestPay)", vec!["TestPay"]),
        ] {
            assert_eq!(split(PATH, name), Some((classes, "test_visa")), "{name}");
        }
    }

    #[test]
    fn any_other_name_is_left_as_it_is() {
        for name in [
            "test_visa",
            "TestPay::test_visa[amex]",
            "test_pay.py::TestPay::test_visa[1.5]",
            "other.py::TestPay::test_visa",
            "pay.py::TestPay::test_visa",
            "TestPay..test_visa",
            "Visa works. It pays",
            "test_visa (tests",
            "",
        ] {
            assert_eq!(split(PATH, name), None, "{name}");
        }
        assert_eq!(split("src/pay.rs", "tests::takes_visa"), None);
    }
}
