use jiff::Timestamp;

use super::*;

fn seen(run: u64, branch: &str, names: &[&str]) -> FailedRun {
    FailedRun {
        repo: "shop/pay".into(),
        at: FailedIn {
            run,
            attempt: 1,
            branch: branch.into(),
            // A later run has a higher number.
            at: Timestamp::from_second(run.try_into().expect("a time")).expect("a time"),
        },
        names: names.iter().map(|name| (*name).into()).collect(),
        knows_all: true,
    }
}

/// The name of each test with the runs in which it failed too.
fn told(tests: &FailedTests) -> Vec<(&str, Vec<u64>)> {
    let runs = |test: &FailedTest| test.elsewhere.iter().map(|at| at.run).collect();
    let tests = tests.shown.iter();
    tests.map(|test| (test.name.as_str(), runs(test))).collect()
}

#[test]
fn a_test_that_failed_elsewhere_comes_first_with_these_runs() {
    let known = TestHistory::default();
    known.compare(seen(3, "main", &["adds"]));
    known.compare(seen(4, "PAY-1", &["adds", "waits"]));

    let tests = known.compare(seen(9, "PAY-2", &["new", "adds"]));

    assert_eq!(told(&tests), [("adds", vec![4, 3]), ("new", vec![])]);
    assert_eq!((tests.compared, tests.more), (2, 0));
    assert_eq!(tests.shown[0].elsewhere[1].branch, "main");
}

#[test]
fn a_later_run_counts_as_well() {
    let known = TestHistory::default();
    known.compare(seen(9, "main", &["adds"]));

    let tests = known.compare(seen(3, "PAY-2", &["adds"]));

    assert_eq!(told(&tests), [("adds", vec![9])]);
}

#[test]
fn a_run_is_never_compared_with_itself() {
    let known = TestHistory::default();
    for _ in 0..2 {
        let tests = known.compare(seen(9, "main", &["adds"]));
        assert_eq!((told(&tests), tests.compared), (vec![("adds", vec![])], 0));
    }

    let mut again = seen(9, "main", &["adds"]);
    again.at.attempt = 2;
    let tests = known.compare(again);
    assert_eq!(told(&tests), [("adds", vec![9])]);
    assert_eq!(tests.shown[0].elsewhere[0].attempt, 1);
}

#[test]
fn a_run_of_another_repo_says_nothing() {
    let known = TestHistory::default();
    known.compare(FailedRun {
        repo: "shop/web".into(),
        ..seen(3, "main", &["adds"])
    });
    known.compare(FailedRun {
        repo: "Shop/Pay".into(),
        ..seen(4, "main", &["adds"])
    });

    let tests = known.compare(seen(9, "main", &["adds"]));

    assert_eq!((told(&tests), tests.compared), (vec![("adds", vec![4])], 1));
}

/// Its log was read, but no test of it is known.
#[test]
fn a_run_without_names_is_not_counted() {
    let known = TestHistory::default();
    known.compare(seen(3, "main", &[]));

    let tests = known.compare(seen(9, "main", &["adds"]));

    assert_eq!(tests.compared, 0);
}

/// GitHub can delete a log between two looks.
#[test]
fn what_was_known_about_a_run_stays() {
    let known = TestHistory::default();
    known.compare(seen(3, "main", &["adds"]));
    known.compare(seen(3, "main", &[]));

    let tests = known.compare(seen(9, "main", &["adds"]));

    assert_eq!(told(&tests), [("adds", vec![3])]);
}

#[test]
fn of_each_branch_only_the_newest_run_is_told() {
    let known = TestHistory::default();
    for run in 1..=9 {
        known.compare(seen(run, "main", &["adds"]));
    }
    for run in 10..=16 {
        known.compare(seen(run, &format!("PAY-{run}"), &["adds"]));
    }

    let tests = known.compare(seen(20, "PAY-20", &["adds"]));

    assert_eq!(told(&tests), [("adds", vec![16, 15, 14, 13, 12])]);
    assert_eq!(tests.shown[0].more, 3);
}

/// It says more about a test than a run of the same branch.
#[test]
fn an_earlier_attempt_is_told_beside_its_branch() {
    let known = TestHistory::default();
    known.compare(seen(9, "main", &["adds"]));
    known.compare(seen(12, "main", &["adds"]));
    let mut again = seen(9, "main", &["adds"]);
    again.at.attempt = 2;

    let tests = known.compare(again);

    assert_eq!(told(&tests), [("adds", vec![12, 9])]);
}

/// An open page asks every 20 seconds.
#[test]
fn many_looks_at_an_attempt_push_no_other_out() {
    let known = TestHistory::default();
    known.compare(seen(1, "main", &["adds"]));
    let names: Vec<String> = (0..500).map(|number| format!("test {number}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    for _ in 0..50 {
        known.compare(seen(2, "main", &names));
    }

    let tests = known.compare(seen(9, "main", &["adds"]));

    assert_eq!((told(&tests), tests.compared), (vec![("adds", vec![1])], 2));
}

/// Whatever one of the two looks has read is known.
#[test]
fn two_looks_at_an_attempt_are_taken_together() {
    let in_part = |names: &[&str]| FailedRun {
        knows_all: false,
        ..seen(3, "main", names)
    };
    for (first, second, unsure) in [
        (in_part(&["adds"]), in_part(&["waits"]), 1),
        (in_part(&["adds"]), seen(3, "main", &["adds", "waits"]), 0),
        (seen(3, "main", &["adds", "waits"]), in_part(&[]), 0),
    ] {
        let known = TestHistory::default();
        known.compare(first);
        known.compare(second);

        let tests = known.compare(seen(9, "main", &["adds", "waits", "new"]));

        let expected = [("adds", vec![3]), ("waits", vec![3]), ("new", vec![])];
        assert_eq!(told(&tests), expected);
        assert_eq!((tests.compared, tests.in_part), (1, unsure));
    }
}

#[test]
fn many_tests_and_many_runs_stay_small() {
    let known = TestHistory::default();
    let names: Vec<String> = (0..500).map(|number| format!("test {number}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    for run in 1..=100 {
        known.compare(seen(run, "main", &names));
    }

    let tests = known.compare(seen(101, "main", &names));

    assert_eq!((tests.shown.len(), tests.more), (MOST_SHOWN, 450));
    let kept = known.0.lock().expect("no panic");
    let count: usize = kept.iter().map(|seen| seen.names.len()).sum();
    assert_eq!(count, MOST_NAMES);
    assert_eq!(
        kept.back().expect("one").at.run,
        101,
        "the newest one stays"
    );
    drop(kept);

    for run in 1..=2 * MOST_RUNS {
        known.compare(seen(run as u64, "main", &["adds"]));
    }
    assert_eq!(known.0.lock().expect("no panic").len(), MOST_RUNS);
}
