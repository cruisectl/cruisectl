//! What the state of the pull request leads to.

use jiff::SignedDuration;

use super::support::*;
use crate::domain::checks::tests::{check, required};
use crate::domain::proof::CriterionId;
use crate::domain::work::*;
use crate::domain::{Check, CheckState, Gap, Sha};

fn of_run(run: u64, attempt: u32, state: CheckState) -> Check {
    Check {
        run: Some(run),
        attempt: Some(attempt),
        workflow_id: Some(run),
        ..check(&format!("check {run}"), state)
    }
}

#[test]
fn a_clean_commit_is_clean() {
    let work = checking(queued());
    assert_eq!(judge(&work, &facts(&work)), Verdict::Clean);
}

#[test]
fn one_fix_takes_all_open_points() {
    let work = checking(queued());
    let mut facts = with_checks(
        &work,
        vec![
            check("lint", CheckState::Failed),
            check("test", CheckState::TimedOut),
        ],
    );
    facts.evidence.ai_remarks = vec![remark("r1")];
    facts.findings = Some(vec![FindingId("f1".into())]);

    let open = vec![
        open_check("lint"),
        open_check("test"),
        Open::Remark(remark("r1").id),
        Open::Finding(FindingId("f1".into())),
    ];
    assert_eq!(judge(&work, &facts), Verdict::Fix(open.clone()));
    let next = told(&work, facts);
    assert_eq!(next.work.open, open);
    assert_eq!(next.work.phase, Phase::Doing(Step::Fix));
    assert_eq!(next.work.round, 1);
}

#[test]
fn a_running_check_delays_the_fix() {
    let work = checking(queued());
    let checks = vec![
        check("lint", CheckState::Failed),
        check("test", CheckState::Running),
    ];
    let next = told(&work, with_checks(&work, checks));

    assert_eq!(next.order, None);
    assert_eq!(next.work.phase, Phase::Checking);
    let why = next.work.wait.map(|wait| wait.why);
    assert_eq!(why, Some(Why::ChecksRunning));
}

#[test]
fn a_conflict_does_not_wait_for_checks() {
    let work = checking(queued());
    let mut facts = with_checks(&work, vec![check("test", CheckState::Running)]);
    facts.evidence.conflict = Some(true);

    assert_eq!(does(&told(&work, facts)), Step::MergeMain);
}

#[test]
fn weakened_checks_come_before_everything() {
    let work = checking(queued());
    let mut facts = failing(&work, "lint", "bad");
    facts.evidence.conflict = Some(true);
    facts.weakened = vec![WeakId("a".into())];
    let next = told(&work, facts);

    assert_eq!(
        next.work.hold,
        Some(Hold::Weakened(vec![WeakId("a".into())]))
    );
    let accepted = wish(&next.work, Wish::Accept(vec![WeakId("a".into())])).work;
    assert_eq!((accepted.phase, accepted.hold), (Phase::Checking, None));
}

#[test]
fn facts_about_another_commit_say_nothing() {
    let work = checking(queued());
    let mut facts = failing(&work, "lint", "bad");
    facts.evidence.head = Sha("older".into());

    assert_eq!(judge(&work, &facts), Verdict::Wait(Why::OtherHead));
}

#[test]
fn a_commit_without_our_review_is_never_clean() {
    let work = checking(queued());
    let facts = Facts {
        findings: None,
        ..facts(&work)
    };
    assert_eq!(judge(&work, &facts), Verdict::Wait(Why::OwnReview));
}

#[test]
fn findings_do_not_prove_that_this_commit_was_reviewed() {
    let work = Work {
        reviewed: Some(Sha("older".into())),
        ..checking(queued())
    };
    assert_eq!(judge(&work, &facts(&work)), Verdict::Review);
    let next = told(&work, facts(&work)).work;
    assert_eq!(next.phase, Phase::Doing(Step::Review));
}

