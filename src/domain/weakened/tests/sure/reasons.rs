//! What a doubt tells the user to look at.

use super::*;

const UNSURE: &str =
    "it seems to have a check, but nobody can tell whether it always runs or counts, look at it";
const OTHER: &str = "it calls a function of this file that may have its checks, look there";
const NONE: &str = "no check that is known here is in it, look whether it checks something";
const EARLY: &str = "it may end before it checks anything, look for what could end it early";

fn reasons(path: &str, name: &str, cases: &[(&str, &str)]) {
    for (why, source) in cases {
        let text = Text::Whole((*source).to_string());
        let named = tests_named(path, &text, &[name], true, &mut Budget::default());
        assert_eq!(named.unsure[0].why, *why, "{source}");
    }
}

#[test]
fn a_doubt_about_rust_says_where_to_look() {
    reasons(
        "p.rs",
        "a",
        &[
            (UNSURE, "#[test] fn a() { if b() { assert!(c()); } }"),
            (
                OTHER,
                "#[test] fn a() { b(1); }\nfn b(x: u8) { assert!(x == 1); }",
            ),
            (NONE, "#[test] fn a() { b(1); }"),
            (EARLY, "#[test] fn a() { if b() { return; } assert!(c()); }"),
            (EARLY, "#[test] fn a() { if b() { return; } }"),
            (NONE, "#[test] fn a() {}"),
        ],
    );
}

#[test]
fn a_doubt_about_go_says_where_to_look() {
    reasons(
        "p_test.go",
        "TestA",
        &[
            (
                UNSURE,
                "func TestA(t *testing.T) { for _, x := range b() { t.Errorf(\"%d\", x) } }",
            ),
            (
                OTHER,
                "func TestA(t *testing.T) { b(t) }\nfunc b(t *testing.T) { t.Fatal(1) }",
            ),
            (NONE, "func TestA(t *testing.T) { _ = b().Error() }"),
        ],
    );
}

#[test]
fn a_doubt_about_python_says_where_to_look() {
    reasons(
        "test_p.py",
        "test_a",
        &[
            (UNSURE, "def test_a():\n  for x in b():\n    assert x"),
            (OTHER, "def test_a():\n  b(1)\ndef b(x):\n  assert x"),
            (NONE, "def test_a():\n  b(1)"),
            (
                UNSURE,
                "import pytest\ndef test_a():\n  pytest.raises(E, b)",
            ),
            (
                UNSURE,
                "import pytest\ndef test_a():\n  for x in b():\n    pytest.fail(x)",
            ),
            (NONE, "import cards\ndef test_a():\n  cards.raises(E, b)"),
            (UNSURE, "def test_a():\n  assert (b(), 'why')"),
            (
                UNSURE,
                "import numpy as np\nc(np)\ndef test_a():\n  np.testing.assert_equal(1, b())",
            ),
            (
                UNSURE,
                "from numpy.testing import *\nimport numpy.testing as npt\ndef test_a():\n  npt.assert_equal(1, b())",
            ),
        ],
    );
}

#[test]
fn a_doubt_about_javascript_says_where_to_look() {
    reasons(
        "p.test.js",
        "a",
        &[
            (
                UNSURE,
                "it('a', () => { if (b()) { expect(1).toBe(2); } });",
            ),
            (
                OTHER,
                "const b = (x) => { c(x); };\nit('a', () => { b(1); });",
            ),
            (NONE, "it('a', () => { b(1); });"),
            (UNSURE, "it('a', () => { expect(b()).resolves.toBe(1); });"),
        ],
    );
}

#[test]
fn a_doubt_about_java_says_where_to_look() {
    reasons(
        "src/test/PTest.java",
        "a",
        &[
            (
                UNSURE,
                "import static org.junit.Assert.*;\nclass PTest { @Test void a() { if (b()) { assertTrue(c()); } } }",
            ),
            (
                OTHER,
                "import static org.junit.Assert.*;\nclass PTest { @Test void a() { b(1); } void b(int x) throws E { c(x); } }",
            ),
            (
                NONE,
                "import static org.junit.Assert.*;\nclass PTest { @Test void a() { b(1); } }",
            ),
        ],
    );
}
