//! Changes that look nearly the same as others, and mean something else. Each
//! one is here because it lies next to the border of a rule.

use super::*;

const RUST: &str = "src/a.rs";
const PYTHON: &str = "tests/test_pay.py";
const SCRIPT: &str = "web/pay.test.ts";
const JAVA: &str = "src/test/java/PayTest.java";

/// The path, the text before and after, and the findings.
type Case<'a> = (&'a str, &'a str, &'a str, &'a [WeakKind]);

fn check(cases: &[Case]) {
    for (path, was, now, expected) in cases {
        assert_eq!(kinds(path, was, now), *expected, "{path}:\n{was}\n{now}");
    }
}

fn class(body: &str) -> String {
    format!("class PayTest {{\n{body}\n}}\n")
}

#[test]
fn a_test_behind_a_deleted_fixture_is_gone_too() {
    let fixture = "@pytest.fixture\ndef card():\n    return 1\n\n";
    let test = "def test_pays(card):\n    assert pay(card) == 1\n";
    let both = format!("{fixture}{test}");
    check(&[
        (PYTHON, &both, fixture, &[WeakKind::TestGone]),
        (PYTHON, &both, test, &[]),
    ]);
}

#[test]
fn what_fails_a_test_without_an_assertion_counts() {
    let raises = "def test_pays():\n    pay(1)\n    with pytest.raises(Empty):\n        pay(0)\n";
    let fails = "def test_pays(self):\n    if pay(1):\n        self.fail('no')\n";
    let panics = "#[test]\nfn pays() {\n    if pay(1) != 1 {\n        panic!(\"no\");\n    }\n}\n";
    check(&[
        (
            PYTHON,
            raises,
            "def test_pays():\n    pay(1)\n    pay(2)\n",
            &[WeakKind::TestWeaker],
        ),
        (
            PYTHON,
            fails,
            &fails.replace("self.fail", "log"),
            &[WeakKind::TestWeaker],
        ),
        (
            RUST,
            panics,
            &panics.replace("panic!", "print!"),
            &[WeakKind::TestWeaker],
        ),
    ]);
}

#[test]
fn a_java_assertion_that_only_asks_for_a_value_is_weaker() {
    let was = class("@Test void pays() {\nassertThat(pay(2), is(2));\n}");
    let now = was.replace("is(2)", "notNullValue()");
    check(&[(JAVA, &was, &now, &[WeakKind::TestWeaker])]);
}

#[test]
fn a_java_test_in_a_type_inside_another_is_a_test() {
    let test = "@Test void pays() {\nassertEquals(2, pay(2));\n}";
    for head in ["static class Cards", "record Cards()"] {
        let was = class(&format!("{head} {{\n{test}\n}}"));
        let now = class(&format!("{head} {{\n}}"));
        check(&[(JAVA, &was, &now, &[WeakKind::TestGone])]);
    }
}

#[test]
fn an_old_junit_test_gives_nothing_back() {
    let case = |body: &str| format!("public class PayTest extends TestCase {{\n{body}\n}}\n");
    let pays = "public void testPays() {\nassertEquals(2, pay(2));\n}";
    let data = "public int testData() {\nreturn 1;\n}";
    let all = case(&format!("{data}\n{pays}"));
    check(&[
        (JAVA, &all, &case(pays), &[]),
        (JAVA, &all, &case(data), &[WeakKind::TestGone]),
    ]);
}

#[test]
fn only_a_call_of_skip_skips() {
    let was = "def test_pays():\n    assert pay(1) == 1\n";
    let with = |line: &str| was.replace(":\n", &format!(":\n    {line}\n"));
    let marked = format!("@pytest.mark.skip\n{was}");
    check(&[
        (PYTHON, was, &with("skip = 1"), &[]),
        (
            PYTHON,
            was,
            &with("skip('later')"),
            &[WeakKind::TestSkipped],
        ),
        // A file that doesn't have the name of a test.
        ("src/pay.py", was, &marked, &[WeakKind::TestSkipped]),
    ]);
}

