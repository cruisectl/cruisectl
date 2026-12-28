//! Each output is as Python wrote it, with other names.

use super::*;

const PASSED: TestEnd = TestEnd::Passed;
const FAILED: TestEnd = TestEnd::Failed;
const SKIPPED: TestEnd = TestEnd::Skipped;

fn read(output: &str) -> Vec<(String, TestEnd)> {
    let mut open = Open::default();
    let lines = output.lines().map(str::trim);
    lines.flat_map(|line| open.read(line, false).ends).collect()
}

fn ends(output: &str, expected: &[(&str, TestEnd)]) {
    let expected: Vec<_> = expected
        .iter()
        .map(|(name, end)| ((*name).to_string(), *end))
        .collect();
    assert_eq!(read(output), expected, "{output}");
}

#[test]
fn each_test_has_its_own_end() {
    ends(
        "\
test_async (tests.test_pay.Later.test_async) ... ok
test_doc (tests.test_pay.TestPay.test_doc)
Pays by card. ... ok
test_doc_skipped (tests.test_pay.TestPay.test_doc_skipped)
Pays later. ... skipped 'no bank'
test_expected (tests.test_pay.TestPay.test_expected) ... expected failure
test_skipped (tests.test_pay.TestPay.test_skipped) ... skipped \"it isn't there\"
test_visa (tests.test_pay.TestPay.test_visa) ... ok

----------------------------------------------------------------------
Ran 6 tests in 0.003s

OK (skipped=2, expected failures=1)",
        &[
            ("test_async (tests.test_pay.Later.test_async)", PASSED),
            ("test_doc (tests.test_pay.TestPay.test_doc)", PASSED),
            (
                "test_doc_skipped (tests.test_pay.TestPay.test_doc_skipped)",
                SKIPPED,
            ),
            (
                "test_expected (tests.test_pay.TestPay.test_expected)",
                SKIPPED,
            ),
            (
                "test_skipped (tests.test_pay.TestPay.test_skipped)",
                SKIPPED,
            ),
            ("test_visa (tests.test_pay.TestPay.test_visa)", PASSED),
        ],
    );
}

#[test]
fn failures_are_named_twice() {
    ends(
        "\
test_doc (tests.test_pay.TestPay)
Pays by card. ... FAIL
test_visa (tests.test_pay.TestPay) ... ERROR
test_yen (tests.test_pay.TestPay) ... unexpected success

======================================================================
ERROR: test_visa (tests.test_pay.TestPay)
----------------------------------------------------------------------
Traceback (most recent call last):
ValueError

======================================================================
FAIL: test_doc (tests.test_pay.TestPay)
Pays by card.
----------------------------------------------------------------------
UNEXPECTED SUCCESS: test_yen (tests.test_pay.TestPay)",
        &[
            ("test_doc (tests.test_pay.TestPay)", FAILED),
            ("test_visa (tests.test_pay.TestPay)", FAILED),
            ("test_yen (tests.test_pay.TestPay)", SKIPPED),
            ("test_visa (tests.test_pay.TestPay)", FAILED),
            ("test_doc (tests.test_pay.TestPay)", FAILED),
            ("test_yen (tests.test_pay.TestPay)", FAILED),
        ],
    );
}

/// The test itself has no end then.
#[test]
fn a_part_has_a_line_only_if_it_did_not_pass() {
    ends(
        "\
test_visa (test_pay.TestPay.test_visa) ... 
  test_visa (test_pay.TestPay.test_visa) (i=1) ... FAIL
  test_visa (test_pay.TestPay.test_visa) [a msg] (i='x) y') ... skipped 'not this'
  test_visa (test_pay.TestPay.test_visa) (i=2) ... ok
test_yen (test_pay.TestPay.test_yen) ... ok
Ran 2 tests in 0.003s",
        &[
            ("test_visa (test_pay.TestPay.test_visa) (i=1)", FAILED),
            (
                "test_visa (test_pay.TestPay.test_visa) [a msg] (i='x) y')",
                SKIPPED,
            ),
            ("test_yen (test_pay.TestPay.test_yen)", PASSED),
        ],
    );
}

/// It could have written any of this itself.
#[test]
fn an_end_behind_the_output_of_a_test_is_no_pass() {
    let name = "test_visa (test_pay.TestPay.test_visa)";
    for output in [
        "paid\nok",
        "paidok",
        "paid ... ok",
        "ok, paid",
        "/shop/pay.py:3: DeprecationWarning: old\n  pay()\nok",
        "",
    ] {
        ends(&format!("{name} ... {output}"), &[]);
    }
    for (output, end) in [
        ("paid\nskipped 'later'", SKIPPED),
        ("paidskipped 'later'", SKIPPED),
        ("paid\nno moneyexpected failure", SKIPPED),
        ("paid\nFAIL", FAILED),
        ("paid\nERROR", FAILED),
    ] {
        ends(&format!("{name} ... {output}"), &[(name, end)]);
    }
    let doc = format!("{name}\nPays ... by card ... ok");
    ends(&doc, &[]);
}

/// Only the line right below can be the text of a test.
#[test]
fn an_end_belongs_to_no_other_test() {
    let name = "test_visa (test_pay.TestPay.test_visa)";
    for output in [
        format!("{name}\nsomething else\nPays by card. ... ok"),
        format!("{name} ... paid\nok\nskipped 'later'"),
        format!("{name} ... paid\ntest_yen (test_pay.TestPay.test_yen) ... paid\nok"),
        format!("{name} ... paid\nRan 1 test in 0.003s\nskipped 'later'"),
    ] {
        ends(&output, &[]);
    }
    // The setup of the next class can have failed, and this line doesn't say which it was.
    let other = "test_yen (test_pay.TestPay.test_yen)";
    let log = format!("{name} ... ok\nERROR\n{other} ... FAIL");
    ends(&log, &[(other, FAILED)]);
}

/// A test can write its own name.
#[test]
fn a_name_without_an_end_says_nothing() {
    let name = "test_visa (test_pay.TestPay.test_visa)";
    let log = format!("{name} ... ok\n{name} is slow\nRan 1 test in 0.003s");
    ends(&log, &[(name, PASSED)]);
}

#[test]
fn other_lines_are_about_no_test() {
    for line in [
        "tests (all of them) ... ok",
        "build (release) ... ok",
        "node (20.11.0) ... ok",
        "test visa (test_pay.TestPay) ... ok",
        "test_visa (test_pay.) ... ok",
        "test_visa (test-pay.TestPay) ... ok",
        "(test_pay.TestPay) ... ok",
        "test_visa test_pay.TestPay ... ok",
        "test_visa (test_pay.TestPay) ok",
        "FAIL: the bank (it is closed)",
        "Pays by card. ... ok",
        "ok",
    ] {
        ends(line, &[]);
    }
    let made = "test_visa (test_pay.make.<locals>.TestPay.test_visa)";
    let log = format!("{made} ... ok\n\nRan 1 test in 0.003s");
    ends(&log, &[(made, PASSED)]);
}
