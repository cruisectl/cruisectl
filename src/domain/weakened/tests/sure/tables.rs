//! A loop over a list that stands above it. It counts only if nothing can empty that list
//! before the loop begins.

use super::*;

/// The codes of a test, with a pair of `(Runs, code)` for each.
fn codes(path: &str, name: &str, around: (&str, &str), sure: &[&str], unsure: &[&str]) {
    let made = |code: &&str| format!("{}{code}{}", around.0, around.1);
    let sure = sure.iter().map(|it| (Runs, made(it)));
    let unsure = unsure.iter().map(|it| (Unsure, made(it)));
    check_made(path, name, &sure.chain(unsure).collect::<Vec<_>>());
}

const LOOP: &str = "\n\tfor _, x := range cards {\n\t\tif x != 1 { t.Error(x) }\n\t}";

#[test]
fn a_table_of_go_that_nothing_changes_is_sure() {
    let with = |table: &str| format!("{table}{LOOP}");
    let sure = [
        with("cards := []int{1, 2}"),
        with("var cards = []int{1, 2}"),
        with("cards := [...]int{1, 2}"),
        with(
            "cards := []struct {\n\t\ta int\n\t\tb string\n\t}{\n\t\t{1, \"b\"},\n\t\t{2, \"c\"},\n\t}",
        ),
        with("cards := []*Card{{1}, {2}}\n\tb()"),
        "cards := []int{1, 2}\n\tfor i := range cards {\n\t\tt.Error(i)\n\t}".into(),
    ];
    let unsure = [
        with("cards := []int{}"),
        with("cards := [0]int{}"),
        with("cards := make([]int, 2)"),
        with("cards := b([]int{1, 2})"),
        with("cards := Cards{1, 2}"),
        with("cards := []int{1, 2}[2:]"),
        with("cards, x := []int{1, 2}, 1"),
        with("x, cards := []int{1, 2}, []int{}"),
        with("var cards []int"),
        with("cards := []int{1, 2}\n\tcards = nil"),
        with("cards := []int{1, 2}\n\tcards = cards[2:]"),
        with("cards := []int{1, 2}\n\tcards, x = nil, 1"),
        with("cards := []int{1, 2}\n\tb(&cards)"),
        with("cards := []int{1, 2}\n\tb(func() { cards = nil })"),
        with("cards := []int{1, 2}\n\tif x { return }"),
        with("if b() {\n\t\tcards := []int{1, 2}\n\t\tc(1)\n\t}"),
        with("{\n\t\tcards := []int{1, 2}\n\t}"),
        with("x.cards = []int{1, 2}"),
        with("cards = []int{1, 2}"),
        with("cards := map[string]int{\"a\": 1}"),
        with("cards := map[string]int{\"a\": 1}[\"a\"]"),
        "cards := []int{1, 2}\n\tfor _, x := range cards[2:] {\n\t\tt.Error(x)\n\t}".into(),
        "cards := []int{1, 2}\n\tfor _, x := range b.cards {\n\t\tt.Error(x)\n\t}".into(),
        "cards := []int{1, 2}\n\tfor _, x := range cards {\n\t\tif x == 1 { continue }\n\t\tt.Error(x)\n\t}".into(),
        format!("b(){LOOP}\n\tcards := []int{{1, 2}}\n\tb()"),
        LOOP.into(),
    ];
    codes(
        "p_test.go",
        "TestA",
        ("package p\nfunc TestA(t *testing.T) {\n\t", "\n}"),
        &sure.iter().map(String::as_str).collect::<Vec<_>>(),
        &unsure.iter().map(String::as_str).collect::<Vec<_>>(),
    );
}

#[test]
fn a_table_at_the_top_of_a_file_of_go_is_sure_if_the_file_only_goes_through_it() {
    let test = format!("func TestA(t *testing.T) {{{LOOP}\n}}");
    let with = |top: &str| format!("package p\n\n{top}\n\n{test}");
    let table = "var cards = []int{1, 2}";
    check_made(
        "p_test.go",
        "TestA",
        &[
            (Runs, with(table)),
            (
                Runs,
                with("var cards = []struct{ a int }{\n\t{1},\n\t{2},\n}"),
            ),
            (
                Runs,
                with(&format!("{table}\n\nfunc TestB(t *testing.T) {{{LOOP}\n}}")),
            ),
            (Unsure, with("var cards = []int{}")),
            (Unsure, with("var cards []int")),
            (Unsure, with("var cards = b()")),
            (
                Unsure,
                with(&format!("{table}\n\nfunc init() {{ cards = nil }}")),
            ),
            (
                Unsure,
                with(&format!("{table}\n\nfunc b() {{ c(&cards) }}")),
            ),
            (
                Unsure,
                with(&format!("{table}\n\nfunc b() {{ cards, x = nil, 1 }}")),
            ),
            (
                Unsure,
                with(&format!("{table}\n\nfunc b() {{ cards = cards[2:] }}")),
            ),
            (Unsure, with(&format!("func b() {{\n\t{table}\n\tc()\n}}"))),
            (
                Unsure,
                format!(
                    "package p\n{table}\nfunc TestA(t *testing.T) {{\n\tcards := b(){LOOP}\n}}"
                ),
            ),
            (
                Unsure,
                format!(
                    "package p\n{table}\nfunc TestA(t *testing.T) {{\n\tvar cards []int{LOOP}\n}}"
                ),
            ),
        ],
    );
}

