use super::*;
use crate::github::log_text::log_lines;

fn names(log: &str) -> Vec<String> {
    failed_tests(&log_lines(log.as_bytes()))
}

/// Of each tool a log, and the tests that failed in it.
fn assert_names(cases: &[(&str, &str, &[&str])]) {
    for (tool, log, expected) in cases {
        assert_eq!(names(log), *expected, "{tool}");
    }
}

#[test]
fn tools_for_rust_python_and_go_name_their_failed_tests() {
    assert_names(&[
        (
            "cargo test",
            "running 3 tests\ntest cart::adds ... FAILED\ntest cart::removes ... ok\n\
             test cart::panics - should panic ... FAILED\n\n---- cart::adds stdout ----\n\
             test src/lib.rs - total (line 12) ... FAILED\n\nfailures:\n    cart::adds\n\n\
             test result: FAILED. 1 passed; 3 failed; 0 ignored",
            &[
                "cart::adds",
                "cart::panics - should panic",
                "src/lib.rs - total",
            ],
        ),
        (
            "cargo nextest",
            "        PASS [   0.011s] ( 3/21) shop cart::removes\n\
             \x20       FAIL [   0.200s] ( 4/21) shop cart::adds\n\
             \x20    TIMEOUT [  60.200s] shop::ui cart::waits\n\
             \x20    SIGSEGV [   0.200s] shop cart::breaks\n────────────\n\
             \x20    Summary [   1.6s] 21 tests run: 19 passed, 2 failed, 3 skipped\n\
             \x20       FAIL [   0.200s] ( 4/21) shop cart::adds",
            &[
                "shop cart::adds",
                "shop::ui cart::waits",
                "shop cart::breaks",
            ],
        ),
        (
            "cargo nextest with retries",
            "  TRY 1 FAIL [   0.1s] ( 1/2) shop cart::flaky\n\
             \x20 TRY 2 PASS [   0.1s] ( 1/2) shop cart::flaky\n\
             \x20 TRY 1 FAIL [   0.1s] ( 2/2) shop cart::adds\n\
             \x20 TRY 2 FAIL [   0.1s] ( 2/2) shop cart::adds\n────────────\n\
             \x20    Summary [   0.4s] 2 tests run: 1 passed (1 flaky), 1 failed\n\
             \x20  FLAKY 2/2 [   0.1s] ( 1/2) shop cart::flaky\n\
             \x20 TRY 2 FAIL [   0.1s] ( 2/2) shop cart::adds",
            &["shop cart::adds"],
        ),
        (
            "pytest",
            "tests/test_cart.py F.\n=== short test summary info ===\n\
             FAILED tests/test_cart.py::test_total - assert 3 == 4\n\
             FAILED tests/test_cart.py::TestCart::test_add[a - b] - KeyError: 'x'\n\
             ERROR tests/test_db.py::test_reads - ConnectionError\n\
             ERROR tests/test_broken.py - SyntaxError\n=== 2 failed, 1 passed in 0.03s ===",
            &[
                "tests/test_cart.py::test_total",
                "tests/test_cart.py::TestCart::test_add[a - b]",
                "tests/test_db.py::test_reads",
            ],
        ),
        (
            "go test",
            "ok  \texample.test/shop/price\t0.002s\n--- FAIL: TestTotal (0.00s)\n\
             \x20   --- FAIL: TestTotal/empty (0.00s)\n        a_test.go:12: got 3\n\
             \x20   --- PASS: TestTotal/one (0.00s)\n--- FAIL: TestAdd (0.01s)\nFAIL\n\
             FAIL\texample.test/shop/cart\t0.003s\n--- FAIL: TestAdd (0.01s)\nFAIL\n\
             FAIL\texample.test/shop/stock\t0.003s\nFAIL",
            &[
                "example.test/shop/cart TestTotal/empty",
                "example.test/shop/cart TestAdd",
                "example.test/shop/stock TestAdd",
            ],
        ),
        (
            "gotestsum",
            "=== Failed\n=== FAIL: cart TestTotal/empty (0.00s)\n    a_test.go:12: got 3\n\
             === FAIL: cart TestAdd (re-run 1) (0.00s)\n\nDONE 3 tests, 2 failures in 0.1s",
            &["cart TestTotal/empty", "cart TestAdd"],
        ),
    ]);
}

