//! From the names that a run writes to a proof.

use super::*;

const PASSED: TestEnd = TestEnd::Passed;
const SKIPPED: TestEnd = TestEnd::Skipped;

fn found(files: &[(&str, &str)]) -> HeadTests {
    let test = |(path, name): &(&str, &str)| HeadTest {
        path: (*path).into(),
        name: (*name).into(),
        line: 1,
        is_skipped: false,
    };
    HeadTests {
        commit: Sha("a1b2c3".into()),
        found: files.iter().map(test).collect(),
        unread: Vec::new(),
        confused: Vec::new(),
        nested: Vec::new(),
    }
}

/// As the usual runner of this file writes it.
fn written(file: &str, name: &str, end: TestEnd) -> Written {
    let form = match file.rsplit('.').next() {
        Some("rs") if name.contains(' ') => Form::Nextest,
        Some("rs") => Form::Cargo,
        Some("go") => Form::Go,
        Some("ts") => Form::Mark,
        Some("bats") => Form::Tap,
        _ => Form::Word,
    };
    Written {
        form,
        name: name.into(),
        time: 0,
        end,
    }
}

/// The file and the case of the only result for this test.
fn read(file: &str, name: &str, line: &str) -> Option<(Option<String>, Option<String>)> {
    let tests = found(&[(file, name)]);
    let mut all = test_results(&[written(file, line, PASSED)], &tests);
    let result = all.pop()?;
    assert_eq!(all, [], "{line}");
    assert_eq!((&*result.name, result.end), (name, PASSED));
    Some((result.path, result.case))
}

#[test]
fn each_runner_writes_a_name_in_its_own_way() {
    let (rust, python) = ("src/money.rs", "tests/test_money.py");
    let (go, script) = ("money_test.go", "src/money.test.ts");
    let java = "src/test/java/MoneyTest.java";
    for (file, name, written) in [
        (rust, "adds", "adds"),
        (rust, "adds", "money::tests::adds"),
        (rust, "adds", "money::adds - should panic"),
        (rust, "adds", "shop money::adds"),
        (rust, "adds", "shop::pay adds"),
        (rust, "adds", "shop::bin/shop money::adds"),
        (go, "TestMoney", "TestMoney"),
        (go, "adds money", "TestMoney/sums/adds_money"),
        (go, "adds_money", "TestMoney/adds_money"),
        (script, "adds money", "adds money"),
        (java, "adds", "MoneyTest > adds()"),
        (java, "adds", "MoneyTest > Sums > adds"),
        ("test/money.bats", "adds money", "adds money"),
    ] {
        let sure = Some((None, None));
        assert_eq!(read(file, name, written), sure, "{written}");
    }
    for (file, name, written, case) in [
        (python, "test_adds", "tests/test_money.py::test_adds", None),
        (
            python,
            "test_adds",
            "tests/test_money.py::TestMoney::test_adds[a::b [c]]",
            Some("a::b [c]"),
        ),
        (
            script,
            "adds money",
            "src/money.test.ts > sums > adds money",
            None,
        ),
        (script, "adds money", "src/money.test.ts > adds money", None),
    ] {
        let sure = Some((Some(file.into()), case.map(Into::into)));
        assert_eq!(read(file, name, written), sure, "{written}");
    }
}

/// A false proof costs more than one that is missing.
#[test]
fn a_part_of_a_longer_name_is_another_test() {
    let (rust, python) = ("src/pay.rs", "tests/test_pay.py");
    let (go, script) = ("pay_test.go", "src/pay.test.ts");
    for (file, name, written) in [
        (rust, "pays", "refuses and pays"),
        (rust, "pays", "refuses_and_pays"),
        (rust, "pays", "refuses pays"),
        (rust, "pays", "src/pay.rs::pays"),
        (rust, "pays", "src/pay.rs - pay::pays (line 3)"),
        (rust, "pays", "pays::case_1"),
        (python, "test_pays", "tests/test_pay.py::test_pays::more"),
        (python, "test_pays", "pay::test_pays"),
        (python, "test_pays", "tests/test_pay.py::test_pays[a"),
        (go, "pays", "TestPay/never_pays"),
        (go, "TestPay", "TestPay/pays"),
        (go, "pays", "a/pays"),
        (script, "pays", "src/pay.test.ts > never pays"),
        (script, "pays", "refuses > pays"),
        ("PayTest.java", "pays", "PayTest > neverpays()"),
        ("PayTest.java", "pays", "PayTest > pays(String) > [1] visa"),
        ("test/pay.bats", "pays", "bank > pays"),
        ("test/pay.bats", "pays", "bank::pays"),
    ] {
        assert_eq!(read(file, name, written), None, "{written}");
    }
}

