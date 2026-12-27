use super::*;
use crate::domain::fixtures::{
    alex, at, jonas, key, pr, pr_id, remark, review, run, session, snapshot, work,
};
use crate::domain::work::Phase;
use crate::domain::work::WorkView;
use crate::domain::{Limit, Pr, Run, RunState, SessionState, Verdict};

/// The second in which the engine started.
const BEGIN: i64 = 1000;

fn with(states: &[(&str, SessionState, i64)]) -> Snapshot {
    let sessions = states.iter().zip(1..);
    let sessions = sessions.map(|((story, state, since), id)| crate::domain::Session {
        id: uuid::Uuid::from_u128(id),
        ..session(story, state.clone(), *since)
    });
    Snapshot {
        sessions: sessions.collect(),
        ..snapshot()
    }
}

fn clean() -> Vec<WorkView> {
    vec![work("PAY-9", Phase::Clean, 5)]
}

/// What is told after all of these, one second apart, with a long pause at the end.
fn told(all: &[Snapshot]) -> Vec<String> {
    let start = Instant::now();
    let mut calls = Calls::new(&all[0], at(BEGIN));
    let mut told = Vec::new();
    let mut now = start;
    for s in &all[1..] {
        now += Duration::from_secs(1);
        told.extend(texts(&mut calls, now));
        calls.look(s, now);
    }
    if let Some(next) = calls.next() {
        let before = next.checked_sub(Duration::from_millis(1)).expect("a time");
        assert!(texts(&mut calls, before).is_empty());
        told.extend(texts(&mut calls, next + SETTLES));
    }
    assert_eq!(calls.next(), None);
    told
}

/// All that is due, for a user who sees none of it.
fn texts(calls: &mut Calls, now: Instant) -> Vec<String> {
    std::iter::from_fn(|| calls.take(now, |_| false)).collect()
}

use SessionState::{Finished, Stalled, Working};

#[test]
fn each_need_is_told_once() {
    let works = with(&[("PAY-1", Working, 1)]);
    let stalled = |since| with(&[("PAY-1", Stalled, since)]);
    let once = ["PAY-1: claude has stalled"];
    assert_eq!(told(&[works.clone(), stalled(2)]), once);
    let long = vec![stalled(2); 9];
    assert_eq!(
        told(&[std::slice::from_ref(&works), &long[..]].concat()),
        once
    );
    assert_eq!(
        told(&[&[works], &long[..], &vec![stalled(3); 9]].concat()),
        [once, once].concat()
    );
}

#[test]
fn what_only_lasts_for_a_moment_is_not_told() {
    let works = |since| with(&[("PAY-1", Working, since)]);
    let stalled = with(&[("PAY-1", Stalled, 2)]);
    assert!(told(&[works(1), stalled, works(3)]).is_empty());
}

#[test]
fn what_was_so_before_is_no_news() {
    let mut stalled = with(&[("PAY-1", Stalled, 1)]);
    stalled.works = None;
    let mut read = stalled.clone();
    assert!(told(&[stalled.clone(), stalled.clone()]).is_empty());
    // The works are read some time after the start.
    read.works = Some(clean());
    assert!(told(&[stalled.clone(), read.clone()]).is_empty());
    let mut new = stalled.clone();
    new.works = Some(Vec::new());
    assert_eq!(told(&[new, read]), ["PAY-9: claude has finished"]);

    let mut other = with(&[("SHOP-1", Finished, 1)]);
    other.account = Some(JiraAccount {
        site: "other.example".into(),
        email: "sam@other.example".into(),
        board: 1,
    });
    other.sessions[0].account = other.account.clone();
    assert_eq!(calls(&other).all.len(), 1);
    assert!(told(&[stalled, other]).is_empty());
}

#[test]
fn many_at_once_are_one_message() {
    let states = |state: SessionState| {
        let stories = ["PAY-1", "PAY-2", "PAY-3", "PAY-4"];
        stories.map(|story| (story, state.clone(), 1))
    };
    let (work, stalled) = (states(Working), states(Stalled));
    assert_eq!(told(&[with(&work), with(&stalled)]), ["4 agents need you"]);
    assert_eq!(told(&[with(&work[1..]), with(&stalled[1..])]).len(), 3);
}

