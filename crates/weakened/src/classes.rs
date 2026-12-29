//! The classes around a test in a Python file.

use super::python_lines::lines;
use super::scan::{Scan, Tongue};

/// The names of the classes around the line with this number, from outside. `None` if a
/// function is around it too, or if nobody can read the file. The number is the one of a
/// test from [`super::tests_named`].
pub fn classes_around(source: &str, line: u32) -> Option<Vec<&str>> {
    let scan = Scan::new(source, Tongue::Python).ok()?;
    if scan.unbalanced.is_some() {
        return None;
    }
    let lines = lines(&scan);
    let at = lines.iter().rposition(|it| scan.line(it.from) <= line)?;
    let mut inner = lines[at].indent;
    let mut classes = Vec::new();
    for outer in lines[..at].iter().rev() {
        if outer.indent >= inner {
            continue;
        }
        inner = outer.indent;
        let next = scan.code(outer.from + 1);
        match scan.code(outer.from) {
            "class" => classes.push(next),
            "def" => return None,
            "async" if next == "def" => return None,
            _ => {}
        }
    }
    classes.reverse();
    Some(classes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Around the last line.
    fn around(text: &str) -> Option<Vec<&str>> {
        let count = text.lines().count();
        classes_around(text, count.try_into().expect("a few lines"))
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

async def make_later():
    class TestMade:
        def test_visa(self): pass

def test_visa(): pass
";
        let around = |line| classes_around(text, line);
        assert_eq!(around(2), Some(vec!["TestCard"]));
        assert_eq!(around(14), Some(vec!["TestPay", "TestYen"]));
        assert_eq!(around(16), Some(vec!["TestPay"]));
        assert_eq!(around(20), None);
        assert_eq!(around(24), None);
        assert_eq!(around(26), Some(vec![]));
        assert_eq!(around(0), None);
    }

    /// Expected output often stands there.
    #[test]
    fn texts_and_brackets_at_the_left_edge_end_no_class() {
        for before in [
            "def test_one(self):\n        same(show(), \"\"\"\\\nline\n\"\"\")",
            "SQL = \"\"\"\nselect 1\n\"\"\"",
            "CODE = \"\"\"\nclass TestCard:\n    pass\n\"\"\"",
            "CODE = '''\ndef pay():\n  pass\n'''",
            "both = f(\n1, 2)",
            "both = 1 + \\\n2",
            "@skip",
        ] {
            let text = format!("class TestPay:\n    {before}\n    def test_visa(self): pass");
            assert_eq!(around(&text), Some(vec!["TestPay"]), "{text}");
        }
        assert_eq!(
            around("@fast\nclass TestPay(A[int]):\n\tdef test_visa(self): pass"),
            Some(vec!["TestPay"])
        );
    }

    #[test]
    fn a_file_that_nobody_can_read_has_no_classes() {
        for open in ["rate = (1", "a = \"\"\""] {
            let text = format!("class TestPay:\n    {open}\n    def test_visa(self): pass");
            assert_eq!(around(&text), None, "{text}");
        }
    }
}
