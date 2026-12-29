//! What stands beside the proofs.

use super::*;
use crate::domain::proof::Fit;

fn a_file(path: &str) -> Target {
    Target::Test {
        path: path.into(),
        name: "pays".into(),
    }
}

fn check(name: &str) -> Target {
    Target::Check { name: name.into() }
}

fn change() -> Target {
    Target::Change {
        path: "tests/pay.rs".into(),
        line: 3,
    }
}

fn point(state: State) -> Point {
    Point {
        criterion: VISA.into(),
        state,
    }
}

fn fit(way: Way, target: &Target) -> Option<Fit> {
    let told = way.clone();
    let shown = point(State::Settled(way)).beside(&[target], Some(&told));
    let SeenCheck::Planned { fit, .. } = shown else {
        panic!("a check");
    };
    fit
}

#[test]
fn another_kind_of_proof_is_never_the_planned_one() {
    let other = Some(Fit::OtherKind);
    assert_eq!(fit(test("pays"), &check("Tests")), other);
    assert_eq!(fit(test("pays"), &change()), other);
    assert_eq!(fit(run("Tests"), &a_file("tests/pay.rs")), other);
    assert_eq!(fit(run("Tests"), &change()), other);
    for target in [a_file("tests/pay.rs"), change(), check("the button")] {
        assert_eq!(fit(look("the button"), &target), other, "{target:?}");
    }
}

#[test]
fn a_run_with_another_name_is_another_one() {
    for name in ["Unit tests", "unit  tests", "`Unit tests`"] {
        assert_eq!(fit(run(name), &check("Unit tests")), Some(Fit::Fits));
    }
    for name in ["Lint", "", "Unit tests 2"] {
        assert_eq!(fit(run("Unit tests"), &check(name)), Some(Fit::OtherRun));
    }
}

#[test]
fn a_test_in_another_file_is_still_a_test() {
    for path in ["tests/pay.rs", "./tests/pay.rs"] {
        assert_eq!(fit(test("pays"), &a_file(path)), Some(Fit::Fits), "{path}");
    }
    for path in ["tests/Pay.rs", "pay.rs", ""] {
        let fit = fit(test("pays"), &a_file(path));
        assert_eq!(fit, Some(Fit::OtherFile), "{path}");
    }
    let open = Way::test("pays", None).expect("a check");
    assert_eq!(fit(open, &a_file("src/other.rs")), Some(Fit::Fits));
}

/// Nobody but the agent that plans knows the last two, so they are not agreed.
#[test]
fn it_says_who_stands_behind_a_check() {
    let objection = words("It never reads a log.");
    let states = [
        (State::Settled(run("Tests")), CheckBy::Agents, true),
        (State::ByUser(run("Tests")), CheckBy::User, true),
        (State::AsTold(run("Tests")), CheckBy::AfterAnswer, false),
        (
            State::Changed {
                way: run("Tests"),
                objection,
                reason: None,
            },
            CheckBy::AfterObjection,
            false,
        ),
    ];
    for (state, by, is_agreed) in states {
        let way = SeenWay::Run {
            name: "Tests".into(),
        };
        let expected = SeenCheck::Planned { way, by, fit: None };
        assert_eq!(point(state).beside(&[], None), expected);
        assert_eq!(by.is_agreed(), is_agreed, "{by:?}");
    }
}

/// A proposal would look as if somebody had settled it, and "none" as if nobody were at it.
#[test]
fn a_check_that_is_not_settled_is_open() {
    let objection = || words("It never reads a log.");
    let open = [
        State::NotProposed,
        State::Proposed(run("Tests")),
        State::NotRead(run("Tests")),
        State::Objected {
            way: run("Tests"),
            objection: objection(),
        },
        State::Disputed {
            way: run("Tests"),
            objection: objection(),
            reason: None,
        },
        State::Told {
            way: Some(run("Tests")),
            objection: None,
        },
    ];
    for state in open {
        let shown = point(state.clone()).beside(&[&check("Tests")], Some(&run("Tests")));
        assert_eq!(shown, SeenCheck::Open, "{state:?}");
    }
    assert_eq!(point(State::Open).beside(&[], None), SeenCheck::Missing);
    assert_eq!(point(State::Without).beside(&[], None), SeenCheck::Without);
}

/// The story can have a criterion twice, with a proof for each.
#[test]
fn one_planned_proof_among_several_is_enough() {
    let (shown, planned) = (a_file("tests/pay.rs"), check("Tests"));
    let fit = |targets: &[&Target]| {
        let point = point(State::Settled(run("Tests")));
        let SeenCheck::Planned { fit, .. } = point.beside(targets, Some(&run("Tests"))) else {
            panic!("a check");
        };
        fit
    };
    assert_eq!(fit(&[&shown, &planned]), Some(Fit::Fits));
    assert_eq!(fit(&[&shown, &check("Lint")]), Some(Fit::OtherKind));
    assert_eq!(fit(&[&check("Lint"), &shown]), Some(Fit::OtherRun));
}

#[test]
fn the_words_of_a_check_are_all_there() {
    let shown = |way| match point(State::Settled(way)).beside(&[], None) {
        SeenCheck::Planned { way, .. } => way,
        other => panic!("{other:?}"),
    };
    let a_test = SeenWay::Test {
        shows: "pays".into(),
        path: Some("tests/pay.rs".into()),
    };
    assert_eq!(shown(test("pays")), a_test);
    let a_look = SeenWay::Look {
        at: "the button".into(),
    };
    assert_eq!(shown(look("the button")), a_look);
}

/// The user can set a check after the review, or while it runs.
#[test]
fn a_proof_fits_only_a_check_that_its_reviewer_was_told() {
    let now = Way::test("A blocked card is refused", Some("tests/pay.rs")).expect("a check");
    let point = point(State::ByUser(now));
    let fit = |targets: &[&Target], told: Option<&Way>| {
        let SeenCheck::Planned { fit, .. } = point.beside(targets, told) else {
            panic!("a check");
        };
        fit
    };
    let proof = a_file("tests/pay.rs");
    let not_compared = Some(Fit::NotCompared);
    assert_eq!(fit(&[&proof], Some(&test("pays"))), not_compared);
    assert_eq!(fit(&[&proof], None), not_compared);
    assert_eq!(fit(&[&check("Tests")], None), not_compared);
    assert_eq!(fit(&[], None), None, "there is nothing to compare");

    let spelled = Way::test("a blocked card is refused.", Some("./tests/pay.rs"));
    let spelled = spelled.expect("a check");
    assert_eq!(fit(&[&proof], Some(&spelled)), Some(Fit::Fits));
}