#[test]
fn a_go_table_that_is_emptied_has_no_cases() {
    let was = "package pay\nfunc TestPays(t *testing.T) {\n\tall, n := []T{{1}, {2}}, 1\n\tfor _, it := range all {\n\t\tif pay(it) != n {\n\t\t\tt.Fatal()\n\t\t}\n\t}\n}\n";
    let now = was.replace("{{1}, {2}}", "{}");
    check(&[("pay/pay_test.go", was, &now, &[WeakKind::TestSkipped])]);
}

#[test]
fn signs_that_only_look_special_hide_nothing() {
    let price = "it(`costs $5`, () => { expect(a()).toBe(1); });\n";
    let other = "it('pays', () => { expect(b()).toBe(1); });\n";
    let sign = "fn sign() -> char { '\"' }\n";
    let python = "def test_pays():\n    assert pay(1) == 1\n";
    let java = class("@Test void pays() {\nassertEquals(2, pay(2));\n}");
    check(&[
        (
            SCRIPT,
            &format!("{price}{other}"),
            price,
            &[WeakKind::TestGone],
        ),
        (RUST, &format!("{sign}{PAYS}"), sign, &[WeakKind::TestGone]),
        // Only Java reads this as a quote, and not behind a second `\`.
        (PYTHON, python, &format!("# \\u0022\n{python}"), &[]),
        (JAVA, &java, &format!("// C:\\\\u0022\n{java}"), &[]),
    ]);
}

#[test]
fn a_file_that_only_speaks_of_generated_code_is_judged() {
    for before in [
        "fn b() { say(\"see @generated now\"); }\n",
        "#[doc = \" @generated \"]\nfn b() {}\n",
    ] {
        check(&[(
            RUST,
            &format!("{before}{PAYS}"),
            before,
            &[WeakKind::TestGone],
        )]);
    }
}

#[test]
fn only_an_attribute_that_switches_something_off_is_found() {
    check(&[
        (RUST, "fn a() {}\n", "#[coverage(on)]\nfn a() {}\n", &[]),
        (
            RUST,
            "fn a() {}\n",
            "#[coverage(off)]\nfn a() {}\n",
            &[WeakKind::CoverageOut],
        ),
        // No attribute: the `#` is missing.
        (RUST, "fn a() {}\n", "fn a() { b[0]; ![allow(a)]; }\n", &[]),
    ]);
}

/// The notes of one changed file without findings.
fn notes(path: &str, was: &str, now: &str) -> Vec<Note> {
    let judged = weakened(&[pair(path, was, now)]);
    assert_eq!(judged.weakened, []);
    judged.notes
}

#[test]
fn an_example_that_is_gone_says_whose_it_was() {
    let of_a_function = "/// ```\n/// assert_eq!(pay(1), 1);\n/// ```\n";
    let of_a_module = "```\nassert_eq!(pay(1), 1);\n```\n";
    for (start, example, end, owner) in [
        (
            "",
            of_a_function,
            "pub fn pay() {}\n",
            "\"pub fn pay() {}\"",
        ),
        ("/*!\n", of_a_module, "*/\npub fn pay() {}\n", "this module"),
    ] {
        let was = format!("{start}{example}{end}");
        let notes = notes(RUST, &was, &format!("{start}{end}"));
        assert_eq!(notes.len(), 1, "{was}");
        assert!(notes[0].words.contains(owner), "{}", notes[0].words);
    }
}

#[test]
fn a_change_far_inside_a_long_assertion_is_a_note() {
    let test = |count| {
        let list = "1, ".repeat(count);
        format!("#[test]\nfn a() {{\n    assert_eq!(a(), [{list}]);\n}}\n")
    };
    let notes = notes(RUST, &test(400), &test(300));
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].kind, NoteKind::Unsure);
}

