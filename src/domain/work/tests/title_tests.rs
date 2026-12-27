//! A check that refuses the title of the pull request.

use super::support::*;
use crate::domain::checks::tests::check;
use crate::domain::work::*;
use crate::domain::{Check, CheckState};

fn of_run(name: &str, run: u64, attempt: u32) -> Check {
    Check {
        run: Some(run),
        attempt: Some(attempt),
        workflow_id: Some(1),
        ..check(name, CheckState::Failed)
    }
}

/// The title is refused in this attempt of a run, and there is another one to try.
fn refused(work: &Work, run: u64, attempt: u32) -> Facts {
    Facts {
        can_retitle: true,
        ..with_checks(work, vec![of_run("PR title", run, attempt)])
    }
}

/// The work after its only try.
fn retitled() -> Work {
    let work = checking(queued());
    let next = told(&work, refused(&work, 7, 1));
    assert_eq!(does(&next), Step::Retitle);
    send(&next.work, &well(&next.work)).work
}

#[test]
fn a_refused_title_is_repaired_without_a_round() {
    let work = retitled();
    assert_eq!((work.phase, work.round), (Phase::Checking, 0));
    assert_eq!(judge(&work, &facts(&work)), Verdict::Clean);
}

#[test]
fn a_title_that_is_refused_again_is_a_question() {
    let work = retitled();
    let asks = told(&work, refused(&work, 8, 1)).work;
    assert_eq!(need(&asks), &Need::CheckNeedsYou("PR title".into()));
    assert_eq!(asks.round, 0);

    // The user can answer as often as they like. There is still no second try.
    let again = wish(&asks, Wish::Go).work;
    let asks = told(&again, refused(&again, 9, 1)).work;
    assert_eq!(need(&asks), &Need::CheckNeedsYou("PR title".into()));
}

#[test]
fn a_title_that_we_can_not_repair_is_a_question_at_once() {
    let work = checking(queued());
    let facts = Facts {
        can_retitle: false,
        ..refused(&work, 7, 1)
    };
    let asks = told(&work, facts).work;
    assert_eq!(need(&asks), &Need::CheckNeedsYou("PR title".into()));
    assert!(!asks.counts.is_retitled);
}

/// GitHub is fine then, and the user would look in the wrong place.
#[test]
fn a_title_that_waits_for_something_else_does_not_blame_github() {
    for why in [Why::Jira, Why::OwnData, Why::Unreachable] {
        let waiting = |work: &Work| {
            let facts = Facts {
                can_retitle: false,
                title_waits: Some(why),
                ..refused(work, 7, 1)
            };
            Event::Facts(Box::new(facts))
        };
        let work = looks_on(checking(queued()), waiting, 0, 59);
        assert_eq!(work.wait.map(|wait| wait.why), Some(why));
        assert!(!work.counts.is_retitled, "the try is still there");
        let late = looks_on(work, waiting, 60, 60);
        assert_eq!(need(&late), &Need::WaitedTooLong(why));

        let again = wish(&late, Wish::Go).work;
        let next = told(&again, refused(&again, 7, 1));
        assert_eq!(does(&next), Step::Retitle);
    }
}

/// A crash right after the save must not lead to a second try.
#[test]
fn the_try_is_used_up_before_anything_is_sent() {
    let work = checking(queued());
    let next = told(&work, refused(&work, 7, 1));
    assert!(next.work.counts.is_retitled);

    let saved = serde_json::to_string(&next.work).expect("write");
    let read = Work::read(&next.work.place(), &saved);
    assert_eq!(read, next.work);
}

/// Many workflows don't start when somebody changes a title.
#[test]
fn a_run_that_only_saw_the_old_title_starts_again() {
    let work = retitled();
    let next = told(&work, refused(&work, 7, 1));
    assert_eq!(looks(&next), Step::Rerun { run: 7, attempt: 1 });

    let started = send(&next.work, &finds(&next.work, Found::NotDone)).work;
    let work = send(&started, &well(&started)).work;
    let waits = told(&work, refused(&work, 7, 1)).work;
    let why = waits.wait.map(|wait| wait.why);
    assert_eq!(why, Some(Why::ChecksRunning), "it isn't there yet");

    let asks = told(&waits, refused(&waits, 7, 2)).work;
    assert_eq!(need(&asks), &Need::CheckNeedsYou("PR title".into()));
}

