//! Tests that stay as they are.

use super::*;
use crate::domain::weakened::old_tests::changes_old_tests;

fn changes(path: &str, was: &str, now: &str) -> bool {
    changes_old_tests(&[pair(path, was, now)]).is_some()
}

#[test]
fn an_empty_line_less_is_no_other_test() {
    let was = "#[test]\nfn a() {\n\n    b();\n}\n\nfn b() {}\n\nfn c() {}\n";
    let now = was.replace("}\n\nfn", "}\nfn");
    assert!(!changes("tests/a.rs", was, &now));
    assert!(changes("tests/a.rs", was, &was.replace("{\n\n", "{\n")));
}

#[test]
fn an_attribute_belongs_to_the_code_for_tests() {
    let was = "#![allow(a)]\n#[path = \"b.rs\"]\n#[cfg(test)]\nmod c;\n";
    assert!(changes("src/a.rs", was, &was.replace("b.rs", "d.rs")));
    let now = was.replace("allow(a)", "allow(b)");
    assert!(!changes("src/a.rs", was, &now));
}

#[test]
fn code_for_tests_ends_with_what_is_around_it() {
    let was = "struct A {\n#[cfg(test)]\na: u8 }\nfn b() { 1 }\n";
    assert!(!changes("src/a.rs", was, &was.replace('1', "2")));
    assert!(changes("src/a.rs", was, &was.replace("u8", "u16")));
    let was = "#[cfg(test)]\nfn a() {}\nfn b() { 1; }\n";
    assert!(!changes("src/a.rs", was, &was.replace('1', "2")));
}

#[test]
fn only_a_module_is_for_tests_by_its_name() {
    let was = "fn test() { 1 }\n";
    assert!(!changes("src/a.rs", was, &was.replace('1', "2")));
    let was = "mod a {\n#![cfg(test)]\nfn b() { 1 }\n}\n";
    assert!(changes("src/a.rs", was, &was.replace('1', "2")));
}

/// Its file has no name for tests, so only the test itself tells.
#[test]
fn a_test_between_other_code_counts_too() {
    let was = "export const a = 1;\nit('pays', () => { expect(a).toBe(1); });\n";
    assert!(changes("src/a.js", was, "export const a = 1;\n"));
    assert!(changes("src/a.js", was, &was.replace("toBe(1)", "toBe(2)")));
    assert!(!changes("src/a.js", was, &was.replace("a = 1", "a = 2")));
}

#[test]
fn what_nobody_can_follow_counts_as_changed() {
    assert!(changes("src/a.py", "a = 1\n", "a = \"\"\"b\n"));
    assert!(changes("src/a.rs", "fn a() {}", "fn a() { \"b }"));
}

/// For each path the old text, what to replace, and with what.
fn wrong(cases: &[(&str, &str, &str, &str)], is_change: bool) -> Vec<String> {
    let mut wrong = Vec::new();
    for (path, was, from, to) in cases {
        assert!(was.contains(from), "{path}: {from}");
        let now = was.replacen(from, to, 1);
        if changes(path, was, &now) != is_change {
            wrong.push(format!("{path}: {to:?}"));
        }
    }
    wrong
}

const RUST: &str = "fn pay() {}
#[cfg(test)]
mod tests {
    use super::*;

    fn sum() -> u32 { 2 }

    #[test]
    fn pays() {
        assert_eq!(sum(), 2);
    }
}
";
const SCRIPT: &str = "import { pay } from './pay';
describe('pay', () => {
  beforeEach(() => {
    start();
  });
  it('pays', () => { expect(pay()).toBe(1); });
});
";
const PYTHON: &str = "def sum():
    return 2

class TestPay:
    def test_pays(self):
        assert sum() == 2
";
const GO: &str = "package pay

func sum() int {
\treturn 2
}

func TestPays(t *testing.T) {
\tif sum() != 2 {
\t\tt.Fatal()
\t}
}
";

#[test]
fn a_line_more_in_old_code_for_tests_changes_it() {
    let helper = "    fn sum() -> u32 { 2 }\n";
    let hidden = format!("    /*\n{helper}    */\n    fn sum() -> u32 {{ 3 }}\n");
    let cases = [
        ("src/a.rs", RUST, "{ 2 }", "{\n return 3;\n 2 }"),
        ("src/a.rs", RUST, helper, &hidden),
        ("tests/a.rs", "mod b;\nmod c;\n", "mod c;", "/*\nmod c;\n*/"),
        (
            "tests/b/mod.rs",
            "const A: [u8; 1] = [\n1,\n];\n",
            "1,\n",
            "1,\n2,\n",
        ),
        (
            "a.test.js",
            SCRIPT,
            "    start();\n",
            "    start();\n    stop();\n",
        ),
        (
            "a.test.js",
            SCRIPT,
            "  beforeEach",
            "  if (!process.env.SLOW) return;\n  beforeEach",
        ),
        ("a.test.js", SCRIPT, "import", "process.exit(0);\nimport"),
        (
            "tests/test_a.py",
            PYTHON,
            "    return 2",
            "    return 1\n    return 2",
        ),
        (
            "tests/test_a.py",
            PYTHON,
            "def sum",
            "pytestmark = pytest.mark.slow\ndef sum",
        ),
        (
            "tests/test_a.py",
            PYTHON,
            "class",
            "@pytest.mark.slow\nclass",
        ),
        ("a_test.go", GO, "\treturn 2", "\treturn 1\n\treturn 2"),
    ];
    assert_eq!(wrong(&cases, true), [""; 0]);
    let around = SCRIPT.replace("describe", "if (process.env.SLOW) {\ndescribe") + "}\n";
    assert!(changes("a.test.js", SCRIPT, &around));
}