/// Starts the run again and shows it cancelled at the next attempt.
fn rerun(work: &Work, attempt: u32) -> Next {
    let facts = with_checks(work, vec![of_run(7, attempt, CheckState::Cancelled)]);
    let next = told(work, facts);
    match next.work.phase {
        Phase::Doing(step @ Step::Rerun { .. }) => {
            assert_eq!(step, Step::Rerun { run: 7, attempt });
            let started = send(&next.work, &finds(&next.work, Found::NotDone));
            assert_eq!(does(&started), step);
            let work = started.work;
            send(&work, &ends(&work, StepEnd::Done(Yield::Nothing)))
        }
        _ => next,
    }
}

#[test]
fn a_cancelled_run_is_started_twice_at_most() {
    let work = checking(queued());
    let once = rerun(&work, 1).work;
    assert_eq!(once.phase, Phase::Checking);
    let twice = rerun(&once, 2).work;
    assert_eq!(twice.reruns.len(), 1);
    assert_eq!(twice.reruns[0].times, 2);

    let asks = rerun(&twice, 3).work;
    assert_eq!(need(&asks), &Need::RerunsUsed { run: 7 });
    assert_eq!(asks.round, 0, "that was no round");

    let more = wish(&asks, Wish::Go).work;
    assert_eq!(rerun(&more, 3).work.reruns[0].times, 1);
}

#[test]
fn a_rerun_that_github_does_not_show_yet_is_not_started_again() {
    let work = checking(queued());
    let once = rerun(&work, 1).work;
    let old = with_checks(&once, vec![of_run(7, 1, CheckState::Cancelled)]);

    assert_eq!(judge(&once, &old), Verdict::Wait(Why::ChecksRunning));
}

#[test]
fn a_cancelled_run_goes_before_the_fix() {
    let work = checking(queued());
    let checks = vec![
        check("lint", CheckState::Failed),
        of_run(7, 1, CheckState::Cancelled),
    ];
    let facts = with_checks(&work, checks);
    assert_eq!(judge(&work, &facts), Verdict::Rerun { run: 7, attempt: 1 });

    let used = Work {
        reruns: vec![Reruns {
            run: 7,
            times: 2,
            attempt: 0,
        }],
        ..work
    };
    assert_eq!(judge(&used, &facts), Verdict::Fix(vec![open_check("lint")]));
}

#[test]
fn a_check_that_no_agent_can_help_with_is_for_the_user() {
    let work = checking(queued());
    let lost = Check {
        run: None,
        ..check("old ci", CheckState::Cancelled)
    };
    let waiting = check("deploy", CheckState::ActionRequired);

    for (check, name) in [(lost, "old ci"), (waiting, "deploy")] {
        let facts = with_checks(&work, vec![check]);
        let need = Need::CheckNeedsYou(name.into());
        assert_eq!(judge(&work, &facts), Verdict::Ask(need));
    }
}

/// Another service has made it, so there is no run on GitHub.
fn elsewhere(url: &str) -> Check {
    Check {
        run: None,
        job: None,
        url: Some(url.into()),
        ..check("sonar", CheckState::Failed)
    }
}

#[test]
fn a_failed_check_that_is_no_run_is_a_question_with_its_page() {
    let work = checking(queued());
    let page = "https://sonar.example/pay/1";
    let long = format!("https://sonar.example/{}", "a".repeat(300));
    let cases = [
        (page, Some(page)),
        ("https://sonar.example/\u{202e}pay/1", Some(page)),
        // Nobody could open these from the question.
        ("javascript:alert(1)", None),
        ("http://sonar.example/1", Some("http://sonar.example/1")),
        ("https://", None),
        // More words could look like ours there.
        ("https://sonar.example/a b", None),
        ("https://sonar.example/1\u{a0}All\u{a0}is\u{a0}fine.", None),
        ("https://sonar.example/1\u{3000}All", None),
        ("https://sonar.example/1\"All", None),
        ("https://sonar.example/1\u{201d}All", None),
        (long.as_str(), None),
    ];
    for (url, page) in cases {
        let need = Need::CheckElsewhere {
            name: "sonar".into(),
            page: page.map(String::from),
            more: Vec::new(),
        };
        let facts = with_checks(&work, vec![elsewhere(url)]);
        assert_eq!(judge(&work, &facts), Verdict::Ask(need), "{url}");
    }
}