/// No agent starts for that one alone, so nothing else would start the checks anew.
#[test]
fn a_run_starts_again_although_a_check_of_another_service_failed() {
    let work = retitled();
    let sonar = Check {
        run: None,
        ..check("sonar", CheckState::Failed)
    };
    let facts = with_checks(&work, vec![of_run("PR title", 7, 1), sonar]);
    let next = told(&work, facts);
    assert_eq!(looks(&next), Step::Rerun { run: 7, attempt: 1 });
}

/// Then the user hears which check it is, and not that a run was started too often.
#[test]
fn a_run_that_was_started_too_often_does_not_hold_up_the_others() {
    let work = retitled();
    let refused_by = |last: u64| {
        let checks = [7, 8].into_iter().filter(|run| *run <= last);
        let checks = checks.map(|run| Check {
            workflow_id: Some(run),
            ..of_run("PR title", run, 1)
        });
        with_checks(&work, checks.collect())
    };
    let used_up = Reruns {
        run: 7,
        times: RERUNS,
        attempt: 0,
    };
    let refused = [7, 8].map(|run| Attempt { run, attempt: 1 });
    let work = Work {
        reruns: vec![used_up],
        refused: refused.into(),
        ..work.clone()
    };
    let again = Verdict::Rerun { run: 8, attempt: 1 };
    assert_eq!(judge(&work, &refused_by(8)), again);
    let asks = Verdict::Ask(Need::CheckNeedsYou("PR title".into()));
    assert_eq!(judge(&work, &refused_by(7)), asks);
}

#[test]
fn an_agent_never_hears_of_a_refused_title() {
    let work = checking(queued());
    let lint = of_run("lint", 3, 1);
    let mut both = refused(&work, 7, 1);
    both.evidence.checks.push(lint.clone());
    assert_eq!(judge(&work, &both), Verdict::Retitle);

    let work = retitled();
    let mut both = refused(&work, 7, 1);
    both.evidence.checks.push(Check {
        workflow_id: Some(2),
        ..lint
    });
    let Verdict::Fix(open) = judge(&work, &both) else {
        panic!("the other check has to be fixed");
    };
    assert_eq!(open.len(), 1);
    assert!(matches!(&open[0], Open::Check { name, .. } if name == "lint"));
}

/// Otherwise the round for another check would look like a standstill.
#[test]
fn a_refused_title_is_no_standstill() {
    let refusing = |work: &Work, other: &str| {
        let mut facts = failing(work, other, other);
        let title = of_run("PR title", 7, 1);
        let error = FirstError::of(&title, "Use another title".into());
        facts.evidence.checks.push(title);
        facts.errors.push(error);
        facts
    };
    let work = checking(queued());
    let fixed = checking(told(&work, refusing(&work, "lint")).work);
    assert_eq!(fixed.round, 1);
    let next = told(&fixed, refusing(&fixed, "test")).work;
    assert_eq!((next.phase, next.round), (Phase::Doing(Step::Fix), 2));
}

/// Everything else can still be running.
#[test]
fn a_title_is_repaired_only_once_all_checks_have_ended() {
    let work = checking(queued());
    let mut facts = refused(&work, 7, 1);
    facts.evidence.checks.push(Check {
        workflow_id: Some(2),
        ..check("test", CheckState::Running)
    });
    assert_eq!(judge(&work, &facts), Verdict::Wait(Why::ChecksRunning));
}

