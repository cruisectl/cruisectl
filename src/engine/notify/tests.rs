use super::*;
use crate::domain::fixtures::{session, snapshot, work};
use crate::domain::work::Phase;
use crate::domain::work::WorkView;
use crate::domain::{Limit, SessionState};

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
    let mut calls = Calls::new(&all[0]);
    let mut told = Vec::new();
    let mut now = start;
    for s in &all[1..] {
        now += Duration::from_secs(1);
        told.extend(calls.take_due(now));
        calls.look(s, now);
    }
    if let Some(next) = calls.next() {
        assert_eq!(
            calls.take_due(next.checked_sub(Duration::from_millis(1)).expect("a time")),
            []
        );
        told.extend(calls.take_due(next + SETTLES));
    }
    assert_eq!(calls.next(), None);
    texts(&told)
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