/// Whoever goes on or tells the agent what to do has to know about each of them.
#[test]
fn a_question_names_all_failed_checks_that_are_no_runs() {
    let work = checking(queued());
    let named = |name: &str, number| Check {
        name: name.into(),
        ..elsewhere(&format!("https://{name}.example/{number}"))
    };
    let checks = vec![named("sonar", 1), named("vercel", 2), named("e2e", 3)];
    // Two services can have given the same name.
    let checks = [checks, vec![named("sonar", 4), named("e2e", 5)]].concat();
    let need = Need::CheckElsewhere {
        name: "e2e".into(),
        page: Some("https://e2e.example/3".into()),
        more: vec!["sonar".into(), "vercel".into()],
    };
    let asked = judge(&work, &with_checks(&work, checks));
    assert_eq!(asked, Verdict::Ask(need.clone()));
    let points = ["e2e", "sonar", "vercel"].map(|name| Open::Check {
        name: name.into(),
        run: None,
        job: None,
    });
    assert_eq!(Hold::Needs(need).points(), points);
}

/// The user has read about it, and the team has it all the same.
#[test]
fn what_the_question_has_named_is_no_news_once_the_team_has_the_work() {
    let work = checking(queued());
    let facts = with_checks(&work, vec![elsewhere("https://sonar.example/1")]);
    let asked = told(&work, facts.clone()).work;
    assert!(matches!(need(&asked), Need::CheckElsewhere { .. }));
    let points = asked.hold.as_ref().expect("a question").points();
    let known = Told { left: None, points };
    let sent = wish(&asked, Wish::Sent(known)).work;
    assert_eq!(sent.phase, Phase::WithTeam);
    let ready = Facts {
        pr: PrState::Ready,
        ..facts.clone()
    };
    assert_eq!(told(&sent, ready.clone()).work.hold, None);

    // Another one is.
    let vercel = Check {
        name: "vercel".into(),
        ..elsewhere("")
    };
    let mut both = with_checks(&work, vec![elsewhere(""), vercel]);
    both.pr = PrState::Ready;
    let news = told(&sent, both).work;
    assert!(matches!(need(&news), Need::NotCleanWithTeam(_)));

    // The way out if the check can't pass.
    let known = told(&asked, ready.clone()).work;
    assert_eq!(known.hold, asked.hold);
    let gone_on = wish(&known, Wish::Go).work;
    let news = told(&gone_on, ready.clone()).work;
    assert!(matches!(need(&news), Need::NotCleanWithTeam(_)));
    let left = told(&wish(&news, Wish::Go).work, ready).work;
    assert_eq!((left.phase, left.hold), (Phase::WithTeam, None));
}

/// The agent gets their logs, and only GitHub's own address would be there.
#[test]
fn a_check_of_github_has_no_page_of_another_service() {
    let check = Check {
        run: Some(7),
        ..elsewhere("https://github.com/shop/pay/actions/runs/7")
    };
    assert_eq!(page_of(&check), None);
}

/// An agent starts anyway, and after its fix all checks begin anew.
#[test]
fn a_check_of_another_service_goes_along_with_other_points() {
    let work = checking(queued());
    let checks = vec![check("lint", CheckState::Failed), elsewhere("")];
    let sonar = Open::Check {
        name: "sonar".into(),
        run: None,
        job: None,
    };
    let facts = with_checks(&work, checks);
    let both = vec![open_check("lint"), sonar.clone()];
    assert_eq!(judge(&work, &facts), Verdict::Fix(both));

    // The user has said what to do about it.
    let wish = Open::Wish {
        id: OrderId(1),
        text: "Rename it".into(),
    };
    let told = Work {
        open: vec![wish.clone()],
        ..work.clone()
    };
    let facts = with_checks(&work, vec![elsewhere("")]);
    assert_eq!(judge(&told, &facts), Verdict::Fix(vec![wish, sonar]));
}