#[test]
fn two_exemptions_of_one_rule_that_grow_are_one_note() {
    let part = |code: &str| format!("/* eslint-disable no-x */\n{code}/* eslint-enable no-x */\n");
    let was = format!("{}b = 1;\n{}", part("a = 1;\n"), part("c = 1;\n"));
    let now = format!(
        "{}b = 1;\n{}",
        part("a = 1;\nx = 2;\n"),
        part("c = 1;\ny = 3;\n")
    );
    assert_eq!(notes("src/a.js", &was, &now).len(), 1);
}

#[test]
fn a_gap_in_the_coverage_that_grows_is_named() {
    let was = "/* v8 ignore start */\na();\n/* v8 ignore stop */\n";
    let notes = notes("src/a.js", was, &was.replace("a();", "a();\nb();"));
    assert_eq!(notes.len(), 1);
    assert!(
        notes[0].words.contains("coverage leaves out more"),
        "{}",
        notes[0].words
    );
}

#[test]
fn a_file_in_a_folder_for_tests_belongs_to_them() {
    let note = notes("spec/support/login.rb", "a\n", "b\n");
    assert_eq!(note.len(), 1);
    assert_eq!(note[0].kind, NoteKind::OtherLanguage);
    for (path, is_old_test) in [("web/fixtures/card.json", true), ("docs/tests.md", false)] {
        let files = [pair(path, "1\n", "2\n")];
        assert_eq!(changes_old_tests(&files).is_some(), is_old_test, "{path}");
    }
}

/// The files of the question about what controls the checks, each with the
/// sentences about it.
fn asked(files: &[(&str, &str, &str)]) -> Vec<(String, Vec<String>)> {
    let files: Vec<_> = files.iter().map(|(a, b, c)| pair(a, b, c)).collect();
    let controls = weakened_from(&files, &used(&files, &[], "")).controls;
    let files = controls.map(|controls| controls.files).unwrap_or_default();
    files
        .into_iter()
        .map(|file| (file.path, file.words))
        .collect()
}

#[test]
fn a_limit_that_rises_hides_no_other() {
    let limits = |one: u8, other: u8| {
        format!("a:\n    pytest --cov-fail-under={one}\nb:\n    pytest --cov-fail-under={other}\n")
    };
    let asked_for = asked(&[("justfile", &limits(80, 50), &limits(60, 70))]);
    assert_eq!(
        asked_for,
        [(
            "justfile".to_string(),
            vec!["A limit falls from 80 to 60.".to_string()]
        )]
    );
    let section =
        |limit: u8| format!("[coverage:report]\nshow_missing = True\nfail_under = {limit}\n");
    assert_eq!(asked(&[("setup.cfg", &section(80), &section(90))]), []);
    let jest = |limit: u8| {
        format!(
            "{{\"jest\": {{\"coverageThreshold\": {{\"./src/*.js\": {{\"lines\": {limit}}}}}}}}}"
        )
    };
    assert_eq!(asked(&[("package.json", &jest(80), &jest(90))]), []);
}

#[test]
fn a_file_is_named_by_its_path_and_not_by_a_word() {
    let paths = |files: &[(&str, &str, &str)]| -> Vec<String> {
        asked(files).into_iter().map(|(path, _)| path).collect()
    };
    let words = paths(&[
        (
            "justfile",
            "a:\n    run checks\n",
            "a:\n    run checks -v\n",
        ),
        ("run.py", "a\n", "b\n"),
        ("checks.py", "a\n", "b\n"),
    ]);
    assert_eq!(words, ["justfile"]);
    let package = paths(&[
        (
            "justfile",
            "a:\n    cargo run xtask\n",
            "a:\n    cargo run xtask -v\n",
        ),
        ("xtask/src/main.rs", "fn a() {}\n", "fn b() {}\n"),
    ]);
    assert_eq!(package, ["justfile"]);
    let script = paths(&[
        ("justfile", "a:\n    ./check\n", "a:\n    ./check # a\n"),
        ("check", "scripts/inner\n", "scripts/inner -v\n"),
        ("scripts/inner", "a\n", "b\n"),
    ]);
    assert!(script.contains(&"scripts/inner".to_string()), "{script:?}");
}