/// Go calls the whole test passed all the same.
#[test]
fn a_part_that_was_left_out_belongs_to_its_test() {
    let tests = found(&[("pay_test.go", "TestPay")]);
    let names = [("TestPay", PASSED), ("TestPay/takes_visa", SKIPPED)];
    let names = names.map(|(name, end)| written("pay_test.go", name, end));

    let results = test_results(&names, &tests);

    let cases: Vec<_> = results
        .iter()
        .map(|it| (it.case.as_deref(), it.end))
        .collect();
    assert_eq!(cases, [(None, PASSED), (Some("/takes_visa"), SKIPPED)]);
}

#[test]
fn a_path_that_can_be_that_of_another_file_says_nothing() {
    let names = [written(
        "test_pay.py",
        "tests/test_pay.py::test_pays",
        PASSED,
    )];
    let path = |tests: &HeadTests| {
        let mut results = test_results(&names, tests);
        results.pop().expect("a result").path
    };
    let here = ("tests/test_pay.py", "test_pays");
    let below = ("shop/tests/test_pay.py", "test_pays");
    let sure = Some("tests/test_pay.py".to_string());

    assert_eq!(path(&found(&[here])), sure);
    assert_eq!(path(&found(&[below])), None);
    assert_eq!(path(&found(&[here, below])), None);
    let alike = ("mytests/test_pay.py", "test_pays");
    assert_eq!(path(&found(&[here, alike])), sure);
    let other = ("shop/tests/test_pay.py", "test_refunds");
    assert_eq!(path(&found(&[here, other])), sure);
    let mut unread = found(&[here]);
    unread.unread.push(Unread {
        path: below.0.into(),
        name: below.1.into(),
        why: "nobody could read the file",
    });
    assert_eq!(path(&unread), None);
}

/// A repo can have files for several runners.
#[test]
fn one_name_can_mean_tests_of_two_runners() {
    let tests = found(&[("src/pay.rs", "pays"), ("pay.test.ts", "pays")]);

    // Each of them writes it in its own way.
    for line in ["pay::pays", "pays"] {
        let rust = test_results(&[written("src/pay.rs", line, PASSED)], &tests);
        assert_eq!(rust.len(), 1, "{line}");
        assert_eq!(rust[0].path, None);
    }
    let script = |line| test_results(&[written("pay.test.ts", line, PASSED)], &tests).len();
    assert_eq!((script("pays"), script("pay::pays")), (1, 0));
}

fn of_unittest(name: &str, end: TestEnd) -> Written {
    Written {
        form: Form::Unittest,
        name: name.into(),
        time: 0,
        end,
    }
}

/// Before Python 3.11, the name of the test isn't in the brackets.
#[test]
fn unittest_names_the_module_and_the_class() {
    let tests = found(&[("tests/test_pay.py", "test_visa")]);
    let path = |line: &str| {
        let results = test_results(&[of_unittest(line, PASSED)], &tests);
        let [result] = <[TestResult; 1]>::try_from(results).ok()?;
        assert_eq!((&*result.name, result.end), ("test_visa", PASSED));
        assert_eq!(result.case, None);
        Some(result.path)
    };
    let whole = Some(Some("tests/test_pay.py".to_string()));
    for line in [
        "test_visa (tests.test_pay.TestPay.test_visa)",
        "test_visa (tests.test_pay.TestPay)",
        "test_visa (tests.test_pay.TestPay.Inner.test_visa)",
        "test_visa (tests.test_pay.test_visa)",
        "test_visa (tests.test_pay.test_visa.test_visa)",
    ] {
        assert_eq!(path(line), whole, "{line}");
    }
    // A run in the folder of the tests.
    assert_eq!(path("test_visa (test_pay.TestPay.test_visa)"), Some(None));
    // Such a file is none of those that have the test.
    for line in [
        "test_visa (other.test_pay.TestPay.test_visa)",
        "test_visa (__main__.TestPay.test_visa)",
        "test_visa (pay.TestPay.test_visa)",
        "test_visa (tests.TestPay.test_visa)",
    ] {
        let file = path(line).flatten().expect(line);
        assert!(!file.contains(".py"), "{line}: {file}");
    }
    for line in [
        "test_visa_later (tests.test_pay.TestPay.test_visa_later)",
        "test_vis (tests.test_pay.TestPay.test_vis)",
        "no_test_visa (tests.test_pay.TestPay.no_test_visa)",
        "test_visa (tests.test_pay.TestPay.test_visa) (i=1)",
    ] {
        assert_eq!(path(line), None, "{line}");
    }
}