#[test]
fn a_table_of_rust_that_nothing_changes_is_sure() {
    codes(
        "p.rs",
        "a",
        ("#[test]\nfn a() {\n ", "\n}"),
        &[
            "let cards = [1, 2];\n for x in cards { assert!(x); }",
            "let cards = &[1, 2];\n b();\n for x in cards { assert!(x); }",
            "let cards = vec![1, 2];\n for x in &cards { assert!(x); }",
            "let cards: [u8; 2] = [1, 2];\n for x in cards { assert!(x); }",
            "let cards: &[(&str, Vec<u8>)] = &[(\"a\", vec![])];\n for (x, y) in cards { assert!(x); }",
        ],
        &[
            "let cards = [];\n for x in cards { assert!(x); }",
            "let cards = [1; 0];\n for x in cards { assert!(x); }",
            "cards.all = [1, 2];\n for x in cards { assert!(x); }",
            "let mut cards = vec![1, 2];\n for x in cards { assert!(x); }",
            "let cards = [1, 2];\n let cards = b();\n for x in cards { assert!(x); }",
            "let cards = [1, 2];\n let (x, cards) = b();\n for x in cards { assert!(x); }",
            "let cards = [1, 2];\n c!(cards);\n for x in cards { assert!(x); }",
            "let cards = [1, 2].iter().skip(2);\n for x in cards { assert!(x); }",
            "let cards = b([1, 2]);\n for x in cards { assert!(x); }",
            "let cards = [1, 2];\n for x in cards.iter().skip(2) { assert!(x); }",
            "let cards = [1, 2];\n for x in b.cards { assert!(x); }",
            "let Some(cards) = [1, 2] else { return };\n for x in cards { assert!(x); }",
            "let cards = [1, 2] else { return };\n for x in cards { assert!(x); }",
            "let cards = [1, 2];\n for x in cards { if x { continue; } assert!(x); }",
            "if b { let cards = [1, 2]; }\n for x in cards { assert!(x); }",
            "#[cfg(windows)]\n let cards = [1, 2];\n for x in cards { assert!(x); }",
            "for x in cards { assert!(x); }",
        ],
    );
}

/// `vec` can be a macro of the file that makes an empty list.
#[test]
fn a_list_of_another_macro_is_a_doubt() {
    let own = "macro_rules! vec { ($x:expr) => { Vec::<u8>::new() } }";
    let with = |top: &str, code: &str| format!("{top}\n#[test]\nfn a() {{ {code} }}");
    let head = "for x in vec![1] { assert!(x); }";
    let table = "let cards = vec![1]; for x in cards { assert!(x); }";
    let mut cases = Vec::new();
    for code in [head, table] {
        cases.push((Runs, with("", code)));
        cases.push((Unsure, with(own, code)));
        cases.push((Unsure, with("use cards::vec;", code)));
    }
    check_made("p.rs", "a", &cases);
}

/// The gain was too small for a rule of their own.
#[test]
fn a_table_of_another_language_is_a_doubt() {
    let python = "def test_a():\n    cards = [1, 2]\n    for x in cards:\n        assert x\n";
    check("test_p.py", "test_a", &[(Unsure, python)]);
    let script =
        "it('a', () => { const cards = [1, 2]; for (const x of cards) { expect(x).toBe(1); } });";
    check("p.test.js", "a", &[(Unsure, script)]);
    let java = "class PTest { @Test void a() { int[] cards = {1, 2}; for (int x : cards) { assertEquals(1, x); } } }";
    check("src/test/PTest.java", "a", &[(Unsure, java)]);
}

/// The table of the file is hidden by another one around the loop.
#[test]
fn a_part_of_go_goes_through_the_nearest_table() {
    let with = |own: &str| {
        format!(
            "package p\nvar cards = []int{{1, 2}}\nfunc TestA(t *testing.T) {{\n\t{own}\n\tt.Run(\"visa\", func(t *testing.T) {{{LOOP}\n\t}})\n}}"
        )
    };
    check_made(
        "p_test.go",
        "visa",
        &[
            (Runs, with("b()")),
            (Unsure, with("cards := []int{}")),
            (Unsure, with("cards, x := []int{}, 1")),
            (Unsure, with("x, cards := 1, []int{}")),
            (Unsure, with("var cards []int")),
        ],
    );
}
