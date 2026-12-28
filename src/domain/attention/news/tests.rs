use crate::domain::checks::tests::check;
use crate::domain::fixtures::*;
use crate::domain::work::{Hold, Phase, WorkView};
use crate::domain::{
    AiReview, Caller, Cause, CheckState, Cleanliness, Gap, Pr, PrState, Reason, RemarkHead, Repo,
    Review, Run, RunState, SessionState, Sha, Snapshot, StoryKey, Verdict, calls, still_calls,
};

fn with_pr(pr: Pr) -> Snapshot {
    Snapshot {
        prs: vec![pr],
        ..snapshot()
    }
}

/// An open pull request of Alex for a story.
fn mine() -> Pr {
    Pr {
        story: Some(key("PAY-1")),
        head: Sha("c0".into()),
        ..pr(88)
    }
}

/// The messages with the second of what they are about.
fn told(s: &Snapshot) -> Vec<(String, i64)> {
    let all = calls(s).all.into_iter();
    all.map(|call| (call.to_string(), call.since.as_second()))
        .collect()
}

/// The pipelines that failed: whose they are, what fails, and for which commit since when.
fn failed(s: &Snapshot) -> Vec<(String, String, String, Option<i64>)> {
    let all = calls(s).pipelines.into_iter();
    let failed = all.filter(|pipeline| pipeline.failed.is_some());
    let failed = failed.map(|x| {
        let since = x
            .failed
            .and_then(|failed| failed.since)
            .map(jiff::Timestamp::as_second);
        (x.about, x.what, x.commit.0, since)
    });
    failed.collect()
}

fn fails(
    about: &str,
    what: &str,
    commit: &str,
    second: i64,
) -> (String, String, String, Option<i64>) {
    (about.into(), what.into(), commit.into(), Some(second))
}

fn one(text: &str, second: i64) -> Vec<(String, i64)> {
    vec![(text.into(), second)]
}

fn given(verdict: Verdict, second: i64) -> Review {
    Review {
        verdict,
        ..review(jonas(), second)
    }
}

fn of_ai(verdict: Verdict) -> Review {
    let ai = AiReview {
        effort: None,
        first_line: "Secret".into(),
    };
    Review {
        ai: Some(ai),
        ..given(verdict, 5)
    }
}

#[test]
fn a_review_that_the_user_has_to_give_calls() {
    let of_jonas = |reviewers| Pr {
        author: jonas(),
        updated: at(9),
        reviewers,
        ..mine()
    };
    let wanted = "PAY-1: your review is wanted";
    let known = with_pr(of_jonas(vec![review(alex(), 5)]));
    assert_eq!(told(&known), one(wanted, 5));

    // Without its time, nobody knows whether it is news.
    let unknown = Review {
        asked: None,
        ..review(alex(), 5)
    };
    assert!(told(&with_pr(of_jonas(vec![unknown]))).is_empty());

    let team = Review {
        is_team: true,
        ..review(alex(), 5)
    };
    let done = Review {
        verdict: Verdict::Approved,
        ..review(alex(), 5)
    };
    for other in [team, done, review(jonas(), 5)] {
        let s = with_pr(of_jonas(vec![other]));
        assert!(told(&s).is_empty(), "{s:?}");
    }
    let closed = Pr {
        state: PrState::Closed(at(8)),
        ..of_jonas(vec![review(alex(), 5)])
    };
    assert!(told(&with_pr(closed)).is_empty());
}

#[test]
fn what_a_colleague_says_to_a_pull_request_calls_its_author() {
    let with = |reviewers| Pr {
        reviewers,
        ..mine()
    };
    let changes = "PAY-1: a colleague wants changes";
    let approved = "PAY-1: your pull request was approved";
    let cases = [
        (vec![given(Verdict::ChangesRequested, 5)], one(changes, 5)),
        (vec![given(Verdict::Approved, 5)], one(approved, 5)),
        (
            vec![given(Verdict::Approved, 5), given(Verdict::Approved, 7)],
            one(approved, 7),
        ),
        // Somebody still has to answer.
        (
            vec![given(Verdict::Approved, 5), review(jonas(), 6)],
            vec![],
        ),
        (vec![given(Verdict::Commented, 5)], vec![]),
        (vec![given(Verdict::Dismissed, 5)], vec![]),
        (vec![of_ai(Verdict::ChangesRequested)], vec![]),
        (vec![of_ai(Verdict::Approved)], vec![]),
    ];
    for (reviewers, expected) in cases {
        let of_others = Pr {
            author: jonas(),
            ..with(reviewers.clone())
        };
        assert_eq!(told(&with_pr(with(reviewers.clone()))), expected);
        assert!(told(&with_pr(of_others)).is_empty(), "{reviewers:?}");
    }
}

