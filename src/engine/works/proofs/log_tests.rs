//! From the lines that real programs write to a proof. Each line is as they wrote it.

use super::*;
use crate::agent::names_of_passed;
use crate::domain::LogLine;
use crate::domain::proof::HeadTest;

const PY: &str = "tests/test_pay.py";
const GO: &str = "pay_test.go";
const RUST: &str = "src/pay.rs";
const SCRIPT: &str = "src/pay.test.ts";

/// What a run that ended well proves about the only test with this name.
fn judged(path: &str, name: &str, log: &str) -> ProofState {
    let head = Sha("one".into());
    let tests = HeadTests {
        commit: head.clone(),
        found: vec![HeadTest {
            path: path.into(),
            name: name.into(),
            line: 1,
            is_skipped: false,
        }],
        unread: Vec::new(),
        confused: Vec::new(),
        nested: Vec::new(),
    };
    judged_in(tests, path, name, log)
}

fn judged_in(tests: HeadTests, path: &str, name: &str, log: &str) -> ProofState {
    let head = Sha("one".into());
    let ran = tests_in(log.lines());
    let results = test_results(&ran.tests, &tests);
    let criterion = CriterionId::of("Visa works");
    let facts = ProofFacts {
        head: head.clone(),
        criteria: vec![criterion.clone()],
        tests: Some(tests),
        runs: vec![TestRun {
            commit: head.clone(),
            by: RunBy::Us,
            is_whole: !ran.is_cut,
            results,
        }],
        has_all_runs: true,
        has_unread_failure: false,
        changes: None,
        checks: None,
    };
    let proposal = Proposal {
        criterion,
        commit: head,
        answer: Answer::Met,
        target: Some(Target::Test {
            path: path.into(),
            name: name.into(),
        }),
        dispute: None,
    };
    verify(&proposal, &facts)
}

fn failed() -> ProofState {
    ProofState::Missing(Why::Failed)
}

fn holds(path: &str, name: &str, log: &str) {
    let state = judged(path, name, log);
    assert!(
        matches!(state, ProofState::Holds { .. }),
        "{log}\n{state:?}"
    );
}

/// It may be that nobody can tell, but it is never a proof.
fn is_open(path: &str, name: &str, log: &str) {
    let state = judged(path, name, log);
    assert!(matches!(state, ProofState::Missing(_)), "{log}\n{state:?}");
}

/// pytest calls the test itself passed all the same.
#[test]
fn a_test_with_a_failed_part_has_failed() {
    let passed = "tests/test_pay.py::TestPay::test_visa PASSED     [ 25%]";
    for part in [
        "SUBFAILED(i=1) tests/test_pay.py::TestPay::test_visa - AssertionError: 1 != 0",
        "SUBFAILED[a b] (i='x y') tests/test_pay.py::TestPay::test_visa - assert 0",
        "SUBFAILED(<subtest>) tests/test_pay.py::TestPay::test_visa - assert 0",
        "tests/test_pay.py::TestPay::test_visa SUBFAILED(i=1)     [ 25%]",
        "[gw1] [ 25%] SUBFAILED(i=1) tests/test_pay.py::TestPay::test_visa ",
        "SUBFAIL tests/test_pay.py::TestPay::test_visa - assert 0",
        "tests/test_pay.py::TestPay::test_visa [a b] (i=1) SUBFAIL     [ 25%]",
        "tests/test_pay.py::TestPay::test_visa SUBFAIL     [ 25%]",
        "[a b] (i=1) SUBFAIL tests/test_pay.py::TestPay::test_visa - assert 0",
        "[gw0] [ 62%] (i=1) SUBFAIL tests/test_pay.py::TestPay::test_visa ",
    ] {
        let log = format!("{passed}\n{part}");
        assert_eq!(judged(PY, "test_visa", &log), failed(), "{part}");
    }
    for part in [
        "tests/test_pay.py::TestPay::test_visa SUBSKIPPED[a b] (i=1) (no)     [ 25%]",
        "[gw1] [ 25%] SUBSKIPPED[a b] (i=1) tests/test_pay.py::TestPay::test_visa ",
        "tests/test_pay.py::TestPay::test_visa SUBSKIP     [ 25%]",
        "tests/test_pay.py::TestPay::test_visa SUBXFAIL(i=1) (later)     [ 25%]",
        // Nobody can tell whose part it was.
        "SUBSKIPPED[a b] (i=1) [1] tests/test_pay.py:6: no",
        "[a b] (i=1) SUBSKIP [2] tests/test_pay.py:6: no",
        "SUBFAILED(i='(') tests/test_pay.py::TestPay::test_visa - assert 0",
    ] {
        is_open(PY, "test_visa", &format!("{passed}\n{part}"));
    }
    let elsewhere = "SUBSKIPPED[a b] (i=1) [1] tests/test_card.py:6: no";
    holds(PY, "test_visa", &format!("{passed}\n{elsewhere}"));
    let good = "tests/test_pay.py::TestPay::test_visa SUBPASSED(i=0)     [ 25%]";
    holds(PY, "test_visa", &format!("{passed}\n{good}"));
    holds(
        PY,
        "test_visa",
        "[gw1] [ 25%] PASSED tests/test_pay.py::TestPay::test_visa ",
    );
}