/// A cancelled run can be started again without an agent, and what two agents can't agree on
/// can lead to a fix.
#[test]
fn a_check_of_another_service_comes_after_what_can_go_on() {
    let work = checking(queued());
    let cancelled = of_run(7, 1, CheckState::Cancelled);
    let facts = with_checks(&work, vec![cancelled, elsewhere("")]);
    let again = Verdict::Rerun { run: 7, attempt: 1 };
    assert_eq!(judge(&work, &facts), again);

    let mut facts = with_checks(&work, vec![elsewhere("")]);
    facts.disputes = vec![Open::Remark(remark("r1").id)];
    let disputed = Need::Disputed(facts.disputes.clone());
    assert_eq!(judge(&work, &facts), Verdict::Ask(disputed));
}

/// Copilot would read a commit that hardly stays, which costs money.
#[test]
fn a_check_of_another_service_comes_before_a_review_by_copilot() {
    let work = Work {
        copilot: Copilot::wanted(Some(&checking(queued()).pushed.expect("a commit"))),
        ..checking(queued())
    };
    let clean = facts(&work);
    assert_eq!(judge(&work, &clean), Verdict::AskCopilot);
    let facts = with_checks(&work, vec![elsewhere("")]);
    let asked = judge(&work, &facts);
    assert!(
        matches!(asked, Verdict::Ask(Need::CheckElsewhere { .. })),
        "{asked:?}"
    );
}

#[test]
fn doubts_that_only_a_person_can_clear_are_a_question() {
    let work = checking(queued());
    let mut facts = facts(&work);
    facts.evidence.gaps = vec![Gap::ChecksNotReadable];

    let need = Need::Unproven(vec![Gap::ChecksNotReadable]);
    assert_eq!(judge(&work, &facts), Verdict::Ask(need));
}

#[test]
fn ci_that_does_not_start_is_no_failure() {
    let work = checking(queued());
    let mut facts = facts(&work);
    facts.evidence.checks = Vec::new();
    assert_eq!(judge(&work, &facts), Verdict::Wait(Why::ChecksStarting));

    facts.since_push = SignedDuration::from_mins(10);
    assert_eq!(judge(&work, &facts), Verdict::Wait(Why::ChecksDown));

    let broken = with_checks(&work, vec![check("ci", CheckState::StartupFailure)]);
    assert_eq!(judge(&work, &broken), Verdict::Wait(Why::ChecksDown));
}

fn without_checks(work: &Work, since_push: i64) -> Facts {
    let mut facts = facts(work);
    facts.evidence.checks = Vec::new();
    facts.since_push = SignedDuration::from_mins(since_push);
    facts
}

/// Its next commit, with a finding of the reviewer fixed.
fn fixes_a_finding(work: &Work, facts: Facts) -> Work {
    let findings = Some(vec![FindingId("f".into())]);
    let next = told(work, Facts { findings, ..facts }).work;
    assert_eq!(next.phase, Phase::Doing(Step::Fix));
    let next = checking(next);
    assert_ne!(next.pushed, work.pushed);
    next
}

/// Else each round would wait for checks that can't come.
#[test]
fn a_repo_that_starts_no_checks_makes_only_the_first_round_wait() {
    let work = checking(queued());
    let early = told(&work, without_checks(&work, 9)).work;
    let why = |work: &Work| work.wait.map(|wait| wait.why);
    assert_eq!(why(&early), Some(Why::ChecksStarting));
    assert_eq!(early.unchecked, None);
    // GitHub may only be slow once.
    let late = told(&early, without_checks(&early, 10)).work;
    assert_eq!(why(&late), Some(Why::ChecksDown));

    let second = fixes_a_finding(&early, without_checks(&early, 10));

    let facts = without_checks(&second, 1);
    let unreviewed = Work {
        reviewed: None,
        ..second.clone()
    };
    assert_eq!(judge(&unreviewed, &facts), Verdict::Review);
    // Nothing has checked it, so the user is asked at once.
    let need = Need::Unproven(vec![Gap::NoCheckRan]);
    assert_eq!(judge(&second, &facts), Verdict::Ask(need.clone()));
    // A long review ends when the checks of this commit had their time too.
    for minutes in [9, 10, 30] {
        let next = told(&second, without_checks(&second, minutes)).work;
        assert_eq!(next.hold, Some(Hold::Needs(need.clone())), "{minutes}");
    }
}