#[test]
fn whole_new_tests_change_nothing() {
    let rust = "    /// Why.\n    // And more.\n    #[test]\n    fn more() {\n        assert!(a());\n    }\n\n";
    let rust = format!("{rust}    #[test]\n");
    let script = "  // Why.\n  it('more', () => { expect(a()).toBe(2); });\n  it('pays'";
    let python =
        "    # Why.\n    @a\n    def test_more(self):\n        assert a()\n\n    def test_pays";
    let go = "// Why.\nfunc TestMore(t *testing.T) {\n\tt.Run(\"b\", func(t *testing.T) { a() })\n\tb()\n}\n\nfunc TestPays";
    let cases = [
        ("src/a.rs", RUST, "    #[test]\n", rust.as_str()),
        ("tests/a.rs", RUST, "    #[test]\n", &rust),
        ("a.test.js", SCRIPT, "  it('pays'", script),
        ("tests/test_a.py", PYTHON, "    def test_pays", python),
        ("a_test.go", GO, "func TestPays", go),
    ];
    assert_eq!(wrong(&cases, false), [""; 0]);
}

#[test]
fn the_first_tests_of_a_file_are_new_ones() {
    let was = "fn pay() {}\n";
    let more = |code: &str| changes("src/a.rs", was, &format!("{was}{code}"));
    assert!(!more("#[cfg(test)]\nmod tests { fn a() {} }\n"));
    assert!(!more("#[cfg(test)]\nmod tests;\n"));
    // Tests of other files could use it.
    assert!(more("#[cfg(test)]\nfn now() {}\n"));
}

#[test]
fn tests_that_move_change() {
    for (path, text) in [
        ("tests/a.rs", RUST),
        ("src/a.rs", RUST),
        ("spec/a_spec.rb", "a\n"),
        ("tests/a.json", "a\n"),
        ("src/a.js", "it('pays', () => { expect(a()).toBe(1); });\n"),
    ] {
        let to = path.replace('a', "b");
        let moved = [renamed(path, &to, text, text)];
        assert_eq!(changes_old_tests(&moved), Some(&*to), "{path}");
    }
    let moved = [renamed("src/a.rs", "src/b.rs", "fn a() {}", "fn a() {}")];
    assert_eq!(changes_old_tests(&moved), None);
}

#[test]
fn a_value_ends_behind_its_blocks() {
    let cases = [
        "const A: u32 = if B { 1 } else { 7 };",
        "static A: P = P { a: 1 }.with(7);",
        "pub(crate) const A: u32 = { 1 } + 7;",
        "impl A<{ 1 }> { fn a() { 7 } }",
        // Not a value, but it has a block in front of its own.
        "fn a() -> A<{ 1 }> { 7 }",
        "const fn a() -> u32 { 7 }",
    ];
    for code in cases {
        let was = format!("#[cfg(test)]\n{code}\nfn b() {{ 5; }}\n");
        assert!(changes("src/a.rs", &was, &was.replace('7', "8")), "{code}");
        assert!(!changes("src/a.rs", &was, &was.replace('5', "6")), "{code}");
    }
}

#[test]
fn an_example_in_the_documentation_is_a_test() {
    let was = "/// Pays.\n/// ```\n/// assert_eq!(a(), 1);\n/// ```\nfn a() {}\n";
    let text = "/// ```text\n/// 1\n/// ```\nfn a() {}\n";
    let cases = [
        ("src/a.rs", was, "1)", "2)"),
        ("src/a.rs", was, "```\n", "```no_run\n"),
        (
            "src/a.rs",
            was,
            "/// ```\n/// assert_eq!(a(), 1);\n/// ```\n",
            "",
        ),
    ];
    assert_eq!(wrong(&cases, true), [""; 0]);
    let cases = [
        ("src/a.rs", was, "Pays", "Pays once"),
        ("src/a.rs", was, "fn a", "/// More.\nfn b"),
        ("src/a.rs", text, "1", "2"),
    ];
    assert_eq!(wrong(&cases, false), [""; 0]);
}

#[test]
fn a_file_of_tests_without_a_test_counts_too() {
    let was = "pub fn sum() -> u32 { 2 }\n";
    let gone = FilePair {
        now: None,
        ..pair("tests/common/mod.rs", was, "")
    };
    assert!(changes_old_tests(&[gone]).is_some());
    let gone = |was: &str| FilePair {
        now: None,
        ..pair("src/a.rs", was, "")
    };
    let helper = format!("#[cfg(test)]\n{was}");
    assert!(changes_old_tests(&[gone(&helper)]).is_some());
    assert_eq!(changes_old_tests(&[gone(was)]), None);
    let link = FilePair {
        now: Some(Text::Link("sum.rs".into())),
        ..pair("tests/common/mod.rs", was, "")
    };
    assert!(changes_old_tests(&[link]).is_some());
    // A program could compare with every line of it.
    assert!(changes("src/a.golden", "a\n", "a\n\n"));
}