/// A reason can end like a test that passed.
#[test]
fn the_reason_of_a_failure_changes_nothing_about_it() {
    let log = "PASSED tests/test_pay.py::test_visa\n\
               FAILED tests/test_pay.py::test_visa - AssertionError: b PASSED";
    assert_eq!(judged(PY, "test_visa", log), failed());
}

/// Before pytest 9, a whole text can be the name of a case.
#[test]
fn a_case_with_a_long_name_still_belongs_to_its_test() {
    let long = "a".repeat(5_000);
    let test = "tests/test_pay.py::test_visa";
    let short = format!("{test}[short] PASSED     [ 50%]");
    let log = format!("{short}\n{test}[{long}] FAILED     [100%]");
    assert_eq!(judged(PY, "test_visa", &log), failed());
    for end in [
        "SKIPPED (no)     [100%]",
        // The line itself was cut before its end.
        " [cut]",
    ] {
        is_open(PY, "test_visa", &format!("{short}\n{test}[{long}] {end}"));
    }
    holds(
        PY,
        "test_visa",
        &format!("{short}\n{test}[{long}] PASSED     [100%]"),
    );

    let part = format!("--- PASS: TestPay (0.00s)\n    --- SKIP: TestPay/{long} (0.00s)");
    is_open(GO, "TestPay", &part);
}

/// Tools for builds and hooks write such lines as well.
#[test]
fn a_name_counts_only_from_a_runner_of_its_file() {
    let (cargo, nextest) = ("test pays ... ok", "PASS [   0.005s] (1/3) shop pay::pays");
    let (go, tap) = ("--- PASS: TestPay (0.10s)", "ok 1 - pays");
    let (mark, word) = ("✓ pays", "pays PASSED");
    for (path, name, own, others) in [
        (
            RUST,
            "pays",
            &[cargo, nextest][..],
            &[mark, word, tap, "--- PASS: pays (0.1s)", "✓ pays 5ms"][..],
        ),
        (
            GO,
            "TestPay",
            &[go],
            &[
                "✓ TestPay",
                "TestPay PASSED",
                "ok 1 - TestPay",
                "test TestPay ... ok",
            ],
        ),
        (
            SCRIPT,
            "pays",
            &[mark, tap, "✓ pays 5ms"],
            &[cargo, word, "--- PASS: pays (0.1s)"],
        ),
        ("test/pay.bats", "pays", &[tap], &[cargo, mark, word]),
        (
            "src/PayTest.java",
            "pays",
            &["PayTest > pays() PASSED"],
            &[cargo, mark, word, tap],
        ),
        (
            PY,
            "test_pays",
            &["tests/test_pay.py::test_pays PASSED"],
            &["✓ test_pays", "test_pays PASSED", "test test_pays ... ok"],
        ),
    ] {
        for line in own {
            holds(path, name, line);
        }
        for line in others {
            is_open(path, name, line);
        }
    }
}

