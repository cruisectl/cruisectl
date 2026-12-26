//! A commit whose changes of the checks were judged here.

use super::text_tests::gaps_with_texts;
use super::*;

fn head() -> Sha {
    Sha("c01".into())
}

fn weak(id: &str) -> WeakId {
    WeakId(id.into())
}

fn judged_with(open: &[&str]) -> JudgedChecks {
    JudgedChecks {
        head: head(),
        open: open.iter().map(|id| weak(id)).collect(),
    }
}

fn changed(path: &str) -> Gap {
    Gap::ChecksChanged(path.into())
}

#[test]
fn a_change_of_the_checks_that_was_judged_is_no_doubt() {
    let unknown = Cleanliness::Unknown(vec![changed("ci.yml"), changed("lint.yml")]);

    let clean = unknown.with_judged(&judged_with(&[]), &head(), true);

    assert_eq!(clean, Cleanliness::Clean(head()));
}

/// The judgment is only about what changed.
#[test]
fn everything_else_still_counts() {
    let failed = Flaw::CheckFailed("lint".into());
    for (gap, ..) in gaps_with_texts() {
        let others = if gap == changed("x") {
            Vec::new()
        } else {
            vec![gap.clone()]
        };
        let gaps = in_order([gap, changed("ci.yml")]);
        let unknown = Cleanliness::Unknown(gaps.clone());
        let known = unknown.with_judged(&judged_with(&[]), &head(), true);
        assert_eq!(known, super::judged(Vec::new(), others.clone(), &head()));

        let flaws = vec![failed.clone()];
        let not_clean = Cleanliness::NotClean { flaws, gaps };
        let known = not_clean.with_judged(&judged_with(&[]), &head(), true);
        let flaws = vec![failed.clone()];
        let gaps = others;
        assert_eq!(known, Cleanliness::NotClean { flaws, gaps });
    }
}

#[test]
fn a_weakened_check_without_a_reason_is_a_flaw() {
    let open = judged_with(&["w1", "w2"]);
    let both = || vec![Flaw::Weakened(weak("w1")), Flaw::Weakened(weak("w2"))];
    let clean = Cleanliness::Clean(head());
    let not_clean = |flaws, gaps| Cleanliness::NotClean { flaws, gaps };

    let known = clean.with_judged(&open, &head(), true);
    assert_eq!(known, not_clean(both(), Vec::new()));

    // Whoever makes it pass like that hides the others.
    let others = not_clean(vec![Flaw::Conflict], vec![Gap::NoCheckRan]);
    let known = others.with_judged(&open, &head(), true);
    let flaws = [both(), vec![Flaw::Conflict]].concat();
    assert_eq!(known, not_clean(flaws, vec![Gap::NoCheckRan]));
}

/// Somebody has pushed since, or the newest commit is only here.
#[test]
fn a_judgment_about_another_commit_says_nothing() {
    let newer = Sha("c02".into());
    for clean in [
        Cleanliness::Unknown(vec![changed("ci.yml")]),
        Cleanliness::Clean(newer.clone()),
        Cleanliness::NotClean {
            flaws: vec![Flaw::Conflict],
            gaps: vec![changed("ci.yml")],
        },
    ] {
        assert_eq!(clean.with_judged(&judged_with(&["w"]), &newer, true), clean);
    }
    // What was read is about another commit than the one that is shown.
    let old = Cleanliness::Clean(newer);
    assert_eq!(old.with_judged(&judged_with(&[]), &head(), true), old);
}

/// Then it can bring changes along that the engine hasn't compared.
#[test]
fn for_another_target_the_changed_files_stay_a_doubt() {
    let unknown = Cleanliness::Unknown(vec![changed("ci.yml")]);
    assert_eq!(
        unknown.with_judged(&judged_with(&[]), &head(), false),
        unknown
    );

    let known = unknown.with_judged(&judged_with(&["w"]), &head(), false);

    let flaws = vec![Flaw::Weakened(weak("w"))];
    let gaps = vec![changed("ci.yml")];
    assert_eq!(known, Cleanliness::NotClean { flaws, gaps });
}