#[test]
fn a_check_is_about_the_title_by_its_name() {
    let work = checking(queued());
    let is_about = |name: &str, workflow: Option<&str>| {
        let check = Check {
            workflow: workflow.map(Into::into),
            ..of_run(name, 7, 1)
        };
        let facts = Facts {
            can_retitle: true,
            ..with_checks(&work, vec![check])
        };
        judge(&work, &facts) == Verdict::Retitle
    };
    for name in [
        "PR title",
        "Validate PR title",
        "pr-title",
        "PRTitle",
        "Check pull request title",
        "title",
        "lint-title",
        "Semantic Pull Request",
        "semantic-pr",
        "Conventional commit title",
    ] {
        assert!(is_about(name, None), "{name}");
    }
    for job in ["main", "check", "validate", "Lint PR", "title"] {
        assert!(is_about(job, Some("PR title")), "{job}");
    }
    for job in ["Unit tests", "build", "lint docs"] {
        assert!(!is_about(job, Some("PR title")), "{job}");
    }
    assert!(!is_about("main", Some("PR title and tests")));
    for name in [
        "test",
        "Page titles",
        "test title bar",
        "entitlements of a PR",
        "semantic release",
        "semantic-release (PR preview)",
        "PR title and tests",
        "Lint PR",
        "commitlint",
        "",
    ] {
        assert!(!is_about(name, Some("CI")), "{name}");
    }
}

#[test]
fn a_check_is_about_the_title_if_its_first_error_quotes_all_of_it() {
    let work = checking(queued());
    let is_about = |title: &str, error: &str| {
        let facts = Facts {
            can_retitle: true,
            title: title.into(),
            ..failing(&work, "main", error)
        };
        judge(&work, &facts) == Verdict::Retitle
    };
    let error = "No release type found in pull request title \"Pay by card\". Add a prefix";
    assert!(is_about("Pay by card", error));
    let broken = "Error: the title\n  \"Pay by  card\"\nis not allowed";
    assert!(is_about("Pay by card", broken));
    let many = "Titles need a type: \"Pay by card\"";
    assert!(is_about("Pay by card", many));
    for (title, error) in [
        ("Pay by card or cash", error),
        // Something else can have this name too.
        (
            "Pay by card",
            "assertion failed: \"Pay by card\" is missing",
        ),
        (
            "Pay by card",
            "No release type found in the title \"Pay by cards\"",
        ),
        ("Pay by card", "The title \"No Pay by card\" is refused"),
        ("", "The title is refused\n\nLook at \"\""),
        // The word is only in our own title.
        ("Fix the title", "expected \"Fix the title\" on the page"),
    ] {
        assert!(!is_about(title, error), "{title}: {error}");
    }
}

/// The team reads it now, and nothing is changed without a word.
#[test]
fn a_title_that_people_read_is_not_changed() {
    let work = checking(queued());
    let work = wish(&work, Wish::Sent(Told::default())).work;
    let next = told(
        &work,
        Facts {
            pr: PrState::Ready,
            ..refused(&work, 7, 1)
        },
    );
    assert!(matches!(need(&next.work), Need::NotCleanWithTeam(_)));
}

/// Its first error quotes this title.
fn quoting(work: &Work, check: Check, title: &str) -> Facts {
    let error = format!("No release type found in the title \"{title}\"");
    Facts {
        title: "Pay by card".into(),
        can_retitle: true,
        errors: vec![FirstError::of(&check, error)],
        ..with_checks(work, vec![check])
    }
}

/// The run that is still there quotes the old title, also once it was started again. GitHub
/// gives it the same data.
#[test]
fn a_check_that_was_known_by_its_error_stays_known_after_the_title_has_changed() {
    let main = |attempt| of_run("main", 7, attempt);
    let work = checking(queued());
    let next = told(&work, quoting(&work, main(1), "Pay by card"));
    assert_eq!(does(&next), Step::Retitle);
    let work = send(&next.work, &well(&next.work)).work;
    let saved = serde_json::to_string(&work).expect("write");
    let work = Work::read(&work.place(), &saved);
    let old = |attempt| Facts {
        title: "feat: pay by card".into(),
        ..quoting(&work, main(attempt), "Pay by card")
    };
    let again = Verdict::Rerun { run: 7, attempt: 1 };
    assert_eq!(judge(&work, &old(1)), again);
    let asks = Verdict::Ask(Need::CheckNeedsYou("main".into()));
    assert_eq!(judge(&work, &old(2)), asks);

    // Nobody can read the error any more.
    let mut unread = old(2);
    unread.errors.clear();
    assert_eq!(judge(&work, &unread), asks);

    // Now it is about something else, and so is the same name in another workflow.
    let mut other = old(2);
    other.errors[0].text = "error[E0308]: mismatched types".into();
    assert!(matches!(judge(&work, &other), Verdict::Fix(_)));
    let check = Check {
        workflow_id: Some(2),
        ..main(2)
    };
    let other = Facts {
        title: "feat: pay by card".into(),
        ..quoting(&work, check, "Pay by card")
    };
    assert!(matches!(judge(&work, &other), Verdict::Fix(_)));
}

