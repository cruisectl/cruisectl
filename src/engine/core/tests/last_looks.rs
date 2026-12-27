//! Which commits the user has seen, over a restart.

use super::*;
use crate::domain::{PrId, SeenCommit, Sha};

fn pr(number: u32) -> PrId {
    PrId {
        repo: "shop/billing-api".into(),
        number,
    }
}

fn sha(commit: &str) -> Sha {
    Sha(commit.into())
}

/// What a window would show as seen before this commit.
fn before(now: &Snapshot, head: &str) -> Vec<Option<String>> {
    let looks = now.last_looks.iter();
    let seen = looks.map(|look| look.before(&sha(head)).map(|seen| seen.commit.0.clone()));
    seen.collect()
}

#[tokio::test(start_paused = true)]
async fn what_the_user_has_seen_stays_over_a_restart() {
    let t = synced_engine().await;
    t.engine.has_seen(&pr(88), sha("a1"));
    // Not on the board, so no window needs it now.
    t.engine.has_seen(&pr(999), sha("a1"));
    assert_eq!(before(&t.now(), "b2"), [Some("a1".into())]);
    assert_eq!(before(&t.now(), "a1"), [None]);

    t.engine.saved().await;
    let engine = Engine::new(t.fake.ports(), open_store(&t.dir), true);
    let now = engine.subscribe().borrow().clone();
    assert_eq!(before(&now, "b2"), [Some("a1".into())]);
}

#[tokio::test(start_paused = true)]
async fn the_same_commit_again_changes_nothing() {
    let t = synced_engine().await;
    t.engine.has_seen(&pr(88), sha("a1"));
    let first = t.now();
    t.engine.has_seen(&pr(88), sha("a1"));
    assert_eq!(t.now().revision, first.revision);
}

#[tokio::test(start_paused = true)]
async fn only_the_newest_pull_requests_are_kept() {
    let t = synced_engine().await;
    let hour = |hour: i64| SeenCommit {
        commit: sha("a1"),
        at: jiff::Timestamp::from_second(hour * 3600).expect("time"),
    };
    t.engine.saw(&pr(88), hour(1));
    for number in 0..499 {
        t.engine.saw(&pr(1000 + number), hour(2));
    }
    assert_eq!(t.now().last_looks.len(), 1);
    t.engine.saw(&pr(2000), hour(3));
    assert_eq!(t.now().last_looks, []);

    t.engine.saved().await;
    assert_eq!(
        open_store(&t.dir).last_looks().expect("looks").items.len(),
        500
    );
}

/// The order in the database is another one.
#[tokio::test(start_paused = true)]
async fn after_a_restart_the_oldest_one_still_goes_first() {
    let t = synced_engine().await;
    let hour = |hour: i64| SeenCommit {
        commit: sha("a1"),
        at: jiff::Timestamp::from_second(hour * 3600).expect("time"),
    };
    t.engine.saw(&pr(2000), hour(1));
    for number in 0..499 {
        t.engine.saw(&pr(1000 + number), hour(2));
    }
    t.engine.saved().await;

    let engine = Engine::new(t.fake.ports(), open_store(&t.dir), true);
    engine.saw(&pr(88), hour(3));
    engine.saved().await;
    let kept = open_store(&t.dir).last_looks().expect("looks").items;
    assert_eq!(kept.len(), 500);
    assert!(kept.iter().all(|look| look.pr != pr(2000)));
}

#[tokio::test(start_paused = true)]
async fn nothing_is_taken_once_the_engine_stops() {
    let t = synced_engine().await;
    t.engine.lock().stop.is_on = true;
    t.engine.has_seen(&pr(88), sha("a1"));
    assert_eq!(t.engine.lock().last_looks.among(|_| true), []);
}