/// Go calls a part passed although a part of it was left out, and it counts those with
/// one name.
#[test]
fn a_part_in_go_has_parts_too() {
    let log = "--- PASS: TestPay (0.00s)\n    --- PASS: TestPay/takes_visa (0.00s)\n";
    holds(GO, "takes visa", log);
    holds(GO, "TestPay", log);
    let visa = "        --- SKIP: TestPay/takes_visa/yen (0.00s)";
    is_open(GO, "takes visa", &format!("{log}{visa}"));
    is_open(GO, "TestPay", &format!("{log}{visa}"));
    let again = "    --- FAIL: TestPay/takes_visa#01 (0.00s)";
    assert_eq!(judged(GO, "takes visa", &format!("{log}{again}")), failed());
    holds(
        GO,
        "takes visa",
        &format!("{log}    --- FAIL: TestPay/takes_visa_card (0.00s)"),
    );
}

#[test]
fn failures_are_read_in_all_words_that_are_known() {
    let cargo = "test pay::pays ... ok";
    for line in [
        "  TRY 2 TMT [   1.005s] (3/5) shop pay::pays",
        "  TRY 2 SEGV [   0.019s] (───) shop pay::pays",
        "  TRY 1 ABRT [   0.019s] (───) shop pay::pays",
        "  TRY 1 FAIL [   0.019s] (───) shop pays",
        "     XFAIL [   0.019s] (3/5) shop pay::pays",
        "      NEW1 [   0.019s] (3/5) shop pay::pays",
        "test pay::pays ... FAILED <0.012s>",
        "test pay::pays ... half a lineFAILED",
    ] {
        let log = format!("{cargo}\n{line}");
        assert_eq!(judged(RUST, "pays", &log), failed(), "{line}");
    }
    for line in [
        "  TRY 2 PASS [   0.010s] (3/5) shop pay::pays",
        "      LEAK [   0.010s] (3/5) shop pay::pays",
        "      SLOW [> 60.000s] (───) shop pay::pays",
        "  TRY 1 SLOW [> 60.000s] (───) shop pay::pays",
        "      INFO [   0.019s] shop pays",
    ] {
        holds(RUST, "pays", &format!("{cargo}\n{line}"));
    }
}

#[test]
fn failures_are_read_in_the_words_of_each_program() {
    for (path, name, passed, line) in [
        (
            GO,
            "TestPay",
            "--- PASS: TestPay (0.00s)",
            "half a line--- FAIL: TestPay (0.00s)",
        ),
        (
            GO,
            "TestPay",
            "--- PASS: TestPay (0.00s)",
            "=== FAIL: shop/pay TestPay (0.00s)",
        ),
        (SCRIPT, "pays", "✔ pays", "    1) pays"),
        (
            SCRIPT,
            "pays",
            "✔ pays",
            " FAIL  src/pay.test.ts > sums > pays (initial run, 1st retry)",
        ),
        (
            SCRIPT,
            "pays",
            "✔ pays",
            " × src/pay.test.ts > pays 5ms (retry x2)",
        ),
        (SCRIPT, "pays", "✓ pays (5 ms)", "  ● sums › pays"),
        (SCRIPT, "pays", "ok 1 pays", "not ok 1 pays"),
        (
            SCRIPT,
            "pays",
            "ok 1 - pays # time=1.00ms",
            "not ok 1 - pays # time=1.00ms",
        ),
        (
            "PayTest.java",
            "pays",
            "PayTest > pays() PASSED",
            "PayTest > pays() FAILED (1.2s)",
        ),
        (
            "PayTest.java",
            "pays",
            "PayTest > pays() PASSED",
            "PayTest > pays(String) > [1] visa FAILED",
        ),
    ] {
        holds(path, name, passed);
        assert_eq!(
            judged(path, name, &format!("{passed}\n{line}")),
            failed(),
            "{line}"
        );
    }
}

/// Node writes the reason, or only `SKIP`.
#[test]
fn a_test_that_does_not_count_is_no_proof() {
    for line in [
        "﹣ pays (0.85132ms) # no",
        "﹣ pays (0.086232ms) # SKIP",
        "✖ pays (0.220782ms) # no",
        "✔ pays (0.220782ms) # TODO",
        "ok 2 - pays # SKIP no",
        "not ok 3 - pays # TODO no",
    ] {
        is_open(SCRIPT, "pays", &format!("✔ pays\n{line}"));
    }
    holds(SCRIPT, "pays # 1", "ok 1 - pays \\# 1");
    assert_eq!(
        judged(SCRIPT, "pays # 1", "✖ pays # 1 (0.074483ms)"),
        failed()
    );
}

