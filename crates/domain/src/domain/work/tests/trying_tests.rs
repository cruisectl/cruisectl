//! When the app is tried, and what becomes of what that shows.

use super::support::*;
use crate::domain::work::*;
use crate::domain::{CheckState, Gap, Sha};

fn finding(id: &str) -> FindingId {
    FindingId(format!("trial/{id}"))
}

/// All is fine at GitHub, and the settings say how to start the app. If this commit was tried,
/// that has found nothing.
fn with_app(work: &Work) -> Facts {
    let findings = (work.tried == work.pushed).then(Vec::new);
    Facts {
        trial: Some(TrialFacts {
            findings,
            wants_another: false,
        }),
        ..facts(work)
    }
}

fn with_findings(work: &Work, ids: &[&str]) -> Facts {
    Facts {
        trial: Some(TrialFacts {
            findings: Some(ids.iter().map(|id| finding(id)).collect()),
            wants_another: false,
        }),
        ..facts(work)
    }
}

/// An agent has got a place and tries the app.
fn trying() -> Work {
    let work = checking(queued());
    let next = told(&work, with_app(&work)).work;
    assert_eq!(next.phase, Phase::Doing(Step::Try));
    until(next, Step::Try)
}

/// The app was tried, and GitHub is asked once more.
fn tried() -> Work {
    let work = trying();
    let work = send(&work, &well(&work)).work;
    assert_eq!((work.phase, &work.hold), (Phase::Checking, &None));
    work
}

#[test]
fn it_is_tried_when_nothing_else_is_left() {
    let work = checking(queued());
    assert_eq!(judge(&work, &with_app(&work)), Verdict::Try);

    let mut running = with_app(&work);
    let check = crate::domain::checks::tests::check("lint", CheckState::Running);
    running.evidence.checks.push(check);
    let mut unread = with_app(&work);
    unread.evidence.gaps = vec![Gap::SourceFailed("checks".into())];
    let first = [
        Facts {
            trial: with_app(&work).trial,
            ..failing(&work, "lint", "no")
        },
        Facts {
            findings: Some(vec![FindingId("f".into())]),
            ..with_app(&work)
        },
        Facts {
            findings: None,
            ..with_app(&work)
        },
        Facts {
            wants_review: true,
            ..with_app(&work)
        },
        Facts {
            disputes: vec![Open::Finding(FindingId("f".into()))],
            ..with_app(&work)
        },
        running,
        unread,
    ];
    for facts in first {
        let verdict = judge(&work, &facts);
        assert!(
            !matches!(verdict, Verdict::Try | Verdict::Clean),
            "{verdict:?}"
        );
    }
}

#[test]
fn an_agent_tries_the_pushed_commit_in_a_conversation_of_its_own() {
    let work = trying();
    let record = work.step.as_ref().expect("a step");
    assert_eq!(record.before.head, work.pushed);
    let conversation = record.before.conversation.expect("a conversation");
    assert!(!conversation.is_started);
    assert_ne!(Some(conversation), work.conversation);
    assert!(work.runs_agent());

    let work = tried();
    assert_eq!(work.tried, work.pushed);
    assert_eq!(work.counts.trials, 1);
}

/// A commit that is only here is nothing that anybody could merge.
#[test]
fn a_commit_that_is_only_here_is_not_tried() {
    let work = Work {
        head: Some(Sha("local".into())),
        ..checking(queued())
    };
    let next = told(&work, with_app(&work)).work;
    let work = until(next, Step::Try);
    let record = work.step.as_ref().expect("a step");
    assert_ne!(work.head, work.pushed);
    assert_eq!(record.before.head, work.pushed);
}

/// The program that reviews does it, which can be another one than the writer.
#[test]
fn a_missing_login_is_the_one_of_the_reviewer() {
    let work = trying();
    let command = "codex login";
    let asked = send(&work, &ends(&work, StepEnd::Login(command.into()))).work;
    assert_eq!(need(&asked), &Need::ReviewerLogin(command.into()));
}