#[test]
fn a_limit_is_only_told_if_the_agent_does_not_go_on_by_itself() {
    let limited = |goes_on, since| {
        let limit = Limit {
            text: "It resets at 3 pm.".into(),
            goes_on,
        };
        with(&[("PAY-1", SessionState::Limited(limit), since)])
    };
    let works = with(&[("PAY-1", Working, 1)]);
    assert!(told(&[works.clone(), limited(true, 2)]).is_empty());
    let once = ["PAY-1: claude stopped at its usage limit"];
    assert_eq!(told(&[works, limited(true, 2), limited(false, 3)]), once);
}

/// The desktop can take its time for the message before.
#[test]
fn what_is_over_before_it_could_be_told_is_not_told() {
    let (works, stalled) = (
        with(&[("PAY-1", Working, 1)]),
        with(&[("PAY-1", Stalled, 2)]),
    );
    let start = Instant::now();
    let mut calls = Calls::new(&works, at(BEGIN));
    calls.look(&stalled, start);
    let later = start + 2 * SETTLES;
    assert!(calls.next().expect("a need") < later);

    calls.look(&with(&[("PAY-1", Working, 3)]), later);

    assert!(texts(&mut calls, later).is_empty());
}

#[test]
fn what_the_user_sees_is_not_told_later_either() {
    let (one, two) = (("PAY-1", Stalled, 2), ("PAY-2", Stalled, 2));
    let start = Instant::now();
    let mut calls = Calls::new(&with(&[]), at(BEGIN));
    calls.look(&with(&[one, two]), start);
    let sees = |call: &Call| call.about == "PAY-1";

    let later = start + SETTLES;
    let text = calls.take(later, sees);

    assert_eq!(text.as_deref(), Some("PAY-2: claude has stalled"));
    assert_eq!(calls.next(), None);
}

#[test]
fn an_agent_that_changes_its_mind_all_the_time_is_told_now_and_then() {
    let mut all = vec![with(&[("PAY-1", Working, 0)])];
    for turn in 0..600 {
        let second = turn * 6 + 1;
        all.extend(vec![with(&[("PAY-1", Stalled, second)]); 3]);
        all.extend(vec![with(&[("PAY-1", Working, second + 3)]); 3]);
    }

    let told = told(&all).len();

    assert!((20..=30).contains(&told), "{told} in an hour");
}

#[test]
fn another_reason_or_agent_does_not_wait_for_the_pause() {
    let start = Instant::now();
    let mut calls = Calls::new(&with(&[]), at(BEGIN));
    calls.look(&with(&[("PAY-1", Stalled, 1)]), start);
    assert_eq!(texts(&mut calls, start + SETTLES).len(), 1);

    let now = start + 2 * SETTLES;
    calls.look(&with(&[("PAY-1", Finished, 2), ("PAY-2", Stalled, 2)]), now);

    assert_eq!(texts(&mut calls, now + SETTLES).len(), 2);
}

/// Commented by a colleague at these seconds.
fn commented(seconds: &[i64]) -> Snapshot {
    let remarks = seconds.iter().map(|second| remark(jonas(), *second));
    with_pr(Pr {
        remarks: Some(remarks.collect()),
        ..mine()
    })
}

fn mine() -> Pr {
    Pr {
        story: Some(key("PAY-1")),
        ..pr(88)
    }
}

fn with_pr(pr: Pr) -> Snapshot {
    Snapshot {
        prs: vec![pr],
        ..snapshot()
    }
}

const COMMENTED: &str = "PAY-1: a colleague commented";

#[test]
fn a_comment_is_told_once_and_the_next_one_too() {
    let (none, first, second) = (commented(&[]), commented(&[1001]), commented(&[1001, 1002]));
    let long = |s: &Snapshot| vec![s.clone(); 5];
    let once = [std::slice::from_ref(&none), &long(&first)].concat();
    assert_eq!(told(&once), [COMMENTED]);
    let twice = [once, long(&second)].concat();
    assert_eq!(told(&twice), [COMMENTED; 2]);
    // The first one gets an answer.
    assert_eq!(told(&[twice, long(&commented(&[1002]))].concat()).len(), 2);
}