const END: &str =
    "========================= 1 passed, 1 skipped in 0.02s =========================";

/// `-rA` only says where a test was left out. It can be a case of any test in that file, and
/// also a part: pytest gives all these lines the word of the first one.
#[test]
fn a_skip_without_a_name_can_be_any_case_of_its_file() {
    for passed in [
        "PASSED tests/test_pay.py::test_visa[0]",
        "PASSED tests/test_pay.py::test_visa",
    ] {
        for skip in [
            "SKIPPED [1] tests/test_pay.py:14: no",
            // For a mark, pytest leaves out the line.
            "SKIPPED [1] tests/test_pay.py: no",
            "SKIPPED [12] tests/test_pay.py:14: no",
            "SUBSKIPPED[a b] (i=1) [1] tests/test_pay.py:14: no",
            // A helper can have left it out.
            "SKIPPED [1] tests/helper.py:14: no",
        ] {
            is_open(PY, "test_visa", &format!("{passed}\n{skip}\n{END}"));
        }
        let elsewhere = "SKIPPED [1] tests/test_tax.py:14: no";
        holds(PY, "test_visa", &format!("{passed}\n{elsewhere}\n{END}"));
    }
}

/// With `-v` each test that was left out has a name too. Only if none is missing, it is sure
/// that the lines without a name are about these.
#[test]
fn only_the_names_of_the_same_run_explain_a_skip() {
    let case = "PASSED tests/test_pay.py::test_visa[0]";
    let skip = "SKIPPED [1] tests/test_pay.py:14: no";
    let named = "tests/test_pay.py::test_other[1] SKIPPED (no)     [ 75%]";
    for end in [
        END,
        "1 passed, 1 skipped, 2 warnings in 61.02s (0:01:01)",
        "==================== 1 skipped, 1 deselected in 0.01s =====================",
    ] {
        holds(PY, "test_visa", &format!("{named}\n{case}\n{skip}\n{end}"));
        // The second run left out something else.
        let two_runs = format!("{named}\n{end}\n{case}\n{skip}\n{end}");
        is_open(PY, "test_visa", &two_runs);
    }
    let helper = "SKIPPED [1] tests/helper.py:14: no";
    holds(
        PY,
        "test_visa",
        &format!("{named}\n{case}\n{helper}\n{END}"),
    );

    let start = "============================= test session starts ==============================";
    for log in [
        // The first run never got to its end.
        format!("{named}\n{start}\n{case}\n{skip}\n{END}"),
        format!("{named}\n{case}\n{skip}"),
        format!("{named}\n{case}\nSKIPPED [2] tests/test_pay.py:14: no\n{END}"),
        format!("{named}\n{case}\n{skip}\n{helper}\n{END}"),
    ] {
        is_open(PY, "test_visa", &log);
    }
    // One name too many: some of them must be from elsewhere.
    let tax = "tests/test_tax.py::test_other SKIPPED (no)     [ 80%]";
    let log = format!("{tax}\n{named}\n{case}\n{skip}\n{END}");
    is_open(PY, "test_visa", &log);
    // With `-q`, pytest doesn't say where its run begins.
    let gradle = "MoneyTest > assumes() SKIPPED";
    let end = "1 passed, 1 skipped, 3 deselected in 0.01s";
    let log = format!("{gradle}\n{case}\n{skip}\n{end}");
    is_open(PY, "test_visa", &log);
    let log = format!("{gradle}\n{named}\n{case}\n{skip}\n{end}");
    holds(PY, "test_visa", &log);
    for named in [
        "XFAIL tests/test_pay.py::test_other - later",
        "tests/test_pay.py::test_other XFAIL (later)     [ 75%]",
        "XPASS tests/test_pay.py::test_other - later",
        "tests/test_pay.py::test_other SUBSKIP     [ 75%]",
    ] {
        is_open(PY, "test_visa", &format!("{named}\n{case}\n{skip}\n{END}"));
    }
}