#[test]
fn the_newest_open_comment_of_a_colleague_calls() {
    let with = |remarks| Pr {
        remarks: Some(remarks),
        ..mine()
    };
    let commented = |second| one("PAY-1: a colleague commented", second);
    let both = vec![remark(jonas(), 7), remark(jonas(), 5)];
    assert_eq!(told(&with_pr(with(both.clone()))), commented(7));

    let settled = RemarkHead {
        open: false,
        ..remark(jonas(), 5)
    };
    let of_ai = RemarkHead {
        from_ai: true,
        ..remark(jonas(), 5)
    };
    let of_bot = RemarkHead {
        is_bot: true,
        ..remark(jonas(), 5)
    };
    for other in [settled, of_ai, of_bot, remark(alex(), 5)] {
        let s = with_pr(with(vec![other]));
        assert!(told(&s).is_empty(), "{s:?}");
    }
    let of_others = Pr {
        author: jonas(),
        ..with(both)
    };
    assert!(told(&with_pr(of_others)).is_empty());
}

/// One person sent both with one press of a key.
#[test]
fn the_comments_of_a_review_are_no_call_of_their_own() {
    let with = |second| {
        with_pr(Pr {
            reviewers: vec![given(Verdict::ChangesRequested, 7)],
            remarks: Some(vec![remark(jonas(), 5), remark(jonas(), second)]),
            ..mine()
        })
    };
    assert_eq!(told(&with(7)), one("PAY-1: a colleague wants changes", 7));
    // GitHub publishes them one after another.
    assert_eq!(told(&with(9)).len(), 1);
    assert_eq!(told(&with(60)).len(), 2);
}

#[test]
fn a_call_is_over_when_its_reason_is_gone() {
    let pr = |remarks| Pr {
        reviewers: vec![given(Verdict::ChangesRequested, 7)],
        remarks: Some(remarks),
        ..mine()
    };
    let cause = |why| Cause {
        from: Caller::Pr(mine().id),
        why,
    };
    // The window doesn't hear that it was sent long after the review.
    let commented = with_pr(pr(vec![remark(jonas(), 5)]));
    let still = still_calls(&commented);
    assert!(still(Some(&cause(Reason::Changes))));
    assert!(still(Some(&cause(Reason::Comment))));
    assert!(still(None));
    assert!(!still(Some(&cause(Reason::Pipeline))));
    assert!(!still(Some(&cause(Reason::Approved))));

    let still_after = |s: &Snapshot, why| still_calls(s)(Some(&cause(why)));
    let answered = with_pr(pr(Vec::new()));
    assert!(!still_after(&answered, Reason::Comment));
    assert!(still_after(&answered, Reason::Changes));

    let nothing = with_pr(mine());
    assert!(!still_after(&nothing, Reason::Changes));
    assert!(!still_calls(&nothing)(None));

    let red = Snapshot {
        runs: vec![on_pr(1, RunState::Failed, 5)],
        ..nothing
    };
    assert!(still_after(&red, Reason::Pipeline));
    assert!(still_calls(&red)(None));
}

/// They were written before somebody else said yes, and nobody could see them then.
#[test]
fn comments_that_are_sent_later_call_when_they_are_sent() {
    let written = |second, sent: Option<i64>| RemarkHead {
        sent: sent.map(at),
        ..remark(jonas(), second)
    };
    let with = |remarks| {
        with_pr(Pr {
            reviewers: vec![
                Review {
                    person: lena(),
                    ..given(Verdict::Approved, 1100)
                },
                given(Verdict::Commented, 1200),
            ],
            remarks: Some(remarks),
            ..mine()
        })
    };
    let comment = |second| ("PAY-1: a colleague commented".to_string(), second);
    let sent = with(vec![written(1050, Some(1200)), written(1090, Some(1200))]);
    assert!(told(&sent).contains(&comment(1200)));
    let unknown = with(vec![written(1050, None)]);
    assert!(told(&unknown).contains(&comment(1050)));
}