#[test]
fn checks_that_can_still_come_are_waited_for() {
    let work = checking(queued());
    let waits = Verdict::Wait(Why::ChecksStarting);
    // It only waited for the reviewer, and nobody looked for a check for long enough.
    let quick = fixes_a_finding(&work, facts(&work));
    assert_eq!(judge(&quick, &without_checks(&quick, 1)), waits);

    let none = without_checks(&work, 10);
    let second = fixes_a_finding(&work, none.clone());
    // Somebody has switched them on.
    let running = with_checks(&second, vec![check("ci", CheckState::Running)]);
    let work = told(&second, running).work;
    assert_eq!(work.unchecked, None);
    let mut others = facts(&second);
    others.evidence.required = vec![required("lint")];
    others.since_push = SignedDuration::from_mins(1);
    assert_eq!(judge(&second, &others), waits);
    // Or GitHub doesn't say what there is.
    let mut unread = without_checks(&second, 1);
    unread.evidence.runs = None;
    assert_eq!(judge(&second, &unread), Verdict::Wait(Why::Unreachable));

    let work = checking(queued());
    let mut unread = without_checks(&work, 10);
    unread.evidence.gaps = vec![Gap::ChecksNotReadable];
    assert_eq!(told(&work, unread).work.unchecked, None);
    // One of the runs can wait for a yes.
    let mut unread = without_checks(&work, 10);
    unread.evidence.runs = None;
    assert_eq!(told(&work, unread).work.unchecked, None);
}

/// GitHub did answer in both cases, so nobody has to look at the connection.
#[test]
fn what_github_does_not_know_yet_is_no_outage() {
    let work = checking(queued());
    let mut facts = facts(&work);
    // It changed a moment ago, and what passed can't be all.
    facts.evidence.gaps = vec![Gap::JustChanged];
    assert_eq!(judge(&work, &facts), Verdict::Wait(Why::ChecksStarting));

    facts.evidence.gaps = Vec::new();
    facts.evidence.conflict = None;
    assert_eq!(judge(&work, &facts), Verdict::Wait(Why::Conflicts));

    facts.evidence.gaps = vec![Gap::SourceFailed("checks".into())];
    assert_eq!(judge(&work, &facts), Verdict::Wait(Why::Unreachable));
}

#[test]
fn an_outage_is_told_although_more_checks_can_still_start() {
    let work = checking(queued());
    let mut facts = facts(&work);
    let outage = Gap::SourceFailed("the rules of main".into());
    facts.evidence.gaps = vec![Gap::JustChanged, outage];
    assert_eq!(judge(&work, &facts), Verdict::Wait(Why::Unreachable));
}

#[test]
fn a_real_failure_does_not_wait_for_ci_that_does_not_start() {
    let work = checking(queued());
    let checks = vec![
        check("ci", CheckState::StartupFailure),
        check("lint", CheckState::Failed),
    ];
    let facts = with_checks(&work, checks);
    assert_eq!(judge(&work, &facts), Verdict::Fix(vec![open_check("lint")]));
}

#[test]
fn a_wish_of_the_user_is_never_forgotten() {
    let work = checking(queued());
    let wished = Work {
        open: vec![order(1, "Use the old form"), open_check("lint")],
        ..work
    };

    let verdict = judge(&wished, &facts(&wished));
    assert_eq!(verdict, Verdict::Fix(vec![order(1, "Use the old form")]));
}

#[test]
fn a_clean_pr_that_stops_being_clean_is_fixed() {
    let work = checking(queued());
    let described = until_clean(&work);
    assert_eq!(described.phase, Phase::Clean);
    let same = told(&described, facts(&described));
    assert_eq!(same, Next::rest(described.clone()));

    let next = told(&described, failing(&described, "lint", "bad"));
    assert_eq!(next.work.phase, Phase::Doing(Step::Fix));
}