/// The first read after the start brings all that is open, and so does a new repo.
#[test]
fn what_happened_before_the_start_is_no_news() {
    let nothing = with(&[]);
    assert!(told(&[nothing.clone(), commented(&[999])]).is_empty());
    assert_eq!(told(&[nothing, commented(&[999, 1001])]), [COMMENTED]);
    assert!(told(&[commented(&[1001]), commented(&[1001])]).is_empty());
}

#[test]
fn what_is_missing_once_is_not_told_again() {
    let (none, some) = (with(&[]), commented(&[1001]));
    let long = vec![some.clone(); 5];
    let all = [vec![none.clone()], long.clone(), vec![none], long.clone()].concat();
    assert_eq!(told(&all), [COMMENTED]);
    // Neither is an older one, once the newest is settled.
    let two = vec![commented(&[1001, 1002]); 5];
    assert_eq!(told(&[&[with(&[])], &two[..], &long[..]].concat()).len(), 1);
}

/// It isn't told yet, and then the newer of both is resolved.
#[test]
fn a_comment_that_still_waits_is_told_if_a_newer_one_is_settled() {
    let all = [with(&[]), commented(&[1001, 1002]), commented(&[1001])];
    assert_eq!(told(&all), [COMMENTED]);
}

#[test]
fn a_wanted_review_is_told_once_also_without_its_time() {
    let wanted = |asked: Option<i64>, updated| {
        with_pr(Pr {
            author: jonas(),
            updated: at(updated),
            reviewers: vec![crate::domain::Review {
                asked: asked.map(at),
                ..review(alex(), 1)
            }],
            ..mine()
        })
    };
    let nothing = with(&[]);
    let text = ["PAY-1: your review is wanted"];
    let all = [
        nothing.clone(),
        wanted(None, 1005),
        wanted(None, 1006),
        wanted(Some(1004), 1007),
        wanted(None, 1300),
        wanted(None, 1600),
    ];
    assert_eq!(told(&all), text);
    // Once more, after the user has answered.
    let again = [&all[..], &[nothing.clone(), wanted(Some(1700), 1700)]].concat();
    assert_eq!(told(&again).len(), 2);
    assert!(told(&[nothing, wanted(Some(900), 1005)]).is_empty());
}

#[test]
fn a_yes_and_a_wish_for_changes_are_told() {
    let answered = |verdict, second| {
        with_pr(Pr {
            reviewers: vec![crate::domain::Review {
                verdict,
                ..review(jonas(), second)
            }],
            ..mine()
        })
    };
    let all = [
        with(&[]),
        answered(Verdict::Waiting, 1001),
        answered(Verdict::ChangesRequested, 1002),
        answered(Verdict::ChangesRequested, 1002),
        answered(Verdict::ChangesRequested, 1002),
        answered(Verdict::ChangesRequested, 1002),
        answered(Verdict::Approved, 1009),
    ];
    let expected = [
        "PAY-1: a colleague wants changes",
        "PAY-1: your pull request was approved",
    ];
    assert_eq!(told(&all), expected);
}

fn on_pr(runs: &[(RunState, i64)]) -> Snapshot {
    let runs = runs.iter().zip(1..).map(|((state, second), id)| Run {
        pr: Some(pr_id(88)),
        series: id.to_string(),
        branch: "feat/card-88".into(),
        at: at(*second),
        ..run(id, *state)
    });
    Snapshot {
        runs: runs.collect(),
        ..with_pr(mine())
    }
}

use RunState::{Failed, Running};

const PIPELINE: &str = "PAY-1: a pipeline failed";

