//! Checks that didn't pass, or not yet.

use super::*;
use crate::domain::checks::tests::check;
use crate::domain::{Check, CheckState, Flaw, Job, Run};

/// A check that belongs to no known run.
fn other(name: &str, state: CheckState, need: Need) -> Check {
    Check {
        need,
        at: Some(at(4)),
        ..check(name, state)
    }
}

fn with_checks(checks: Vec<Check>) -> Pr {
    Pr { checks, ..fine() }
}

#[test]
fn a_failed_check_is_named_with_its_start_and_its_turn() {
    let failed = Check {
        url: Some("https://ci.example.com/4".into()),
        ..other("test", CheckState::Failed, Need::Required)
    };
    let why = of_pr(with_checks(vec![failed.clone()]));
    let reason = only(&why);
    assert_eq!(reason.why.short(), "\"test\" of \"ci\" failed");
    assert_eq!((&reason.turn, reason.since), (&StuckTurn::You, Some(at(4))));
    assert_eq!(
        reason.opens,
        StuckPlace::Web("https://ci.example.com/4".into())
    );

    let theirs = Pr {
        author: lena(),
        ..with_checks(vec![Check {
            url: None,
            ..failed
        }])
    };
    let why = of_pr(theirs);
    let reason = only(&why);
    assert_eq!(reason.turn, StuckTurn::Person("Lena".into()));
    assert_eq!(reason.opens, StuckPlace::Checks);
}

#[test]
fn every_state_that_is_not_fine_is_a_reason_or_named_as_unread() {
    use CheckState::*;
    let nobody = StuckTurn::Nobody;
    let you = StuckTurn::You;
    let of = |state| of_pr(with_checks(vec![other("test", state, Need::Required)]));
    for (state, turn, text) in [
        (Waiting, &nobody, "waits to start"),
        (Running, &nobody, "isn't finished"),
        (TimedOut, &you, "took too long"),
        (Cancelled, &you, "was cancelled"),
        (ActionRequired, &you, "needs somebody on GitHub"),
        (StartupFailure, &you, "couldn't start"),
        (AwaitingApproval, &you, "waits for an approval"),
        (Stale, &you, "never ended"),
    ] {
        let why = of(state);
        let reason = only(&why);
        assert_eq!(reason.why.short(), format!("\"test\" of \"ci\" {text}"));
        assert_eq!(reason.turn, *turn, "{state:?}");
    }
    for state in [Passed, Skipped, Neutral] {
        assert!(of(state).is_free(), "{state:?}");
    }
    // Whoever reads the pull request makes a gap of it. Without one, it is still not fine.
    let unclear = Pr {
        clean: Cleanliness::Unknown(vec![Gap::CheckUnclear("test".into())]),
        ..with_checks(vec![other("test", Other, Need::Required)])
    };
    assert_eq!(of_pr(unclear).unread.len(), 1);
    assert_eq!(of(Other).unread.len(), 1);
}

#[test]
fn the_checks_that_a_merge_needs_come_first() {
    let of = |name, need| other(name, CheckState::Failed, need);
    let checks = vec![
        of("a", Need::Optional),
        of("b", Need::Unknown),
        of("c", Need::Required),
    ];
    let texts = texts(&of_pr(with_checks(checks)));
    let expected = [
        "\"c\" of \"ci\" failed",
        "\"b\" of \"ci\" failed",
        "\"a\" of \"ci\" failed, not required",
    ];
    assert_eq!(texts, expected);

    let draft = Pr {
        draft: true,
        ..with_checks(vec![of("a", Need::Optional)])
    };
    let expected = ["still a draft", "\"a\" of \"ci\" failed, not required"];
    assert_eq!(super::texts(&of_pr(draft)), expected);
}

fn run_of_pr(id: u64, state: RunState) -> Run {
    Run {
        pr: Some(pr_id(1)),
        head: Sha("c01".into()),
        workflow: "ci".into(),
        at: at(6),
        ..run(id, state)
    }
}

fn with_run(pr: Pr, run: Run) -> Snapshot {
    Snapshot {
        runs: vec![run],
        ..with_pr(pr)
    }
}