#[test]
fn a_check_stays_known_after_the_user_has_written_a_title() {
    let work = checking(queued());
    let main = || of_run("main", 7, 1);
    let need_of = Need::CheckNeedsYou("main".into());
    let mut again = work;
    for _ in 0..2 {
        let facts = Facts {
            can_retitle: false,
            ..quoting(&again, main(), "Pay by card")
        };
        let asks = told(&again, facts).work;
        assert_eq!((need(&asks), asks.title_checks.len()), (&need_of, 1));
        again = wish(&asks, Wish::Go).work;
    }
    let facts = Facts {
        title: "fix: my own".into(),
        can_retitle: false,
        ..quoting(&again, main(), "Pay by card")
    };
    let asks = told(&again, facts).work;
    assert_eq!((need(&asks), asks.round), (&need_of, 0));
}

/// It says by its name that it is about titles, so no agent can help. But it may not have
/// looked at ours.
#[test]
fn a_check_for_titles_that_surely_refuses_none_is_a_question() {
    let work = checking(queued());
    let failed = |state, text: Option<&str>| {
        let check = Check {
            state,
            ..of_run("PR title", 7, 1)
        };
        let errors = text.map(|text| FirstError::of(&check, text.into()));
        Facts {
            title: "Pay by card".into(),
            can_retitle: true,
            errors: errors.into_iter().collect(),
            ..with_checks(&work, vec![check])
        }
    };
    for (state, text) in [
        (CheckState::TimedOut, None),
        (CheckState::TimedOut, Some("The title is refused")),
        (
            CheckState::Failed,
            Some("Resource not accessible by integration"),
        ),
    ] {
        let next = told(&work, failed(state, text));
        let asked = Need::CheckNeedsYou("PR title".into());
        assert_eq!(need(&next.work), &asked, "{state:?}: {text:?}");
        assert!(!next.work.counts.is_retitled, "the try is still there");
    }
    for text in [
        None,
        Some(" "),
        Some("The title needs a type"),
        Some("input: Pay by card\nsubject may not be empty"),
    ] {
        let facts = failed(CheckState::Failed, text);
        assert_eq!(judge(&work, &facts), Verdict::Retitle, "{text:?}");
    }
}

/// A run that takes too long says nothing, whatever its log quotes.
#[test]
fn a_check_with_another_name_that_ran_out_of_time_is_for_an_agent() {
    let work = checking(queued());
    let check = Check {
        state: CheckState::TimedOut,
        ..of_run("main", 7, 1)
    };
    let facts = quoting(&work, check, "Pay by card");
    assert!(matches!(judge(&work, &facts), Verdict::Fix(_)));
}

/// Two workflows can each have a job "main", and one can have several.
#[test]
fn an_error_belongs_only_to_its_own_check() {
    let work = checking(queued());
    let lint = Check {
        job: Some(2),
        ..of_run("lint", 7, 1)
    };
    let mut facts = quoting(&work, of_run("main", 7, 1), "Pay by card");
    facts.evidence.checks.push(lint);
    assert_eq!(refusing_title(&work, &facts).len(), 1);

    let other = Check {
        workflow_id: Some(2),
        ..of_run("main", 9, 1)
    };
    let code = FirstError::of(&other, "error[E0308]: mismatched types".into());
    let mut facts = quoting(&work, of_run("main", 7, 1), "Pay by card");
    facts.can_retitle = false;
    facts.evidence.checks.push(other);
    facts.errors.push(code);

    let next = told(&work, facts);

    let [Open::Check { run, .. }] = &next.work.open[..] else {
        panic!("one of them has to be fixed: {:?}", next.work.open);
    };
    assert_eq!(*run, Some(9));
    let marks = &next.work.past.last().expect("a round").failures;
    assert_eq!(marks.len(), 1, "the title is no failure of this round");
}
