//! Checks in a part of a test of Go, and in a `try` of Java that catches nothing.

use super::*;

fn go(cases: &[(Say, &str)]) {
    let source = |code: &str| format!("package p\nfunc TestA(t *testing.T) {{\n\t{code}\n}}");
    let cases: Vec<_> = cases
        .iter()
        .map(|(say, code)| (*say, source(code)))
        .collect();
    check_made("p_test.go", "TestA", &cases);
}

#[test]
fn a_part_written_in_place_fails_the_test_around_it() {
    go(&[
        (Runs, "t.Run(\"visa\", func(t *testing.T) { t.Error(1) })"),
        (
            Runs,
            "b()\n\tt.Run(b(), func(tt *testing.T) {\n\t\ttt.Parallel()\n\t\ttt.Error(1)\n\t})\n\tb()",
        ),
        (
            Runs,
            "t.Run(\"visa\", func(t *testing.T) {\n\t\tif b() != 1 {\n\t\t\tt.Fatalf(\"no\")\n\t\t}\n\t})",
        ),
        (
            Runs,
            "t.Run(\"visa\", func(t *testing.T) {\n\t\tif b() {\n\t\t\tt.Error(1)\n\t\t\treturn\n\t\t}\n\t\tt.Error(1)\n\t})",
        ),
        (
            Runs,
            "cards := []struct{ name string }{{\"a\"}}\n\tfor _, x := range cards {\n\t\tt.Run(x.name, func(t *testing.T) {\n\t\t\tif b(x) { t.Error(1) }\n\t\t})\n\t}",
        ),
    ]);
}

#[test]
fn a_part_that_may_check_nothing_is_a_doubt() {
    go(&[
        (Unsure, "t.Run(\"visa\", func(t *testing.T) { b() })"),
        (Unsure, "t.Run(\"visa\", func(t *testing.T) {})"),
        (Unsure, "t.Run(\"visa\", testVisa)"),
        (
            Unsure,
            "t.Run(\"visa\", testVisa(func(t *testing.T) { t.Error(1) }))",
        ),
        (
            Unsure,
            "t.Run(\"visa\", func(t *testing.T) { t.Error(1) }, 2)",
        ),
        (Unsure, "b.Run(\"visa\", func(t *testing.T) { t.Error(1) })"),
        (Unsure, "t.Ran(\"visa\", func(t *testing.T) { t.Error(1) })"),
        (Unsure, "t.Run(\"visa\", func(t *fake.T) { t.Error(1) })"),
        (
            Unsure,
            "t.Run(\"visa\", func(b *testing.T) { t.Error2(1) })",
        ),
        (
            Unsure,
            "t.Run(\"visa\", func(t *testing.T) { t := b(); t.Error(1) })",
        ),
        (
            Unsure,
            "if b() { t.Run(\"visa\", func(t *testing.T) { t.Error(1) }) }",
        ),
        (
            Unsure,
            "b(func() { t.Run(\"visa\", func(t *testing.T) { t.Error(1) }) })",
        ),
        // Go refuses these two, so only a mistake here could make them certain.
        (
            Unsure,
            "t.Run(\"visa\", func(t *testing.T) { t.Error(1) }) && b()",
        ),
        (
            Unsure,
            "t.Run(\"visa\", func(t *testing.T) { t.Error(1) }.b)",
        ),
        (
            Unsure,
            "defer t.Run(\"visa\", func(t *testing.T) { t.Error(1) })",
        ),
        (
            Unsure,
            "go t.Run(\"visa\", func(t *testing.T) { t.Error(1) })",
        ),
        (
            Unsure,
            "t.Run(\"visa\", func(t *testing.T) {\n\t\tif b() { return }\n\t\tt.Error(1)\n\t})",
        ),
        (
            Unsure,
            "if b() { return }\n\tt.Run(\"visa\", func(t *testing.T) { t.Error(1) })",
        ),
        (
            Unsure,
            "for _, x := range cards {\n\t\tt.Run(x, func(t *testing.T) { t.Error(1) })\n\t}",
        ),
        // One more level is not followed.
        (
            Unsure,
            "t.Run(\"a\", func(t *testing.T) { t.Run(\"b\", func(t *testing.T) { t.Error(1) }) })",
        ),
    ]);
}

