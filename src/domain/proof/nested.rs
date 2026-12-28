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
    if let Some(end) = name.find(".py::") {
        let (file, rest) = name.split_at(end + ".py".len());
        let parts = rest.trim_start_matches("::").split("::").collect();
        return is_end(path, file).then(|| nested(parts))?;
    }
    let parts: Vec<&str> = if name.contains("::") {
        name.split("::").collect()
    } else {
        name.split('.').collect()
    };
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

/// The classes around the line with this number, from outside. `None` if a function is among
/// them.
pub(super) fn classes_around(text: &str, line: u32) -> Option<Vec<&str>> {
    let count = usize::try_from(line).ok()?;
    let lines: Vec<&str> = text.lines().take(count).collect();
    let depth = |line: &str| line.len() - line.trim_start().len();
    let mut inner = depth(lines.last()?);
    let mut classes = Vec::new();
    for line in lines.iter().rev().skip(1) {
        let words = line.trim_start();
        // The end of brackets belongs to the line where they begin.
        let is_code = !words.is_empty() && !words.starts_with(['#', ')', ']', '}']);
        if !is_code || depth(line) >= inner {
            continue;
        }
        inner = depth(line);
        if words.starts_with("def ") || words.starts_with("async def ") {
            return None;
        }
        if let Some(class) = words.strip_prefix("class ") {
            let end = class.find(|c: char| !c.is_alphanumeric() && c != '_');
            classes.push(&class[..end.unwrap_or(class.len())]);
        }
    }
    classes.reverse();
    Some(classes)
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

    #[test]
    fn the_classes_around_a_test_are_found_by_their_depth() {
        let text = "\
class TestCard:
    def test_visa(self): pass

class TestPay(
    Base,
):
    rate = {
        1: 2,
    }
# later

    class TestYen(Base):
        if True:
            def test_visa(self): pass

    def test_visa(self): pass

def make():
    class TestMade:
        def test_visa(self): pass

def test_visa(): pass
";
        let around = |line| classes_around(text, line);
        assert_eq!(around(2), Some(vec!["TestCard"]));
        assert_eq!(around(14), Some(vec!["TestPay", "TestYen"]));
        assert_eq!(around(16), Some(vec!["TestPay"]));
        assert_eq!(around(20), None);
        assert_eq!(around(22), Some(vec![]));
        assert_eq!(around(0), None);
    }
}
