//! What a doubt tells the user to look at.

use super::*;

#[test]
fn a_doubt_says_where_to_look() {
    let branch = "its checks are in a branch, a loop or a function that may not run, look there";
    let other = "it calls a function of this file that may have its checks, look there";
    let none = "no check that is known here is in it, look whether it checks something";
    let early = "it may end before it checks anything, look for what could end it early";
    let junit = "import static org.junit.Assert.*;\n";
    for (path, name, why, source) in [
        (
            "p.rs",
            "a",
            branch,
            "#[test] fn a() { if b() { assert!(c()); } }",
        ),
        (
            "p.rs",
            "a",
            other,
            "#[test] fn a() { b(1); }\nfn b(x: u8) { assert!(x == 1); }",
        ),
        ("p.rs", "a", none, "#[test] fn a() { b(1); }"),
        (
            "p.rs",
            "a",
            early,
            "#[test] fn a() { if b() { return; } assert!(c()); }",
        ),
        ("p.rs", "a", early, "#[test] fn a() { if b() { return; } }"),
        ("p.rs", "a", none, "#[test] fn a() {}"),
        (
            "p_test.go",
            "TestA",
            branch,
            "func TestA(t *testing.T) { for _, x := range b() { t.Errorf(\"%d\", x) } }",
        ),
        (
            "p_test.go",
            "TestA",
            other,
            "func TestA(t *testing.T) { b(t) }\nfunc b(t *testing.T) { t.Fatal(1) }",
        ),
        (
            "p_test.go",
            "TestA",
            none,
            "func TestA(t *testing.T) { _ = b().Error() }",
        ),
        (
            "test_p.py",
            "test_a",
            branch,
            "def test_a():\n  for x in b():\n    assert x",
        ),
        (
            "test_p.py",
            "test_a",
            other,
            "def test_a():\n  b(1)\ndef b(x):\n  assert x",
        ),
        ("test_p.py", "test_a", none, "def test_a():\n  b(1)"),
        (
            "p.test.js",
            "a",
            branch,
            "it('a', () => { if (b()) { expect(1).toBe(2); } });",
        ),
        (
            "p.test.js",
            "a",
            other,
            "const b = (x) => { c(x); };\nit('a', () => { b(1); });",
        ),
        ("p.test.js", "a", none, "it('a', () => { b(1); });"),
        (
            "src/test/PTest.java",
            "a",
            branch,
            "class PTest { @Test void a() { if (b()) { assertTrue(c()); } } }",
        ),
        (
            "src/test/PTest.java",
            "a",
            other,
            "class PTest { @Test void a() { b(1); } void b(int x) throws E { c(x); } }",
        ),
        (
            "src/test/PTest.java",
            "a",
            none,
            "class PTest { @Test void a() { b(1); } }",
        ),
    ] {
        let import = if path.contains(".java") { junit } else { "" };
        let text = Text::Whole(format!("{import}{source}"));
        let named = tests_named(path, &text, &[name], true, &mut Budget::default());
        assert_eq!(named.unsure[0].why, why, "{source}");
    }
}
