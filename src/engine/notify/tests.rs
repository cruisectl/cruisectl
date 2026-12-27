use super::*;
use crate::domain::fixtures::{
    alex, at, jonas, key, pr, pr_id, remark, review, run, session, snapshot, work,
};
use crate::domain::samples::account;
use crate::domain::work::{Phase, WorkView};
use crate::domain::{
    Check, CheckState, Cleanliness, Gap, Limit, Pr, Review, Run, RunState, SessionState, Sha,
    Verdict,
};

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
        ..empty()
    }
}

/// GitHub has answered, and there is nothing.
fn empty() -> Snapshot {
    synced(BEGIN + 1, snapshot())
}

/// What GitHub said then about the only repo.
fn synced(second: i64, s: Snapshot) -> Snapshot {
    Snapshot {
        repos: vec![Repo {
            knows_prs: true,
            synced_at: Some(at(second)),
            ..crate::domain::samples::repo()
        }],
        ..s
    }
}

fn clean() -> Vec<WorkView> {
    vec![work("PAY-9", Phase::Clean, 5)]
}

/// What is told after all of these, one second apart, with a long pause at the end.
fn told(all: &[Snapshot]) -> Vec<String> {
    told_every(1, all)
}

/// The same with so many seconds between two of them.
fn told_every(seconds: u16, all: &[Snapshot]) -> Vec<String> {
    let start = Instant::now();
    let mut clock = BEGIN;
    let mut calls = Calls::new(&all[0], at(BEGIN));
    let mut told = Vec::new();
    let mut now = start;
    for s in &all[1..] {
        now += Duration::from_secs(seconds.into());
        clock += i64::from(seconds);
        told.extend(texts(&mut calls, now));
        calls.look(s, now, at(clock));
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
    std::iter::from_fn(|| calls.take(now, |_| false).map(|told| told.text)).collect()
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
        board: crate::domain::BoardId::Jira(1),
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
    calls.look(&stalled, start, at(BEGIN + 1));
    let later = start + 2 * SETTLES;
    assert!(calls.next().expect("a need") < later);

    calls.look(&with(&[("PAY-1", Working, 3)]), later, at(BEGIN + 1));

    assert!(texts(&mut calls, later).is_empty());
}

#[test]
fn what_the_user_sees_is_not_told_later_either() {
    let (one, two) = (("PAY-1", Stalled, 2), ("PAY-2", Stalled, 2));
    let start = Instant::now();
    let mut calls = Calls::new(&with(&[]), at(BEGIN));
    calls.look(&with(&[one, two]), start, at(BEGIN + 1));
    let sees = |call: &Call| call.about == "PAY-1";

    let later = start + SETTLES;
    let text = calls.take(later, sees).map(|told| told.text);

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
    calls.look(&with(&[("PAY-1", Stalled, 1)]), start, at(BEGIN + 1));
    assert_eq!(texts(&mut calls, start + SETTLES).len(), 1);

    let now = start + 2 * SETTLES;
    calls.look(
        &with(&[("PAY-1", Finished, 2), ("PAY-2", Stalled, 2)]),
        now,
        at(BEGIN + 1),
    );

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
        ..empty()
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

/// The first read after the start brings all that is open.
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

#[test]
fn one_comment_after_the_other_does_not_put_off_the_message() {
    let writing = (0..=10).map(|n| commented(&(1001..1001 + n).collect::<Vec<_>>()));
    // One while they still write, and one after the pause.
    assert_eq!(told(&writing.collect::<Vec<_>>()), [COMMENTED; 2]);
}

/// The second one waits for the end of the pause, and meanwhile the comments are read again.
#[test]
fn a_comment_that_still_waits_is_told_if_it_is_missing_once() {
    let (one, both) = (commented(&[1001]), commented(&[1001, 1002]));
    let start = [commented(&[]), one.clone(), one.clone(), one.clone(), one];
    let all = [&start[..], &[both.clone(), commented(&[]), both]].concat();
    assert_eq!(told(&all), [COMMENTED; 2]);
}

/// It isn't told yet, and then the newer of both is resolved.
#[test]
fn a_comment_that_still_waits_is_told_if_a_newer_one_is_settled() {
    let all = [with(&[]), commented(&[1001, 1002]), commented(&[1001])];
    assert_eq!(told(&all), [COMMENTED]);
}

/// Asked for by Jonas at this second, if it is known.
fn wanted(asked: Option<i64>, updated: i64) -> Snapshot {
    with_pr(Pr {
        author: jonas(),
        updated: at(updated),
        reviewers: vec![Review {
            asked: asked.map(at),
            ..review(alex(), 1)
        }],
        ..mine()
    })
}

const WANTED: &str = "PAY-1: your review is wanted";

#[test]
fn a_wanted_review_is_told_once_its_time_is_known() {
    let nothing = with(&[]);
    let all = [
        nothing.clone(),
        wanted(None, 1005),
        wanted(None, 1006),
        wanted(Some(1004), 1007),
        wanted(Some(1004), 1008),
        wanted(Some(1004), 1009),
        wanted(Some(1004), 1010),
        // It comes back without its time, after another change.
        nothing.clone(),
        wanted(None, 1300),
        wanted(None, 1300),
        wanted(None, 1300),
        wanted(Some(1004), 1600),
    ];
    assert_eq!(told(&all), [WANTED]);
    // Once more, after the user has answered.
    let again = [&all[..], &[nothing.clone(), wanted(Some(1700), 1700)]].concat();
    assert_eq!(told(&again), [WANTED; 2]);
    // An old wish, and somebody changes something else now.
    let old = [nothing, wanted(None, 1500), wanted(Some(900), 1500)];
    assert!(told(&old).is_empty());
}

#[test]
fn a_yes_and_a_wish_for_changes_are_told() {
    let answered = |verdict, second| {
        with_pr(Pr {
            reviewers: vec![Review {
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

/// Runs for the newest commit of a pull request, each of another workflow.
fn on_pr(runs: &[(RunState, i64)]) -> Snapshot {
    on_commit("c0", runs)
}

fn on_commit(commit: &str, runs: &[(RunState, i64)]) -> Snapshot {
    let head = Sha(commit.into());
    let runs = runs.iter().zip(1..).map(|((state, second), id)| Run {
        pr: Some(pr_id(88)),
        series: id.to_string(),
        branch: "feat/card-88".into(),
        head: head.clone(),
        at: at(*second),
        ..run(id, *state)
    });
    Snapshot {
        runs: runs.collect(),
        ..with_pr(Pr { head, ..mine() })
    }
}

/// Runs on the default branch: the workflow, how it stands, and when it started. Each second
/// is another commit.
fn on_main(runs: &[(&str, RunState, i64)]) -> Snapshot {
    let runs = runs
        .iter()
        .zip(1..)
        .map(|((series, state, second), id)| Run {
            series: (*series).into(),
            head: Sha(format!("c{second}")),
            at: at(*second),
            ..run(id, *state)
        });
    Snapshot {
        runs: runs.collect(),
        ..empty()
    }
}

use RunState::{Failed, Passed, Queued, Running};

const PIPELINE: &str = "PAY-1: a pipeline failed";
const ON_MAIN: &str = "pay: a pipeline failed";

/// The user turned it off, and on again.
#[test]
fn what_was_not_wanted_is_not_told_later_either() {
    let news = [
        (commented(&[]), commented(&[1001])),
        (on_pr(&[]), on_pr(&[(Failed, 1001)])),
    ];
    for (before, after) in news {
        let start = Instant::now();
        let mut calls = Calls::new(&before, at(BEGIN));
        calls.look(&after, start, at(BEGIN + 1));
        let later = start + SETTLES;
        assert!(calls.take(later, |_| true).is_none());

        calls.look(&after, later, at(BEGIN + 1));

        assert_eq!(calls.next(), None);
    }
}

/// The first ones fail while the user wants to hear nothing.
fn told_after_the_quiet(before: &Snapshot, quiet: &[Snapshot], after: &[Snapshot]) -> Vec<String> {
    let mut now = Instant::now();
    let mut calls = Calls::new(before, at(BEGIN));
    for s in quiet {
        calls.look(s, now, at(BEGIN + 1));
    }
    now += SETTLES;
    assert!(calls.take(now, |_| true).is_none());
    let mut told = Vec::new();
    for s in after {
        calls.look(s, now, at(BEGIN + 2));
        now += SETTLES;
        told.extend(texts(&mut calls, now));
    }
    told
}

#[test]
fn a_failure_that_was_not_wanted_does_not_hide_the_next_one_of_its_commit() {
    let both = |second| Snapshot {
        runs: vec![run_of("1", 1001, 1001), run_of("2", 1001, second)],
        ..empty()
    };
    let quiet = on_main(&[("1", Failed, 1001)]);
    let quiet = Snapshot {
        runs: vec![run_of("1", 1001, 1001)],
        ..quiet
    };
    let after = [quiet.clone(), both(1001), both(1001)];
    let told = told_after_the_quiet(&empty(), &[quiet], &after);
    assert_eq!(told, [ON_MAIN]);

    // One push starts them in the same second, and GitHub doesn't say when they fail.
    for second in [1000, 1001, 1002] {
        let quiet = on_pr(&[(Failed, 1001), (Running, second)]);
        let fine = on_pr(&[(Failed, 1001), (Passed, second)]);
        let failed = on_pr(&[(Failed, 1001), (Failed, second)]);
        let before = on_pr(&[]);
        let one = [quiet.clone()];
        let told = |after: &[Snapshot]| told_after_the_quiet(&before, &one, after);
        assert!(told(&[quiet.clone(), fine]).is_empty(), "{second}");
        let after = [quiet.clone(), failed.clone(), quiet.clone(), failed];
        assert_eq!(told(&after), [PIPELINE], "{second}");
    }

    // The same one fails again in a second try, which may not be seen before.
    let quiet = [on_pr(&[(Failed, 1001)])];
    let again = [(Running, 1050), (Failed, 1050)].map(|run| on_pr(&[run]));
    for after in [&again[..], &again[1..]] {
        assert_eq!(told_after_the_quiet(&on_pr(&[]), &quiet, after), [PIPELINE]);
    }

    // Both failed before the quiet hours were over.
    let both = on_pr(&[(Failed, 1001), (Failed, 1001)]);
    let quiet = [quiet[0].clone(), both.clone()];
    assert!(told_after_the_quiet(&on_pr(&[]), &quiet, &[both]).is_empty());
}

#[test]
fn pipelines_of_one_commit_that_fail_are_one_message() {
    let all = [
        on_pr(&[]),
        on_pr(&[(Running, 1001), (Running, 1002)]),
        on_pr(&[(Failed, 1001), (Running, 1002)]),
        on_pr(&[(Failed, 1001), (Running, 1002)]),
        on_pr(&[(Failed, 1001), (Failed, 1002)]),
        // One that only started when the others were done.
        on_pr(&[(Failed, 1001), (Failed, 1002), (Failed, 9000)]),
    ];
    assert_eq!(told_every(600, &all), [PIPELINE]);
    let next = [
        on_commit("c1", &[(Running, 9500)]),
        on_commit("c1", &[(Failed, 9500)]),
    ];
    let twice = [&all[..], &next].concat();
    assert_eq!(told_every(600, &twice), [PIPELINE; 2]);
}

/// Of another service, so without a run.
fn failed_check(name: &str, second: i64) -> Check {
    Check {
        name: name.into(),
        workflow: None,
        event: None,
        workflow_id: None,
        pr: None,
        app: Some(9),
        run: None,
        attempt: None,
        state: CheckState::Failed,
        need: crate::domain::Need::Optional,
        job: None,
        url: None,
        at: Some(at(second)),
    }
}

/// They have a time of their own for each job.
#[test]
fn the_jobs_of_another_service_are_one_message_for_each_commit() {
    let with = |head: &str, jobs: i64| {
        let jobs = (0..jobs).map(|job| failed_check(&format!("job {job}"), 1001 + 150 * job));
        with_pr(Pr {
            checks: jobs.collect(),
            head: Sha(head.into()),
            ..mine()
        })
    };
    let first: Vec<_> = (0..=8).map(|jobs| with("c0", jobs)).collect();
    assert_eq!(told_every(150, &first), [PIPELINE]);
    let both = [first, vec![with("c1", 8); 3]].concat();
    assert_eq!(told_every(150, &both), [PIPELINE; 2]);
}

/// One read can lack them, and a long list is cut until it is read in full.
#[test]
fn checks_that_were_not_read_are_not_fine() {
    let of_others = |second| Snapshot {
        runs: on_pr(&[(Passed, second)]).runs,
        ..with_pr(Pr {
            head: Sha("c0".into()),
            checks: vec![failed_check("job", second)],
            ..mine()
        })
    };
    let failed = of_others(1001);
    let hides = |s: &Snapshot| {
        let mut s = s.clone();
        s.prs[0].clean = Cleanliness::Unknown(vec![Gap::ChecksNotReadable]);
        s
    };
    let without = |s: &Snapshot| {
        let mut s = hides(s);
        s.prs[0].checks.clear();
        s
    };
    let before = on_pr(&[]);
    let all = [
        before.clone(),
        failed.clone(),
        without(&failed),
        failed.clone(),
    ];
    assert_eq!(told_every(600, &all), [PIPELINE]);
    // It failed before the start, and the first answer doesn't have it.
    let old = of_others(900);
    let all = [before.clone(), without(&old), old];
    assert!(told_every(600, &all).is_empty());
    // One that fails counts, whatever else is hidden.
    assert_eq!(told(&[before, hides(&failed)]), [PIPELINE]);
}

#[test]
fn a_second_try_that_fails_too_is_told() {
    let all = [
        on_pr(&[]),
        on_pr(&[(Failed, 1001)]),
        on_pr(&[(Failed, 1001)]),
        // GitHub keeps the run and its start.
        on_pr(&[(Queued, 1001)]),
        on_pr(&[(Failed, 1001)]),
    ];
    assert_eq!(told_every(600, &all), [PIPELINE; 2]);
}

#[test]
fn a_default_branch_that_stays_red_is_told_once() {
    let red: Vec<_> = (0..20).map(|n| ("1", Failed, 1001 + 600 * n)).collect();
    let mut all: Vec<_> = (0..=red.len()).map(|n| on_main(&red[..n])).collect();
    assert_eq!(told_every(600, &all), [ON_MAIN]);

    // The next one is no end of it, only one that passes.
    let mut runs = red;
    for (state, second) in [(Running, 13_100), (Passed, 13_100), (Failed, 13_700)] {
        runs.retain(|run| run.2 != second);
        runs.push(("1", state, second));
        all.push(on_main(&runs));
    }
    assert_eq!(told_every(600, &all), [ON_MAIN; 2]);
}

/// A computer is turned on again, and nobody has repaired it.
#[test]
fn a_default_branch_that_was_red_before_the_start_is_no_news() {
    let all = [
        on_main(&[("1", Failed, 900)]),
        on_main(&[("1", Failed, 900), ("1", Failed, 1001)]),
    ];
    assert!(told(&all).is_empty());
}

#[test]
fn workflows_that_fail_together_on_the_default_branch_are_one_message() {
    let (one, two) = (("1", Failed, 1001), ("2", Failed, 1002));
    let nothing = on_main(&[]);
    assert_eq!(told(&[nothing.clone(), on_main(&[one, two])]), [ON_MAIN]);

    // For the same commit, also if one of them takes longer.
    let slow = ("2", Failed, 1001);
    let all = [nothing.clone(), on_main(&[one]), on_main(&[one, slow])];
    assert_eq!(told_every(600, &all), [ON_MAIN]);

    // One that always fails doesn't hide the others.
    let all = [nothing, on_main(&[one]), on_main(&[one, two])];
    assert_eq!(told_every(600, &all), [ON_MAIN; 2]);
}

/// The user has heard nothing of the first one.
#[test]
fn a_failure_before_the_start_does_not_hide_another_one_of_its_commit() {
    let before = on_pr(&[(Failed, 900), (Running, 1001)]);
    let after = on_pr(&[(Failed, 900), (Failed, 1001)]);
    let long = vec![after; 5];
    assert_eq!(told(&[&[before], &long[..]].concat()), [PIPELINE]);
    let all = [
        on_main(&[("1", Failed, 900)]),
        Snapshot {
            runs: vec![run_of("1", 900, 900), run_of("2", 900, 1001)],
            ..empty()
        },
    ];
    assert_eq!(told(&all), [ON_MAIN]);
}

/// A failed run on the default branch for the commit of this second.
fn run_of(series: &str, commit: i64, second: i64) -> Run {
    let mut run = on_main(&[(series, Failed, second)]).runs.remove(0);
    run.id = series.parse().expect("a number");
    run.head = Sha(format!("c{commit}"));
    run
}

/// GitHub only says when it started.
#[test]
fn a_pipeline_that_fails_after_the_start_of_the_engine_is_told() {
    let nothing = with(&[]);
    let of_pr = [on_pr(&[(Running, 900)]), on_pr(&[(Failed, 900)])];
    let of_main = [(Running, 900), (Failed, 900)].map(|(state, at)| on_main(&[("1", state, at)]));
    for (text, [runs, failed]) in [(PIPELINE, of_pr), (ON_MAIN, of_main)] {
        let all = [nothing.clone(), runs.clone(), failed.clone()];
        assert_eq!(told(&all), [text]);
        assert!(told(&[nothing.clone(), failed.clone()]).is_empty());

        // The saved data are shown first. It failed while the engine was off.
        let saved = synced(BEGIN - 1, runs);
        assert!(told(&[saved.clone(), saved, failed]).is_empty());
    }
}

#[test]
fn a_failure_that_still_waits_is_told_if_it_is_missing_once() {
    let failed = on_pr(&[(Failed, 1001)]);
    let all = [on_pr(&[]), failed.clone(), on_pr(&[]), failed.clone()];
    assert_eq!(told(&all), [PIPELINE]);
    assert_eq!(told_every(600, &all), [PIPELINE]);
}

#[test]
fn another_login_at_github_brings_no_news() {
    let of = |who: Option<Person>, second| Snapshot {
        github_me: who,
        ..commented(&[second])
    };
    let other = || {
        Some(Person {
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
    assert!(told(&[mine.clone(), nobody, theirs.clone()]).is_empty());
    // Its repos can come one after another.
    let mut without = Snapshot {
        github_me: other(),
        ..with(&[])
    };
    without.repos.clear();
    assert!(told(&[mine, without, theirs.clone()]).is_empty());
    let mut later = theirs.clone();
    later.prs[0].remarks = Some(vec![remark(jonas(), 1009)]);
    assert_eq!(told(&[theirs, later]), [COMMENTED]);
}

/// All that happened there since the start would come at once.
#[test]
fn a_repo_that_is_read_for_the_first_time_brings_no_news() {
    let who = |login: Option<Person>, s: &Snapshot| Snapshot {
        github_me: login,
        ..s.clone()
    };
    let old = Snapshot {
        runs: on_main(&[("1", Failed, 1001)]).runs,
        ..commented(&[1001])
    };
    let new = Snapshot {
        runs: old.runs.clone(),
        ..commented(&[1001, 5000])
    };
    let mut without = with(&[]);
    without.repos.clear();
    let mut unread = with(&[]);
    unread.repos[0].knows_prs = false;
    unread.repos[0].synced_at = None;
    let alex = || Some(alex());
    for before in [
        who(None, &without),
        who(alex(), &without),
        who(alex(), &unread),
    ] {
        let all = [before, who(alex(), &old), who(alex(), &new)];
        assert_eq!(told_every(1000, &all), [COMMENTED], "{all:?}");
    }
    // One that was read before is only out of reach.
    let known = [with(&[]), with(&[]), old];
    assert_eq!(told_every(1000, &known).len(), 2);
}

/// It was taken out of the settings for a while.
#[test]
fn a_repo_that_comes_back_brings_no_news() {
    let mut without = with(&[]);
    without.repos.clear();
    let all = [commented(&[]), without, commented(&[1001])];
    assert!(told_every(1000, &all).is_empty());
}

/// The agents of another account in Jira say nothing about GitHub.
#[test]
fn another_account_at_jira_keeps_the_news_of_github() {
    let mut other = commented(&[1001]);
    other.account = Some(JiraAccount {
        site: "other.example".into(),
        email: "sam@other.example".into(),
        board: crate::domain::BoardId::Jira(1),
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
    calls.look(&s, start, at(BEGIN + 1));
    let is_comment = |call: &Call| call.why.kind() == crate::domain::Kind::Comment;

    let mut next = || calls.take(start + SETTLES, is_comment);
    let texts: Vec<_> = std::iter::from_fn(|| next().map(|told| told.text)).collect();

    assert_eq!(texts.len(), 3, "{texts:?}");
    assert!(!texts.contains(&COMMENTED.to_string()));
    assert_eq!(calls.next(), None);
}

/// The kinds of each message that is due, by what is new to the ear.
fn heard(calls: &mut Calls, now: Instant) -> Vec<Vec<Kind>> {
    std::iter::from_fn(|| calls.take(now, |_| false).map(|told| told.kinds)).collect()
}

/// Three messages would be three sounds, one over the other.
#[test]
fn what_is_told_together_makes_one_sound() {
    let start = Instant::now();
    let mut calls = Calls::new(&with(&[]), at(BEGIN));
    let mut all = vec![
        ("PAY-1", Finished, 1),
        ("PAY-2", SessionState::Failed(String::new()), 1),
    ];
    calls.look(&with(&all), start, at(BEGIN + 1));
    let later = start + SETTLES;

    let first = calls.take(later, |_| false).expect("a message").kinds;
    // Something else changes while the first one is shown.
    calls.look(&with(&all), later, at(BEGIN + 3));
    let rest = heard(&mut calls, later);
    // The next one is not of the same moment.
    all.push(("PAY-3", Stalled, 1));
    calls.look(&with(&all), later, at(BEGIN + 3));
    let second = heard(&mut calls, later + SETTLES);

    assert_eq!(first, [Kind::Finished, Kind::Failed]);
    assert_eq!(rest, [[]]);
    assert_eq!(second, [[Kind::NeedsMe]]);
}

#[test]
fn one_message_for_many_has_the_sounds_of_all() {
    let all = [
        ("PAY-1", Finished, 1),
        ("PAY-2", Stalled, 1),
        ("PAY-3", SessionState::Failed(String::new()), 1),
        ("PAY-4", Finished, 1),
    ];
    let start = Instant::now();
    let mut calls = Calls::new(&with(&[]), at(BEGIN));
    calls.look(&with(&all), start, at(BEGIN + 1));

    let kinds = heard(&mut calls, start + SETTLES);

    let expected = [Kind::Finished, Kind::NeedsMe, Kind::Failed, Kind::Finished];
    assert_eq!(kinds, [expected]);
}

/// It was heard while another one was shown, but then something new happened to it.
#[test]
fn an_agent_that_needs_the_user_again_is_heard_again() {
    let start = Instant::now();
    let mut calls = Calls::new(&with(&[]), at(BEGIN));
    calls.look(&with(&[("PAY-1", Stalled, 1)]), start, at(BEGIN + 1));
    let mut now = start + SETTLES;
    assert_eq!(heard(&mut calls, now), [[Kind::NeedsMe]]);
    now += PAUSE;

    calls.look(&with(&[("PAY-1", Stalled, 3)]), now, at(BEGIN + 200));

    assert_eq!(heard(&mut calls, now + SETTLES), [[Kind::NeedsMe]]);
}

#[test]
fn a_message_about_one_says_who_calls_and_one_about_many_does_not() {
    let start = Instant::now();
    let stalled = |keys: &[&'static str]| {
        let all: Vec<_> = keys.iter().map(|key| (*key, Stalled, 1)).collect();
        with(&all)
    };
    for (keys, expected) in [
        (
            &["PAY-1"][..],
            Some(Cause {
                from: Caller::Session(uuid::Uuid::from_u128(1)),
                why: Reason::Stalled,
            }),
        ),
        (&["PAY-1", "PAY-2", "PAY-3", "PAY-4"], None),
    ] {
        let account = Some(account());
        let of_account = |mut s: Snapshot| {
            s.account.clone_from(&account);
            for session in &mut s.sessions {
                session.account.clone_from(&account);
            }
            s
        };
        let mut calls = Calls::new(&of_account(with(&[])), at(BEGIN));
        calls.look(&of_account(stalled(keys)), start, at(BEGIN + 1));
        let told = calls.take(start + SETTLES, |_| false).expect("a message");
        assert_eq!(told.cause, expected, "{}", told.text);
        assert_eq!(told.account, account);
    }
}