fn on_pr(id: u64, state: RunState, second: i64) -> Run {
    Run {
        pr: Some(pr_id(88)),
        branch: "feat/card-88".into(),
        series: id.to_string(),
        at: at(second),
        ..run(id, state)
    }
}

#[test]
fn all_that_runs_for_the_newest_commit_of_an_own_pull_request_is_one_pipeline() {
    let with = |runs| Snapshot {
        runs,
        ..with_pr(mine())
    };
    let two = with(vec![
        on_pr(1, RunState::Failed, 5),
        on_pr(2, RunState::TimedOut, 6),
    ]);
    assert_eq!(failed(&two), [fails("PAY-1", "c0", "c0", 6)]);
    for state in [RunState::Passed, RunState::Running, RunState::Cancelled] {
        let s = with(vec![on_pr(1, state, 5)]);
        assert_eq!(calls(&s).pipelines.len(), 1);
        assert!(failed(&s).is_empty());
    }
    let mut replaced = with(vec![
        on_pr(1, RunState::Failed, 5),
        on_pr(2, RunState::Passed, 6),
    ]);
    replaced.runs[1].series = "1".into();
    assert!(failed(&replaced).is_empty());

    // Of an older commit. The next one runs, and nobody knows how it ends.
    let mut pushed = two.clone();
    pushed.prs[0].head = Sha("c1".into());
    assert!(calls(&pushed).pipelines.is_empty());

    let mut of_others = two;
    of_others.prs[0].author = jonas();
    assert!(calls(&of_others).pipelines.is_empty());

    // Another service than GitHub Actions has no runs.
    let elsewhere = with_pr(Pr {
        checks: vec![check("build", CheckState::Failed)],
        ..mine()
    });
    assert_eq!(failed(&elsewhere), [fails("PAY-1", "c0", "c0", 1)]);
}

#[test]
fn each_workflow_on_the_default_branch_is_a_pipeline() {
    let on = |branch: &str, state| Snapshot {
        runs: vec![Run {
            branch: branch.into(),
            at: at(5),
            ..run(1, state)
        }],
        ..snapshot()
    };
    let red = [fails("pay", "1", "c0", 5)];
    assert_eq!(failed(&on("main", RunState::Failed)), red);
    for state in [RunState::Passed, RunState::WaitingForApproval] {
        assert_eq!(calls(&on("main", state)).pipelines.len(), 1);
        assert!(failed(&on("main", state)).is_empty());
    }
    assert!(
        calls(&on("feat/other", RunState::Failed))
            .pipelines
            .is_empty()
    );

    let then = |state| {
        let mut s = on("main", RunState::Failed);
        s.runs.insert(
            0,
            Run {
                at: at(6),
                head: Sha("c1".into()),
                ..run(2, state)
            },
        );
        s
    };
    assert!(failed(&then(RunState::Passed)).is_empty());
    // It is red until the next one has ended.
    assert_eq!(failed(&then(RunState::Running)), red);
    assert_eq!(
        failed(&then(RunState::Failed)),
        [fails("pay", "1", "c1", 6)]
    );

    let mut two = then(RunState::Failed);
    two.runs[0].series = "2".into();
    assert_eq!(
        failed(&two),
        [fails("pay", "2", "c1", 6), fails("pay", "1", "c0", 5)]
    );

    let trunk = Repo {
        default_branch: Some("trunk".into()),
        ..crate::domain::samples::repo()
    };
    let mut other = on("trunk", RunState::Failed);
    other.repos = vec![trunk];
    assert_eq!(failed(&other), red);
}