#[test]
fn a_part_that_unittest_names_belongs_to_its_test() {
    let tests = found(&[("tests/test_pay.py", "test_visa")]);
    let line = "test_visa (tests.test_pay.TestPay.test_visa) [yen] (i=1)";

    let results = test_results(&[of_unittest(line, SKIPPED)], &tests);

    let cases: Vec<_> = results.iter().map(|it| it.case.as_deref()).collect();
    assert_eq!(cases, [Some("[yen] (i=1)")]);
}

#[test]
fn a_module_of_unittest_can_be_a_folder() {
    let tests = found(&[
        ("tests/pay/__init__.py", "test_visa"),
        ("tests/card.py", "test_visa"),
        ("card.py", "test_visa"),
    ]);
    let path = |line: &str| {
        let mut results = test_results(&[of_unittest(line, PASSED)], &tests);
        results.pop().expect(line).path
    };
    let folder = Some("tests/pay/__init__.py".into());
    assert_eq!(path("test_visa (tests.pay.TestPay.test_visa)"), folder);
    // Both files can be meant.
    assert_eq!(path("test_visa (card.TestPay.test_visa)"), None);
}

/// The module can be `pay` with a class in a class, or `pay.card`.
#[test]
fn a_place_that_fits_two_modules_names_no_file() {
    let tests = found(&[("pay.py", "test_visa"), ("pay/card.py", "test_visa")]);
    let line = "test_visa (pay.card.TestPay.test_visa)";
    let results = test_results(&[of_unittest(line, PASSED)], &tests);
    let paths: Vec<_> = results.iter().map(|it| it.path.as_deref()).collect();
    assert_eq!(paths, [Some("pay.card.TestPay.test_visa")]);
}

/// A run in Rust or with pytest writes no such names.
#[test]
fn unittest_only_runs_files_of_python() {
    let tests = found(&[("src/pay.rs", "test_visa")]);
    let line = of_unittest("test_visa (src.pay.TestPay.test_visa)", PASSED);
    assert_eq!(test_results(&[line], &tests), []);
}

/// Only for the order of a list: see [`read`] for what a proof needs.
#[test]
fn what_a_runner_writes_around_a_name_is_taken_away() {
    let of = |form, name: &str| {
        let test = Written {
            form,
            name: name.into(),
            time: 0,
            end: PASSED,
        };
        let names = test.own_names();
        (names.join(" | "), test.file().map(String::from))
    };
    for (form, name, own, file) in [
        (Form::Cargo, "adds", "adds", None),
        (Form::Cargo, "money::adds - should panic", "adds", None),
        (
            Form::Cargo,
            "src/money.rs - money::adds (line 3)",
            "adds",
            Some("src/money.rs"),
        ),
        (Form::Nextest, "shop::pay money::adds", "adds", None),
        (Form::Go, "TestMoney", "TestMoney", None),
        (
            Form::Go,
            "TestMoney/TestCard/takes_visa#01",
            "TestMoney | TestCard | takes_visa",
            None,
        ),
        (Form::Go, "TestMoney/issue#a", "TestMoney | issue#a", None),
        (
            Form::Word,
            "a/test_money.py::TestMoney::test_adds[b::c]",
            "test_adds",
            Some("a/test_money.py"),
        ),
        (Form::Word, "MoneyTest > Sums > adds()", "adds", None),
        (
            Form::Word,
            "MoneyTest > adds(String) > [1] yen",
            "adds",
            None,
        ),
        (
            Form::Unittest,
            "test_adds (a.test_money.TestMoney.test_adds)",
            "test_adds",
            None,
        ),
        (
            Form::Mark,
            "src/money.test.ts > sums > adds money",
            "adds money | sums > adds money",
            Some("src/money.test.ts"),
        ),
        (
            Form::Mark,
            "|web| src/money.test.ts > takes a > 5",
            "5 | takes a > 5",
            Some("src/money.test.ts"),
        ),
        (
            Form::Mark,
            "sums > adds money",
            "adds money | sums > adds money",
            None,
        ),
        (Form::Tap, "adds money", "adds money", None),
        (Form::Unnamed, "a/test_money.py", "a/test_money.py", None),
    ] {
        let expected = (own.to_string(), file.map(String::from));
        assert_eq!(of(form, name), expected, "{name}");
    }
}