#[test]
fn a_known_run_names_its_jobs_and_opens_there() {
    let job = |id, name: &str, state| Job {
        id,
        name: name.into(),
        state,
        seconds: None,
        steps: Vec::new(),
    };
    let jobs = vec![
        job(8, "build", RunState::Passed),
        job(9, "test", RunState::Failed),
    ];
    let failed = Run {
        jobs: Some(jobs),
        ..run_of_pr(7, RunState::Failed)
    };
    let named = Check {
        run: Some(7),
        job: Some(9),
        ..other("test", CheckState::Failed, Need::Optional)
    };
    let why_with = |run| why(&with_run(with_checks(vec![named.clone()]), run));
    let why = why_with(failed.clone());
    let reason = only(&why);
    let text = "\"test\" of \"ci\" failed, not required";
    assert_eq!((&*reason.why.short(), reason.since), (text, Some(at(6))));
    let job = Some(9);
    assert_eq!(reason.opens, StuckPlace::Run { run: 7, job });

    // Nobody has read its jobs, but the pull request names this one.
    let unread = Run {
        jobs: None,
        at: at(3),
        ..failed.clone()
    };
    let why = why_with(unread);
    assert_eq!(only(&why).opens, StuckPlace::Run { run: 7, job });
    assert_eq!(only(&why).why.short(), text);

    // Such as with a broken workflow file.
    let broken = Run {
        jobs: Some(Vec::new()),
        ..run_of_pr(8, RunState::StartupFailure)
    };
    let why = super::why(&with_run(fine(), broken));
    assert_eq!(texts(&why), ["\"ci\" couldn't start"]);
    let job = None;
    assert_eq!(only(&why).opens, StuckPlace::Run { run: 8, job });
}

#[test]
fn a_run_of_an_older_commit_holds_nothing_up() {
    let old = Run {
        head: Sha("c00".into()),
        ..run_of_pr(7, RunState::Failed)
    };
    assert!(why(&with_run(fine(), old)).is_free());
}

#[test]
fn a_deployment_names_what_it_is_for() {
    let waits = |waits_for| Run {
        waits_for,
        jobs: Some(Vec::new()),
        ..run_of_pr(7, RunState::WaitingForApproval)
    };
    let text = |waits_for| texts(&why(&with_run(fine(), waits(waits_for))));
    assert_eq!(text(None), ["\"ci\" waits for an approval"]);
    let one = Some(vec!["live".into()]);
    assert_eq!(text(one), ["\"ci\" waits for an approval for \"live\""]);
    let two = Some(vec!["live".into(), "test".into()]);
    let expected = "\"ci\" waits for an approval for \"live\" and 1 more";
    assert_eq!(text(two), [expected]);
}

/// What GitHub says about a merge can be newer than the checks.
#[test]
fn a_check_that_only_the_state_of_the_merge_names_counts_too() {
    let with = |by, checks| Pr {
        merge: blocked(by),
        ..with_checks(checks)
    };
    let name = || "test".to_string();
    for (block, text) in [
        (MergeBlock::CheckFailed(name()), "failed"),
        (MergeBlock::CheckMissing(name()), "hasn't started"),
        (MergeBlock::CheckStale(name()), "never ended"),
        (
            MergeBlock::CheckNeedsApproval(name()),
            "waits for an approval",
        ),
        (MergeBlock::CheckRunning(name()), "isn't finished"),
    ] {
        let why = of_pr(with(vec![block], Vec::new()));
        assert_eq!(texts(&why), [format!("\"test\" {text}")]);
        assert_eq!(only(&why).opens, StuckPlace::Checks);
    }
    let failed = || vec![MergeBlock::CheckFailed(name())];
    let passed = other("test", CheckState::Passed, Need::Required);
    assert_eq!(of_pr(with(failed(), vec![passed])).reasons.len(), 1);
    // Both say the same.
    let known = other("test", CheckState::Failed, Need::Required);
    let both = of_pr(with(failed(), vec![known]));
    assert_eq!(only(&both).since, Some(at(4)));
}

#[test]
fn a_failure_that_only_its_own_run_can_clear_opens_that_run() {
    let flaw = |run| Flaw::FailedInRun {
        check: "test".into(),
        workflow: Some("ci".into()),
        run,
    };
    let flaws = vec![Flaw::CheckFailed("test".into()), flaw(5)];
    let gaps = Vec::new();
    let pr = Pr {
        clean: Cleanliness::NotClean { flaws, gaps },
        ..fine()
    };
    // The name alone says nothing more.
    let why = of_pr(pr.clone());
    assert_eq!(only(&why).opens, StuckPlace::Checks, "nobody knows run 5");

    let mut known = with_run(pr, run_of_pr(5, RunState::Passed));
    let why = super::why(&known);
    let job = None;
    assert_eq!(only(&why).opens, StuckPlace::Run { run: 5, job });

    // One of the same name in another place failed too, and doesn't stand for it.
    let elsewhere = other("test", CheckState::Failed, Need::Required);
    known.prs[0].checks = vec![elsewhere];
    assert_eq!(super::why(&known).reasons.len(), 2);
    known.runs.clear();
    assert_eq!(
        super::why(&known).reasons.len(),
        1,
        "nobody can tell them apart"
    );
}