/// `✔ waits 5ms` can be the test `waits`, or one that is called `waits 5ms`.
#[test]
fn a_name_that_can_be_that_of_a_longer_test_is_no_proof() {
    let state = |code: &str, name: &str, log: &str| {
        let path = [SCRIPT.to_string()];
        let head = Sha("one".into());
        let proposal = Proposal {
            criterion: CriterionId::of("Visa works"),
            commit: head.clone(),
            answer: Answer::Met,
            target: Some(Target::Test {
                path: SCRIPT.into(),
                name: name.into(),
            }),
            dispute: None,
        };
        let mut wanted = WantedFiles::new(&head, &[proposal], &path);
        wanted.read(SCRIPT, &Text::Whole(code.into()));
        judged_in(wanted.done(), SCRIPT, name, log)
    };
    let is_proof = |state| matches!(state, ProofState::Holds { .. });
    let test = |name: &str| format!("it('{name}', () => {{ expect(pay()).toBe(1); }});\n");
    let (short, both) = (test("waits"), test("waits") + &test("waits 5ms"));
    assert!(is_proof(state(&short, "waits", "✔ waits 5ms")));
    assert!(is_proof(state(&short, "waits", "✔ waits (5ms)")));
    assert!(is_proof(state(&both, "waits", "✔ waits")));
    assert!(is_proof(state(
        &test("waits 5ms"),
        "waits 5ms",
        "✔ waits 5ms"
    )));
    for (code, name, line) in [
        (&both, "waits", "✔ waits 5ms"),
        (&both, "waits 5ms", "✔ waits 5ms"),
        (
            &(test("waits") + &test("waits (5ms)")),
            "waits",
            "✔ waits (5ms)",
        ),
    ] {
        assert!(!is_proof(state(code, name, line)), "{name}: {line}");
        let failed = line.replace('✔', "✖");
        let log = format!("✔ {name}\n{failed}");
        assert!(!is_proof(state(code, name, &log)), "{name}: {failed}");
    }

    let grouped = test("c") + &test("b > c");
    let line = "✓ src/pay.test.ts > lone > b > c";
    assert!(is_proof(state(&test("c"), "c", line)));
    assert!(!is_proof(state(&grouped, "c", line)));
    assert!(!is_proof(state(&grouped, "b > c", line)));
    assert!(is_proof(state(&grouped, "c", "✓ src/pay.test.ts > c")));
}

/// The last lines of unittest.
const SUM: &str = "\n-----\nRan 2 tests in 0.003s\n\nOK";
const VISA: &str = "test_visa (tests.test_pay.TestPay.test_visa)";
const YEN: &str = "test_yen (tests.test_pay.TestPay.test_yen)";

#[test]
fn a_test_of_unittest_needs_an_end_of_its_own() {
    holds(PY, "test_visa", &format!("{VISA} ... ok\n{SUM}"));
    holds(
        PY,
        "test_visa",
        &format!("{VISA}\nPays by card. ... ok\n{SUM}"),
    );
    let next = format!("{VISA} ... ok\n{YEN} ... skipped 'no bank'\n{SUM}");
    holds(PY, "test_visa", &next);
    let warned = format!("{VISA} ... ok\npay.py:3: ResourceWarning: open\n{YEN} ... ok\n{SUM}");
    holds(PY, "test_visa", &warned);
    for end in ["FAIL", "ERROR"] {
        let log = format!("{VISA} ... {end}\n{SUM}");
        assert_eq!(judged(PY, "test_visa", &log), failed());
    }
    for other in [
        format!("{VISA} ... skipped 'no bank'"),
        format!("{VISA} ... expected failure"),
        format!("{VISA} ... paid\nok"),
        "test_visa_later (tests.test_pay.TestPay.test_visa_later) ... ok".into(),
        "test_visa (tests.test_card.TestCard.test_visa) ... ok".into(),
        "test_visa (__main__.TestPay.test_visa) ... ok".into(),
        ".".into(),
        // One class passes, and another one with the same test doesn't.
        format!("{VISA} ... ok\ntest_visa (tests.test_pay.TestYen.test_visa) ... skipped 'no'"),
        format!("{VISA} ... ok\ntest_visa (tests.test_pay.TestYen.test_visa) ... a\nskipped 'no'"),
        format!(
            "{VISA} ... ok\ntest_visa (tests.test_pay.TestYen.test_visa) (i=1) ... skipped 'no'"
        ),
    ] {
        is_open(PY, "test_visa", &format!("{other}\n{SUM}"));
    }
}