/// The text says what was tried, so it is written after the trial.
#[test]
fn a_trial_that_finds_nothing_leads_to_a_clean_work() {
    let work = tried();
    let next = told(&work, with_app(&work)).work;
    assert_eq!(next.phase, Phase::Doing(Step::Describe));
    let work = checking(next);
    let work = told(&work, with_app(&work)).work;
    assert_eq!((work.phase, work.counts.trials), (Phase::Clean, 1));
}

#[test]
fn without_a_start_command_nothing_changes() {
    let work = checking(queued());
    assert_eq!(judge(&work, &facts(&work)), Verdict::Clean);
    let next = told(&work, facts(&work)).work;
    assert_eq!(next.phase, Phase::Doing(Step::Describe));

    // The settings can change while it waits for an agent.
    let work = trying();
    let end = StepEnd::Done(Yield::NothingToTry);
    let work = send(&work, &ends(&work, end)).work;
    assert_eq!((work.phase, &work.tried), (Phase::Checking, &None));
    assert_eq!(judge(&work, &facts(&work)), Verdict::Clean);
}

#[test]
fn a_finding_starts_a_fix() {
    let work = tried();
    let facts = with_findings(&work, &["f"]);
    assert_eq!(
        judge(&work, &facts),
        Verdict::Fix(vec![Open::Finding(finding("f"))])
    );
    let work = until(told(&work, facts).work, Step::Fix);
    let told = &work.step.as_ref().expect("a fix").before.told;
    assert_eq!(told, &[Open::Finding(finding("f"))]);
    assert_eq!(work.round, 1);
}

#[test]
fn a_new_commit_is_tried_again() {
    let work = tried();
    let first = work.pushed.clone();
    let work = checking(told(&work, with_findings(&work, &["f"])).work);
    assert_ne!(work.pushed, first);
    assert_eq!(work.tried, first);

    assert_eq!(judge(&work, &with_app(&work)), Verdict::Try);
    let work = until(told(&work, with_app(&work)).work, Step::Try);
    let work = send(&work, &well(&work)).work;
    assert_eq!((&work.tried, work.counts.trials), (&work.pushed, 2));
}

#[test]
fn the_fourth_trial_asks_the_user() {
    let mut work = tried();
    for nth in 1..TRIALS {
        work = checking(told(&work, with_findings(&work, &["f"])).work);
        work = until(told(&work, with_app(&work)).work, Step::Try);
        work = send(&work, &well(&work)).work;
        assert_eq!(work.counts.trials, nth + 1);
    }
    let work = checking(told(&work, with_findings(&work, &["f"])).work);
    let asked = told(&work, with_app(&work)).work;
    assert_eq!(need(&asked), &Need::TrialsUsed);
    assert_eq!(asked.step, None);

    let more = wish(&asked, Wish::Go).work;
    assert_eq!(more.hold, None);
    let work = until(more, Step::Try);
    let work = send(&work, &well(&work)).work;
    assert_eq!(work.counts.trials, 1);
}

/// What it says is lost, so another one has to say it. That can't go on for ever.
#[test]
fn a_trial_without_a_word_is_repeated_only_a_few_times() {
    let mut work = tried();
    let nothing = |work: &Work| Facts {
        trial: Some(TrialFacts::default()),
        ..facts(work)
    };
    for _ in 1..TRIALS {
        work = until(told(&work, nothing(&work)).work, Step::Try);
        work = send(&work, &well(&work)).work;
    }
    let asked = told(&work, nothing(&work)).work;
    assert_eq!(need(&asked), &Need::TrialsUsed);

    let gone = StepEnd::Done(Yield::NothingToTry);
    let mut work = trying();
    for _ in 1..TRIALS {
        work = send(&work, &ends(&work, gone.clone())).work;
        work = until(told(&work, with_app(&work)).work, Step::Try);
    }
    let work = send(&work, &ends(&work, gone)).work;
    assert_eq!(need(&told(&work, with_app(&work)).work), &Need::TrialsUsed);
}