#[test]
fn a_gap_that_names_a_check_is_a_reason() {
    let name = || "test".to_string();
    let run = 5;
    for (gap, text) in [
        (Gap::RequiredMissing(name()), "hasn't started"),
        (Gap::CheckStale(name()), "never ended"),
        (Gap::StillRunning(name()), "isn't finished"),
        (Gap::ApprovalPending(name()), "waits for an approval"),
        (
            Gap::CancelledThenSkipped { check: name(), run },
            "was cancelled",
        ),
    ] {
        let why = of_pr(Pr {
            clean: Cleanliness::Unknown(vec![gap]),
            ..fine()
        });
        assert_eq!(texts(&why), [format!("\"test\" {text}")]);
        assert_eq!(why.unread, []);
    }
}

/// GitHub lists the runs beside the checks, each with the name of its workflow.
#[test]
fn a_run_says_nothing_new_while_one_of_its_jobs_stands_the_same() {
    use CheckState::{AwaitingApproval, Running, Waiting};
    let whole = |gap: fn(String) -> Gap| Cleanliness::Unknown(vec![gap("ci".into())]);
    let with = |state, gap| {
        let checks = vec![other("test", state, Need::Required)];
        let clean = whole(gap);
        texts(&of_pr(Pr {
            clean,
            ..with_checks(checks)
        }))
    };
    let running = "\"test\" of \"ci\" isn't finished";
    let starting = "\"test\" of \"ci\" waits to start";
    let approval = "\"test\" of \"ci\" waits for an approval";
    assert_eq!(with(Running, Gap::StillRunning), [running]);
    assert_eq!(with(Waiting, Gap::StillRunning), [starting]);
    assert_eq!(with(AwaitingApproval, Gap::ApprovalPending), [approval]);
    // Of the run, its state only tells that it failed.
    for (state, text) in [
        (CheckState::Failed, "failed"),
        (CheckState::TimedOut, "took too long"),
        (CheckState::StartupFailure, "couldn't start"),
        (CheckState::ActionRequired, "needs somebody on GitHub"),
    ] {
        let flaws = vec![Flaw::CheckFailed("ci".into())];
        let gaps = Vec::new();
        let why = of_pr(Pr {
            clean: Cleanliness::NotClean { flaws, gaps },
            ..with_checks(vec![other("test", state, Need::Required)])
        });
        assert_eq!(texts(&why), [format!("\"test\" of \"ci\" {text}")]);
    }
    // One that was cancelled doesn't tell why the run failed.
    let cancelled = Pr {
        clean: Cleanliness::NotClean {
            flaws: vec![Flaw::CheckFailed("ci".into())],
            gaps: Vec::new(),
        },
        ..with_checks(vec![other("test", CheckState::Cancelled, Need::Required)])
    };
    assert_eq!(of_pr(cancelled).reasons.len(), 2);
    // Another job, which isn't listed yet, waits for a yes.
    let both = ["\"ci\" waits for an approval", running];
    assert_eq!(with(Running, Gap::ApprovalPending), both);
    // This is another workflow.
    let other_one = Pr {
        clean: Cleanliness::Unknown(vec![Gap::StillRunning("lint".into())]),
        ..with_checks(vec![other("test", Running, Need::Required)])
    };
    assert_eq!(of_pr(other_one).reasons.len(), 2);
}

#[test]
fn a_gap_of_the_merge_that_names_a_check_is_a_reason_too() {
    let pr = Pr {
        merge: MergeState::Unknown(vec![Gap::RequiredMissing("test".into())]),
        ..fine()
    };
    assert_eq!(texts(&of_pr(pr)), ["\"test\" hasn't started"]);
}

#[test]
fn an_unfinished_check_that_a_merge_may_need_comes_before_one_that_it_does_not() {
    let of = |name, need| other(name, CheckState::Running, need);
    let checks = vec![
        of("a", Need::Optional),
        of("b", Need::Unknown),
        of("c", Need::Required),
    ];
    let expected = [
        "\"c\" of \"ci\" isn't finished",
        "\"b\" of \"ci\" isn't finished",
        "\"a\" of \"ci\" isn't finished, not required",
    ];
    assert_eq!(texts(&of_pr(with_checks(checks))), expected);
}

#[test]
fn that_no_check_ran_is_named_if_the_repo_has_any() {
    let pr = Pr {
        clean: Cleanliness::Unknown(vec![Gap::NoCheckRan]),
        ..fine()
    };
    assert!(of_pr(pr.clone()).is_free());
    let mut s = with_run(pr, run(7, RunState::Passed));
    let unread = [StuckUnread::OfPr(pr_id(1), Gap::NoCheckRan)];
    assert_eq!(why(&s).unread, unread);
    s.runs[0].repo = "shop/web".into();
    assert!(why(&s).is_free());
}