#[test]
fn pipelines_of_one_push_that_fail_are_one_message() {
    let start = 1001;
    let all = [
        on_pr(&[(Running, start), (Running, start + 9)]),
        on_pr(&[(Failed, start), (Running, start + 9)]),
        on_pr(&[(Failed, start), (Running, start + 9)]),
        on_pr(&[(Failed, start), (Running, start + 9)]),
        on_pr(&[(Failed, start), (Failed, start + 9)]),
    ];
    assert_eq!(told(&all), [PIPELINE]);
    let next = on_pr(&[(Failed, start + 500), (Failed, start + 500)]);
    assert_eq!(told(&[&all[..], &[next]].concat()), [PIPELINE; 2]);
}

/// GitHub only says when it started.
#[test]
fn a_pipeline_that_fails_after_the_start_of_the_engine_is_told() {
    let nothing = with(&[]);
    let (runs, failed) = (on_pr(&[(Running, 900)]), on_pr(&[(Failed, 900)]));
    let all = [nothing.clone(), runs, failed.clone()];
    assert_eq!(told(&all), [PIPELINE]);
    assert!(told(&[nothing, failed]).is_empty());

    let on_main = |state| Snapshot {
        runs: vec![Run {
            at: at(900),
            ..run(1, state)
        }],
        ..snapshot()
    };
    let all = [on_main(Running), on_main(Failed)];
    assert_eq!(told(&all), ["pay: a pipeline failed"]);
}

#[test]
fn another_login_at_github_brings_no_news() {
    let of = |who: Option<crate::domain::Person>, second| Snapshot {
        github_me: who,
        ..commented(&[second])
    };
    let other = || {
        Some(crate::domain::Person {
            id: "U_other".into(),
            name: "Other".into(),
        })
    };
    let mut theirs = of(other(), 1001);
    theirs.prs[0].author = other().expect("a person");
    let nobody = with(&[]);
    let mine = Snapshot {
        github_me: Some(alex()),
        ..with(&[])
    };
    // The first login after the start is no other one.
    assert_eq!(told(&[nobody.clone(), of(Some(alex()), 1001)]), [COMMENTED]);
    assert!(told(&[mine, nobody, theirs.clone()]).is_empty());
    let mut later = theirs.clone();
    later.prs[0].remarks = Some(vec![remark(jonas(), 1009)]);
    assert_eq!(told(&[theirs, later]), [COMMENTED]);
}

/// The agents of another account in Jira say nothing about GitHub.
#[test]
fn another_account_at_jira_keeps_the_news_of_github() {
    let mut other = commented(&[1001]);
    other.account = Some(JiraAccount {
        site: "other.example".into(),
        email: "sam@other.example".into(),
        board: 1,
    });
    assert_eq!(
        told(&[commented(&[]), commented(&[1001]), other]),
        [COMMENTED]
    );
}

#[test]
fn many_of_different_kinds_are_one_message() {
    let stalled = |count: usize| {
        let stories = ["PAY-1", "PAY-2", "PAY-3"].map(|story| (story, Stalled, 1));
        with(&stories[..count])
    };
    let mixed = |count| Snapshot {
        sessions: stalled(count).sessions,
        ..commented(&[1001])
    };
    assert_eq!(told(&[with(&[]), mixed(3)]), ["4 things need you"]);
    assert_eq!(told(&[with(&[]), mixed(2)]).len(), 3);
}

/// Or "4 things need you" would count what the user doesn't want to hear of.
#[test]
fn what_is_not_wanted_does_not_count() {
    let mut s = commented(&[1001]);
    s.sessions = with(&["PAY-1", "PAY-2", "PAY-3"].map(|story| (story, Stalled, 1))).sessions;
    let start = Instant::now();
    let mut calls = Calls::new(&with(&[]), at(BEGIN));
    calls.look(&s, start);
    let is_comment = |call: &Call| call.why.kind() == crate::domain::Kind::Comment;

    let texts: Vec<_> = std::iter::from_fn(|| calls.take(start + SETTLES, is_comment)).collect();

    assert_eq!(texts.len(), 3, "{texts:?}");
    assert!(!texts.contains(&COMMENTED.to_string()));
    assert_eq!(calls.next(), None);
}