/// The writer can be right, but it can't say so alone.
#[test]
fn what_the_writer_rejects_is_tried_again() {
    let point = Open::Finding(finding("f"));
    let work = tried();
    let fixing = until(told(&work, with_findings(&work, &["f"])).work, Step::Fix);
    let how = Settled::Rejected("It is meant so.".into());
    let answer = Answer {
        point: point.clone(),
        how,
    };
    let same = with_answers(last_files(&fixing), vec![answer]);
    let work = send(&fixing, &ends(&fixing, StepEnd::Done(same))).work;
    let work = until(work, Step::Commit);
    let nothing = StepEnd::Done(Yield::Commit(None));
    let work = send(&work, &ends(&work, nothing)).work;
    assert_eq!((work.phase, &work.hold), (Phase::Checking, &None));
    assert_eq!(work.pushed, work.tried);

    let wants = Facts {
        trial: Some(TrialFacts {
            findings: Some(Vec::new()),
            wants_another: true,
        }),
        unjudged: vec![point.clone()],
        ..facts(&work)
    };
    assert_eq!(judge(&work, &wants), Verdict::Try);
    let work = until(told(&work, wants).work, Step::Try);
    let work = send(&work, &well(&work)).work;

    // The next trial still sees it, so the user decides.
    let disputed = Facts {
        disputes: vec![point.clone()],
        ..with_app(&work)
    };
    let work = told(&work, disputed).work;
    assert_eq!(need(&work), &Need::Disputed(vec![point]));
}

/// It would be left out of every fix, and nobody would notice.
#[test]
fn a_rejected_finding_that_still_counts_is_a_question() {
    let point = Open::Finding(finding("f"));
    let rejection = Rejection {
        point: point.clone(),
        reason: "It is meant so".into(),
    };
    let work = Work {
        rejected: vec![rejection],
        ..tried()
    };
    let verdict = judge(&work, &with_findings(&work, &["f"]));
    assert_eq!(verdict, Verdict::Ask(Need::Disputed(vec![point])));
}

#[test]
fn a_trial_of_another_commit_proves_nothing() {
    let mut work = trying();
    let record = work.step.as_mut().expect("a step");
    record.before.head = Some(Sha("old".into()));
    let asked = send(&work, &well(&work)).work;
    assert_eq!(need(&asked), &Need::StepUnclear(Step::Try));
}

/// People read it now, so no agent starts any more, but the user hears what is wrong.
#[test]
fn with_the_team_nobody_tries_it() {
    let work = send_knowingly(&checking(queued())).work;
    assert_eq!(work.phase, Phase::WithTeam);
    let ready = |facts: Facts| Facts {
        pr: PrState::Ready,
        ..facts
    };
    let next = told(&work, ready(with_app(&work)));
    assert_eq!((next.order, &next.work.hold), (None, &None));

    let next = told(&work, ready(with_findings(&work, &["f"]))).work;
    let point = Open::Finding(finding("f"));
    assert_eq!(need(&next), &Need::NotCleanWithTeam(vec![point]));
}

/// A version from before saved nothing about trials.
#[test]
fn an_older_work_goes_on() {
    let work = checking(queued());
    let mut saved = serde_json::to_value(&work).expect("write");
    let fields = saved.as_object_mut().expect("an object");
    assert!(!fields.contains_key("tried"), "nothing to say yet");
    assert!(
        !fields["counts"]
            .as_object()
            .expect("counts")
            .contains_key("trials")
    );
    fields.remove("tried");
    let read = Work::read(&work.place(), &saved.to_string());
    assert_eq!(read, work);
    assert_eq!(judge(&read, &with_app(&read)), Verdict::Try);
    assert_eq!(judge(&read, &facts(&read)), Verdict::Clean);

    let work = tried();
    let saved = serde_json::to_string(&work).expect("write");
    assert_eq!(Work::read(&work.place(), &saved), work);
}

#[test]
fn a_finding_of_a_trial_has_words_of_its_own() {
    let (trial, review) = (
        Open::Finding(finding("f")),
        Open::Finding(FindingId("g".into())),
    );
    let names = [
        "a finding of our review".to_string(),
        "a finding from trying the app".to_string(),
    ];
    let both = Need::RoundsUsed(vec![trial, review]);
    assert_eq!(Hold::Needs(both).details(), names);
}