#[test]
fn tools_for_javascript_name_their_failed_tests() {
    assert_names(&[
        (
            "vitest",
            " ✓ src/price.test.ts (2 tests) 3ms\n\n FAIL  src/cart.test.ts > cart > adds\n\
             AssertionError: expected 3 to be 4\n FAIL  src/broken.test.ts [ src/broken.test.ts ]",
            &["src/cart.test.ts > cart > adds"],
        ),
        (
            "jest",
            "PASS src/price.test.js\nFAIL src/cart.test.js (5.1 s)\n  ● Console\n\n\
             \x20 ● cart › adds\n\n    expect(received).toBe(expected)\n\n  ● removes\n\n\
             FAIL ui src/page.test.js\n  ● Test suite failed to run\n\nTests: 2 failed\n\
             Summary of all failing tests\nFAIL src/cart.test.js (5.1 s)\n  ● cart › adds",
            &[
                "src/cart.test.js › cart › adds",
                "src/cart.test.js › removes",
            ],
        ),
        (
            "Playwright",
            "  1) [chromium] › tests/cart.spec.ts:12:5 › cart › adds ───────\n\n\
             \x20   Error: Timed out\n\n  1 failed\n\
             \x20   [chromium] › tests/cart.spec.ts:12:5 › cart › adds ───────\n  1 flaky\n\
             \x20   [chromium] › tests/cart.spec.ts:30:5 › cart › waits ──────\n  3 passed (4.2m)",
            &["[chromium] › tests/cart.spec.ts › cart › adds"],
        ),
    ]);
}

#[test]
fn older_and_other_tools_name_their_failed_tests() {
    assert_names(&[
        (
            "unittest",
            "======================================\n\
             FAIL: test_total (tests.test_cart.CartTest.test_total)\n\
             --------------------------------------\nAssertionError: 3 != 4\n\
             ======================================\n\
             ERROR: test_add (tests.test_cart.CartTest) (count=1)\n\
             --------------------------------------\nFAILED (failures=1, errors=1)",
            &[
                "test_total (tests.test_cart.CartTest.test_total)",
                "test_add (tests.test_cart.CartTest)",
            ],
        ),
        (
            "Gradle",
            "> Task :test FAILED\n\nCartTest > adds() FAILED\n\
             \x20   org.opentest4j.AssertionFailedError at CartTest.java:12\n\n\
             2 tests completed, 1 failed",
            &["CartTest > adds()"],
        ),
        (
            "Maven",
            "[ERROR] Tests run: 2, Failures: 1, Errors: 0, Skipped: 0, Time elapsed: 0.05 s \
             <<< FAILURE! -- in shop.CartTest\n\
             [ERROR] shop.CartTest.adds -- Time elapsed: 0.012 s <<< FAILURE!\n\
             [ERROR] removes(shop.CartTest)  Time elapsed: 0.002 s  <<< ERROR!\n\
             [ERROR] Tests run: 2, Failures: 1, Time elapsed: 0.05 s <<< FAILURE!\n\
             [ERROR]   CartTest.adds:12 expected: <4> but was: <3>",
            &["shop.CartTest.adds", "removes(shop.CartTest)"],
        ),
        (
            "RSpec",
            "Failed examples:\n\nrspec ./spec/cart_spec.rb:12 # Cart adds an item\n\
             rspec './spec/cart_spec.rb[1:2:1]' # Cart removes an item",
            &[
                "spec/cart_spec.rb Cart adds an item",
                "spec/cart_spec.rb Cart removes an item",
            ],
        ),
        (
            "dotnet",
            "  Passed Shop.CartTests.Removes [2 ms]\n  Failed Shop.CartTests.Adds(a: 1, b: 2) [12 ms]\n\
             \x20 Failed Shop.CartTests.Waits [1 s]\n  Failed to restore the packages [again]\n\
             Failed!  - Failed:     2, Passed:     1, Skipped:     0, Total:     3",
            &["Shop.CartTests.Adds(a: 1, b: 2)", "Shop.CartTests.Waits"],
        ),
        (
            "PHPUnit",
            "There was 1 error:\n\n1) Shop\\CartTest::testReads\nException: x\n\n--\n\n\
             There were 2 failures:\n\n1) Shop\\CartTest::testAdds\nFailed asserting that 3 is 4.\n\n\
             2) Shop\\CartTest::testAdds with data set \"two\" (2, 2)\n\nFAILURES!\n\
             Tests: 4, Assertions: 4, Failures: 2.\n\n1) Shop\\Other::testSkipped",
            &[
                "Shop\\CartTest::testReads",
                "Shop\\CartTest::testAdds",
                "Shop\\CartTest::testAdds with data set \"two\" (2, 2)",
            ],
        ),
    ]);
}

