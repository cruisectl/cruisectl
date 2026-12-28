//! No notifications for now.

use super::*;

fn again(t: &Setup) -> Engine {
    Engine::new(t.fake.ports(), open_store(&t.dir), true)
}

#[tokio::test(start_paused = true)]
async fn muting_holds_over_a_restart_until_the_user_ends_it() {
    let t = synced_engine().await;
    assert!(!t.now().is_muted());
    t.engine.mute(true);
    assert!(t.now().is_muted());
    t.engine.saved().await;

    let engine = again(&t);
    assert!(engine.subscribe().borrow().is_muted());
    engine.mute(false);
    assert!(!engine.subscribe().borrow().is_muted());
    engine.saved().await;

    assert!(!again(&t).subscribe().borrow().is_muted());
}

#[tokio::test(start_paused = true)]
async fn the_same_wish_again_changes_nothing() {
    let t = synced_engine().await;
    t.engine.mute(true);
    let first = t.now();
    t.engine.mute(true);
    assert_eq!(t.now().revision, first.revision);
}

#[tokio::test(start_paused = true)]
async fn nobody_mutes_an_engine_that_stops() {
    let t = synced_engine().await;
    t.engine.lock().stop.is_on = true;
    t.engine.mute(true);
    assert!(!t.engine.is_muted());
}