#[test]
fn what_an_agent_takes_care_of_does_not_call() {
    let s = Snapshot {
        runs: vec![on_pr(1, RunState::Failed, 5)],
        ..with_pr(Pr {
            reviewers: vec![given(Verdict::ChangesRequested, 5)],
            remarks: Some(vec![remark(jonas(), 60)]),
            ..mine()
        })
    };
    let is_told = |s: &Snapshot, what: &str| told(s).iter().any(|(text, _)| text.contains(what));
    let about_pr = |s: &Snapshot| {
        let has_failed = !failed(s).is_empty();
        let [changes, comment] = ["wants changes", "commented"].map(|what| is_told(s, what));
        [changes, has_failed, comment]
    };
    assert_eq!(about_pr(&s), [true; 3]);

    let working = Snapshot {
        sessions: vec![session("PAY-1", SessionState::Working, 5)],
        ..s.clone()
    };
    // Whoever writes a comment may want an answer of the user.
    assert_eq!(about_pr(&working), [false, false, true]);

    let with_work = |phase, hold| Snapshot {
        works: Some(vec![WorkView {
            hold,
            ..work("PAY-1", phase, 5)
        }]),
        ..s.clone()
    };
    let agent = [false, false, true];
    assert_eq!(about_pr(&with_work(Phase::Checking, None)), agent);
    // It calls itself, and it stands still until the user has answered.
    let asks = with_work(Phase::Checking, Some(Hold::AskPush));
    assert_eq!(about_pr(&asks), agent);
    assert!(is_told(&asks, "asks you"));
    let user = [true; 3];
    for hold in [Hold::Paused, Hold::TakenOver] {
        assert_eq!(about_pr(&with_work(Phase::Checking, Some(hold))), user);
    }
    assert_eq!(about_pr(&with_work(Phase::WithTeam, None)), user);
}

#[test]
fn a_pull_request_without_a_story_has_the_name_of_its_repo() {
    let mut s = with_pr(Pr {
        remarks: Some(vec![remark(jonas(), 5)]),
        ..pr(88)
    });
    assert_eq!(told(&s), one("pay#88: a colleague commented", 5));
    s.prs[0].story = Some(StoryKey("PAY-1\u{202e}\u{1b}[31m".into()));
    s.prs[0].author = alex();
    let text = told(&s).remove(0).0;
    assert!(
        !text.contains(|c: char| c.is_control() || c == '\u{202e}'),
        "{text:?}"
    );
}

#[test]
fn no_word_of_others_is_in_a_message() {
    let secret = || "Secret".to_string();
    let mut person = jonas();
    person.name = secret();
    let mut s = with_pr(Pr {
        title: secret(),
        branch: secret(),
        reviewers: vec![Review {
            person: person.clone(),
            ..given(Verdict::ChangesRequested, 5)
        }],
        remarks: Some(vec![remark(person, 60)]),
        ..mine()
    });
    s.runs = vec![on_pr(1, RunState::Failed, 5), run(2, RunState::Failed)];
    for run in &mut s.runs {
        run.workflow = secret();
    }
    let mut all: Vec<String> = told(&s).into_iter().map(|(text, _)| text).collect();
    all.extend(calls(&s).pipelines.into_iter().map(|x| x.about));
    assert_eq!(all.len(), 4, "{all:?}");
    assert!(!format!("{all:?}").contains("Secret"), "{all:?}");
}

#[test]
fn a_pipeline_whose_checks_were_not_read_is_not_fine() {
    let with = |state, gap| Snapshot {
        runs: vec![on_pr(1, state, 5)],
        ..with_pr(Pr {
            clean: Cleanliness::Unknown(vec![gap]),
            ..mine()
        })
    };
    let failed = |what: &str| Gap::SourceFailed(what.into());
    let more = |what: &str| Gap::MoreThanWeRead(what.into());
    for gap in [
        Gap::ChecksNotReadable,
        failed("the checks"),
        failed("all of the pull request"),
        more("checks"),
    ] {
        let known = |state| calls(&with(state, gap.clone())).pipelines.len();
        assert_eq!(known(RunState::Passed), 0, "{gap:?}");
        assert_eq!(known(RunState::Failed), 1, "{gap:?}");
    }
    // They can stay for good and say nothing about the checks.
    for gap in [failed("the name of a team"), more("comments")] {
        let s = with(RunState::Passed, gap);
        assert_eq!(calls(&s).pipelines.len(), 1, "{s:?}");
    }
}