/// The test around it passes when a part is skipped, and says nothing about that.
#[test]
fn a_part_that_may_be_skipped_is_a_doubt() {
    go(&[
        (
            Unsure,
            "t.Run(\"visa\", func(t *testing.T) {\n\t\tif b() { t.Skip() }\n\t\tt.Error(1)\n\t})",
        ),
        (
            Unsure,
            "t.Run(\"visa\", func(t *testing.T) {\n\t\tif b() { t.SkipNow(); return }\n\t\tt.Error(1)\n\t})",
        ),
        (
            Unsure,
            "t.Run(\"visa\", func(t *testing.T) {\n\t\tif b() { t.Skipf(\"no\") }\n\t\tt.Error(1)\n\t})",
        ),
        (
            Unsure,
            "t.Run(\"visa\", func(t *testing.T) {\n\t\tleave := t.Skipf\n\t\tleave(\"\")\n\t\tt.Error(1)\n\t})",
        ),
        (
            Unsure,
            "t.Run(\"visa\", func(t *testing.T) {\n\t\tfunc() { t.Skip() }()\n\t\tt.Error(1)\n\t})",
        ),
        (
            Unsure,
            "t.Run(\"visa\", func(t *testing.T) {\n\t\tbank.needsDocker(t)\n\t\tt.Error(1)\n\t})",
        ),
        (
            Unsure,
            "t.Run(\"visa\", func(t *testing.T) {\n\t\tneedsDocker(testing.TB(t))\n\t\tt.Error(1)\n\t})",
        ),
        (
            Unsure,
            "t.Run(\"visa\", func(t *testing.T) {\n\t\tneedsDocker(t)\n\t\tt.Error(1)\n\t})",
        ),
        (
            Unsure,
            "t.Run(\"visa\", func(t *testing.T) {\n\t\tc := bank{t: t}\n\t\tt.Error(1)\n\t})",
        ),
        (
            Unsure,
            "t.Run(\"visa\", func(t *testing.T) {\n\t\truntime.Goexit()\n\t\tt.Error(1)\n\t})",
        ),
        (
            Runs,
            "t.Run(\"visa\", func(t *testing.T) {\n\t\tt.Error(1)\n\t\tb(t)\n\t})",
        ),
    ]);
    let testify = |code: &str| {
        format!(
            "package p\nimport \"github.com/stretchr/testify/require\"\nfunc TestA(t *testing.T) {{\n\t{code}\n}}"
        )
    };
    let part = "t.Run(\"visa\", func(t *testing.T) { require.NoError(t, b()) })";
    let given = "t.Run(\"visa\", func(t *testing.T) { needs(require.NoError, t); t.Error(1) })";
    let cases = [(Runs, testify(part)), (Unsure, testify(given))];
    check_made("p_test.go", "TestA", &cases);
}

#[test]
fn a_check_in_a_try_of_java_that_catches_nothing_is_sure() {
    let source = |code: &str| {
        format!("class PTest {{\n @Test void a() throws Exception {{\n  {code}\n }}\n}}")
    };
    let cases = [
        (Runs, "try (Card c = b()) { assertEquals(1, c); }"),
        (
            Runs,
            "b();\n  try (Card c = b(); Card d = b()) {\n   c.pay();\n   assertEquals(1, c);\n  }\n  b();",
        ),
        (
            Runs,
            "for (int x : new int[] {1}) { try (Card c = b()) { assertEquals(x, c); } }",
        ),
        (Unsure, "try (Card c = b()) { c.pay(); }"),
        (
            Unsure,
            "try (Card c = b()) { assertEquals(1, c); } catch (Error e) { }",
        ),
        (
            Unsure,
            "try (Card c = b()) { assertEquals(1, c); } finally { b(); }",
        ),
        (
            Unsure,
            "try (Card c = b()) { assertEquals(1, c); } finally { return; }",
        ),
        (Unsure, "try { assertEquals(1, c); } finally { b(); }"),
        (
            Unsure,
            "try (Card c = b()) { if (c.ok()) return; assertEquals(1, c); }",
        ),
        (
            Unsure,
            "try (Card c = b()) { if (c.ok()) return; assertEquals(1, c); }\n  b();",
        ),
        (
            Unsure,
            "up: try (Card c = b()) { if (c.ok()) break up; assertEquals(1, c); }",
        ),
        (
            Unsure,
            "try (Card c = b()) { if (c.ok()) assertEquals(1, c); }",
        ),
        (
            Unsure,
            "if (b()) try (Card c = b()) { assertEquals(1, c); }",
        ),
        (
            Unsure,
            "b(() -> { try (Card c = b()) { assertEquals(1, c); } });",
        ),
        (
            Unsure,
            "for (int x : new int[] {1}) { try (Card c = b()) { if (x > 0) continue; assertEquals(x, c); } }",
        ),
    ];
    let cases: Vec<_> = cases
        .iter()
        .map(|(say, code)| (*say, source(code)))
        .collect();
    check_made("src/test/PTest.java", "a", &cases);
}

/// In Rust, the bar that begins an arm looks like the one of a closure.
#[test]
fn a_return_in_the_condition_of_an_arm_is_seen() {
    let source = |code: &str| format!("#[test]\nfn a() {{\n {code}\n assert!(c());\n}}");
    let cases = [
        (
            Unsure,
            "match x { 7 => 1, | 8 if b | { return; true } => 2, _ => 3 };",
        ),
        (
            Unsure,
            "match x { 7 => 1, | 8 | 9 if b | { return; true } => 2, _ => 3 };",
        ),
        (
            Unsure,
            "match x { 7 => 1, | y if b(y) | { return; true } => 2, _ => 3 };",
        ),
        (Unsure, "matches!(x, | 8 if b | { return; true });"),
        (Runs, "d(1, |x| { return; });"),
        (Runs, "d(1, |x: Card, (y, z)| { return; });"),
    ];
    let cases: Vec<_> = cases
        .iter()
        .map(|(say, code)| (*say, source(code)))
        .collect();
    check_made("p.rs", "a", &cases);
}
