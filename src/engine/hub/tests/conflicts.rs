//! A conflict that is known while GitHub looks again whether there still is one.

use super::*;
use crate::domain::{Gap, MergeBlock, Sha};

fn in_conflict() -> Pr {
    Pr {
        merge: MergeState::Blocked {
            by: vec![MergeBlock::Conflict],
            gaps: Vec::new(),
        },
        clean: Cleanliness::NotClean {
            flaws: vec![Flaw::Conflict],
            gaps: Vec::new(),
        },
        ..pr(1)
    }
}

/// What GitHub answers right after a push to `main`.
fn looking_again() -> Pr {
    let pending = vec![Gap::MergeStatePending];
    Pr {
        merge: MergeState::Unknown(pending.clone()),
        clean: Cleanliness::Unknown(pending),
        ..pr(1)
    }
}

fn without_conflict() -> Pr {
    Pr {
        merge: MergeState::Ready,
        clean: Cleanliness::Clean(pr(1).head),
        ..pr(1)
    }
}

/// The pull request after these answers, one after the other.
fn after(readings: &[Pr]) -> Pr {
    let mut hub = Hub::default();
    for (reading, second) in readings.iter().zip(1..) {
        let answer = GitHubData {
            prs: vec![reading.clone()],
            ..data(&[&repo_id()], 1)
        };
        sync(&mut hub, fetched(answer, Vec::new()), second);
    }
    hub.shown_prs().remove(0)
}

#[test]
fn a_conflict_stays_while_github_looks_again() {
    let again = after(&[in_conflict(), looking_again()]);
    assert!(again.has_conflict());
    // The rest doesn't claim to know it.
    let (merge, clean) = (looking_again().merge, looking_again().clean);
    assert_eq!((again.merge, again.clean), (merge, clean));

    let twice = [in_conflict(), looking_again(), looking_again()];
    assert!(after(&twice).has_conflict());

    // Another reason stops the merge too, and then only the checks lack the answer.
    let draft = Pr {
        merge: MergeState::Blocked {
            by: vec![MergeBlock::Draft],
            gaps: Vec::new(),
        },
        ..looking_again()
    };
    assert!(after(&[in_conflict(), draft]).has_conflict());
}

#[test]
fn a_conflict_goes_once_github_says_so() {
    assert!(!after(&[in_conflict(), without_conflict()]).has_conflict());
    let later = [
        in_conflict(),
        looking_again(),
        without_conflict(),
        looking_again(),
    ];
    assert!(!after(&later).has_conflict());
    assert!(!after(&[looking_again()]).has_conflict());
}

#[test]
fn a_conflict_says_nothing_about_another_commit_or_target() {
    let others = [
        Pr {
            head: Sha("newer".into()),
            ..looking_again()
        },
        Pr {
            base: "release".into(),
            ..looking_again()
        },
        Pr {
            state: PrState::Merged(at(1)),
            ..looking_again()
        },
    ];
    for other in others {
        assert!(
            !after(&[in_conflict(), other.clone()]).has_conflict(),
            "{other:?}"
        );
    }
}

/// It was read for a merge, and is newer than the list.
#[test]
fn a_plan_without_a_conflict_ends_a_remembered_one() {
    let known = Pr {
        had_conflict: true,
        ..looking_again()
    };
    assert!(known.has_conflict());
    let with_plan = Pr {
        merge: MergeState::Ready,
        clean: Cleanliness::Clean(known.head.clone()),
        ..known
    };
    assert!(!with_plan.has_conflict());
}