/// A wrong name would say that a test failed that nobody ran.
#[test]
fn what_only_looks_like_a_test_is_left_out() {
    for log in [
        "",
        "test result: FAILED. 47 passed; 1 failed",
        "FAILED (failures=1)",
        "BUILD FAILED",
        "FAIL",
        "FAIL: the server didn't answer",
        "Failed to connect [3 s]",
        "> Task :compile FAILED",
        "Deploy > production FAILED: no right",
        "1) a list\n2) of things",
        "● nothing before it",
        "1 failed\nand more",
        "--- FAIL: TestTotal (0.00s)",
        "=== FAIL: cart",
        "TRY 1 FAIL [ 0.1s] shop cart::adds",
        "rspec ./spec/cart_spec.rb:12",
        "##[group]test cart::adds ... FAILED",
        "##[command]test cart::adds ... FAILED",
        "[ERROR]  <<< FAILURE!",
        "test  ... FAILED",
        "FAIL [ 0.1s",
        "FAILED ::",
    ] {
        assert_eq!(names(log), [""; 0], "{log}");
    }
}

#[test]
fn a_log_full_of_failed_tests_stays_small() {
    let log: String = (0..5_000)
        .map(|number| format!("test cart::adds_{number} ... FAILED\n"))
        .collect();
    assert_eq!(names(&log).len(), MOST);

    let long = format!(
        "test {} ... FAILED\ntest short ... FAILED",
        "ä".repeat(MAX_CHARS + 1)
    );
    assert_eq!(names(&long), ["short"]);
}

/// `ERROR` and a path is how programs in Rust log, also with a time before it.
#[test]
fn a_line_of_a_log_is_no_test_of_pytest() {
    for log in [
        "ERROR cart::db: connection refused",
        "2024-01-01T00:00:00Z ERROR hyper::client: no route",
        "ERROR std::runtime_error: no config",
        "FAILED cart::db - no connection",
    ] {
        assert_eq!(names(log), [""; 0], "{log}");
    }
}

#[test]
fn notes_of_jest_are_no_tests() {
    let file = "FAIL src/cart.test.js\n";
    for note in [
        "Cannot log after tests are done. Did you forget to wait?",
        "Validation Warning:",
        "Deprecation Warning:",
        "Console",
        "Test suite failed to run",
    ] {
        assert_eq!(names(&format!("{file}  ● {note}")), [""; 0], "{note}");
    }
    assert_eq!(names(&format!("{file}  ● adds")).len(), 1);
}

/// Only the note itself is no test.
#[test]
fn a_group_of_tests_can_begin_like_a_note_of_jest() {
    for name in [
        "Console › prints a line",
        "ConsoleLogger › writes",
        "Test suite failed to run › is told",
    ] {
        let log = format!("FAIL src/log.test.js\n  ● {name}");
        assert_eq!(names(&log), [format!("src/log.test.js › {name}")]);
    }
}