/// The text of the pull request has a line for each of them.
#[test]
fn a_changed_criterion_is_told_in_the_pull_request() {
    let with = |work: &Work, criteria: Option<&[&str]>| Facts {
        criteria: criteria.map(ids),
        ..facts(work)
    };
    // Whoever writes the text says at the end what it is about.
    let written = |work: Work, about: Option<&[&str]>| Work {
        described_criteria: about.map(ids),
        ..checking(work)
    };
    let work = checking(queued());
    let next = told(&work, with(&work, Some(&["Visa works"])));
    assert_eq!(next.work.phase, Phase::Doing(Step::Describe));
    assert_eq!(next.work.described_criteria, None);
    let described = written(next.work, Some(&["Visa works"]));
    for same in [Some(&["Visa works"][..]), Some(&[" Visa\nworks "]), None] {
        let next = told(&described, with(&described, same));
        assert_eq!(next.work.phase, Phase::Clean, "{same:?}");
        assert_eq!(next.order, None);
        // While the board can't be read, nobody forgets what the text says.
        let next = told(&next.work, with(&described, Some(&["Visa works"])));
        assert_eq!(next.work.phase, Phase::Clean, "after {same:?}");
    }

    for others in [&["Yen work"][..], &["Visa works", "Yen work"], &[]] {
        let next = told(&described, with(&described, Some(others)));
        assert_eq!(next.work.phase, Phase::Doing(Step::Describe), "{others:?}");
        let again = written(next.work, Some(others));
        let next = told(&again, with(&again, Some(others)));
        assert_eq!(next.work.phase, Phase::Clean, "{others:?}");
    }

    // Nobody could read the story for the text.
    let without = Work {
        described_criteria: None,
        ..described
    };
    let next = told(&without, with(&without, None));
    assert_eq!(next.work.phase, Phase::Clean);
    let next = told(&next.work, with(&without, Some(&["Visa works"])));
    assert_eq!(next.work.phase, Phase::Doing(Step::Describe));
}

fn ids(criteria: &[&str]) -> Vec<CriterionId> {
    criteria.iter().map(|text| CriterionId::of(text)).collect()
}

/// Whoever reads the text then has the pull request already.
#[test]
fn a_criterion_that_changes_later_leaves_the_text_of_the_team_alone() {
    let work = until_clean(&checking(queued()));
    let with_team = Facts {
        criteria: Some(vec![CriterionId::of("Yen work")]),
        pr: PrState::Ready,
        ..facts(&work)
    };
    let next = told(&work, with_team.clone());
    assert_eq!((next.work.phase, next.order), (Phase::WithTeam, None));
    let next = told(&next.work, with_team);
    assert_eq!((next.work.phase, next.order), (Phase::WithTeam, None));
}

pub fn until_clean(work: &Work) -> Work {
    let work = told(work, facts(work)).work;
    assert_eq!(work.phase, Phase::Doing(Step::Describe));
    let work = checking(work);
    told(&work, facts(&work)).work
}

#[test]
fn a_merge_ends_the_work() {
    let work = until_clean(&checking(queued()));
    let sent = wish(&work, Wish::Sent(Told::default())).work;
    assert_eq!(sent.phase, Phase::WithTeam);
    let is = |pr| Facts { pr, ..facts(&work) };

    assert_eq!(told(&sent, is(PrState::Merged)).work.phase, Phase::Merged);
    assert_eq!(told(&sent, is(PrState::Closed)).work.phase, Phase::Dropped);
    let closed = told(&work, is(PrState::Closed)).work;
    assert!(matches!(need(&closed), Need::PrClosed(_)), "nobody has it");
}

#[test]
fn a_merge_while_a_step_runs_stops_it() {
    let work = told(&checking(queued()), facts(&checking(queued()))).work;
    let merged = Facts {
        pr: PrState::Merged,
        ..facts(&work)
    };
    let next = told(&work, merged);

    assert_eq!(next.work.phase, Phase::Merged);
    assert_eq!(next.order, Some(Order::Stop));
}

#[test]
fn after_three_rounds_a_failure_is_a_question() {
    let work = Work {
        round: 3,
        ..checking(queued())
    };
    let need = Need::RoundsUsed(vec![open_check("lint")]);
    let facts = failing(&work, "lint", "bad");
    assert_eq!(judge(&work, &facts), Verdict::Ask(need));
}