/// A test can write anything itself, also `ok` on a line of its own. A program that it starts
/// does that even with `-b`.
#[test]
fn a_test_that_writes_ok_and_does_not_count_is_no_proof() {
    for after in [
        "skipped 'no bank'",
        "expected failure",
        "paid\nskipped 'no bank'",
        "\nskipped 'no bank'",
        "ok\nskipped 'no bank'",
    ] {
        for start in [VISA.to_string(), format!("{VISA}\nPays by card.")] {
            let log = format!("{start} ... ok\n{after}\n{YEN} ... ok\n{SUM}");
            assert_eq!(
                judged(PY, "test_visa", &log),
                ProofState::Missing(Why::Skipped),
                "{log}"
            );
            // The agent that reviews gets these names.
            assert_eq!(
                names_of_passed(&tests_in(log.lines()).tests),
                [YEN],
                "{log}"
            );
        }
    }
    // The setup of the next class can have failed too, and the list says which one it was.
    let failed_after = format!("{VISA} ... ok\nERROR\n{YEN} ... ok\n");
    is_open(PY, "test_visa", &format!("{failed_after}{SUM}"));
    let listed = format!("{failed_after}\n=====\nERROR: {VISA}\n{SUM}");
    assert_eq!(judged(PY, "test_visa", &listed), failed());
    let part = format!("{VISA} ... ok\n\n  {VISA} (i=1) ... skipped 'part'\n{SUM}");
    is_open(PY, "test_visa", &part);
    assert_eq!(
        names_of_passed(&tests_in(part.lines()).tests),
        [""; 0],
        "{part}"
    );
}

/// What came after it can have been its real end.
#[test]
fn a_test_at_the_end_of_a_cut_output_is_no_proof() {
    let log = format!("{YEN} ... ok\n{VISA} ... ok");
    let ran = tests_in(log.lines());
    assert_eq!(names_of_passed(&ran.tests), [YEN]);
    assert!(ran.is_cut);
    let whole = format!("{log}\n{SUM}");
    assert!(!tests_in(whole.lines()).is_cut);
}

/// Its end can have stood in the rest of the line.
#[test]
fn a_line_that_was_cut_leaves_a_test_of_unittest_open() {
    let long = "x".repeat(2 * 1024 * 1024);
    for line in [
        format!("{VISA} ... {long}"),
        format!("{VISA} ... paid {}", LogLine::CUT),
        format!("{VISA} ... ok\n{long}"),
        format!("{VISA}\nPays {long}"),
    ] {
        let ran = tests_in(line.lines().chain([YEN_OK]).chain(SUM.lines()));
        assert!(ran.is_cut, "{}", &line[..100]);
        assert_eq!(names_of_passed(&ran.tests), [YEN], "{}", &line[..100]);
    }
    let known = format!("{VISA} ... {long}skipped 'no bank'\n{SUM}");
    let known = tests_in(known.lines());
    assert_eq!(
        (known.tests[0].end, known.is_cut),
        (TestEnd::Skipped, false)
    );
    let other = format!("{YEN_OK}\n{SUM}\nx {}", LogLine::CUT);
    assert!(!tests_in(other.lines()).is_cut);
}

/// Many lines of a log have a word and something in brackets.
#[test]
fn a_line_that_only_looks_like_a_test_of_unittest_leaves_nothing_open() {
    let passed = "tests/test_pay.py::TestPay::test_visa PASSED";
    let cut = format!("x {}", LogLine::CUT);
    for line in ["node (20.11.0)", "node (v20.11.0)\nnpm 10", "tools (a.b)\n"] {
        let log = format!("{line}\n{cut}\n{passed}");
        holds(PY, "test_visa", &log);
    }
    // The rest of this one can have been the text of the test, with its end.
    let log = format!("{VISA}\n{cut}\n{SUM}");
    assert!(tests_in(log.lines()).is_cut);
}

const YEN_OK: &str = "test_yen (tests.test_pay.TestPay.test_yen) ... ok";

/// Both can run after each other, and a test can also start the other one.
#[test]
fn a_failure_in_the_words_of_pytest_counts_while_a_test_of_unittest_is_open() {
    let log = format!(
        "tests/test_pay.py::TestPay::test_visa PASSED\n{YEN} ... x\n\
         FAILED tests/test_pay.py::TestPay::test_visa - expected failure"
    );
    assert_eq!(judged(PY, "test_visa", &log), failed());
}
