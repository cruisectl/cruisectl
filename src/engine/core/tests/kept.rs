//! What of the old board is still on the disk at the next start, and what of the
//! copies that upgrades left.

use rusqlite::Connection;

use super::github::{of_demo, tell};
use super::login::{NOT_IN_A_PULL_REQUEST, Two, assert_empty};
use super::*;
use crate::domain::Pr;
use crate::store::wipe_tests::{TITLE, files_hold, open_next, save_without_account};

/// What a start shows, and what it leaves on the disk.
async fn assert_all_goes_at_the_next_start(two: &Two, title: &str) {
    let folder = two.t.dir.path();
    assert!(files_hold(folder, title), "it could not be deleted");
    let again = two.restart();
    assert_empty(&again.subscribe().borrow());
    again.saved().await;
    assert!(!files_hold(folder, title));

    again.sync().await;
    again.saved().await;
    let third = two.restart();
    assert_eq!(third.subscribe().borrow().stories.len(), 14, "only once");
}

/// Another program has locked the database until after the end.
#[tokio::test]
async fn a_board_in_a_locked_database_goes_at_the_next_start() {
    let two = Two::new().await;
    let title = two.t.story(NOT_IN_A_PULL_REQUEST).title;
    let other = Connection::open(database(&two.t.dir)).expect("open");
    other.execute_batch("BEGIN IMMEDIATE").expect("lock");

    two.t.engine.logged_out(Service::Jira);
    two.t.engine.give_up_running();
    two.t.engine.save_rest(Duration::from_millis(100)).await;
    let disk = two.t.engine.lock().store.clone();
    disk.until_idle().await;
    drop(other);

    assert_all_goes_at_the_next_start(&two, &title).await;
}

/// The end comes before the disk was even asked.
#[tokio::test(start_paused = true)]
async fn a_board_on_a_slow_disk_goes_at_the_next_start() {
    let two = Two::new().await;
    let title = two.t.story(NOT_IN_A_PULL_REQUEST).title;
    two.t.engine.lock().store.be_slow(Duration::from_secs(60));

    two.t.engine.logged_out(Service::Jira);
    two.t.engine.give_up_running();
    two.t.engine.save_rest(Duration::from_secs(2)).await;

    assert_all_goes_at_the_next_start(&two, &title).await;
}

#[tokio::test(start_paused = true)]
async fn an_upgrade_keeps_its_copy_until_the_account_changes() {
    for is_logout in [true, false] {
        let two = Two::new().await;
        let title = two.t.story(NOT_IN_A_PULL_REQUEST).title;
        let folder = two.t.dir.path();
        let store = open_next(&database(&two.t.dir));
        let ports = two.switch.ports();
        let engine = Engine::with_pause(ports, store, false, Duration::ZERO);
        engine.saved().await;
        let copy = folder.join("data.db.before-v12");
        assert!(copy.exists() && files_hold(folder, &title));
        assert!(engine.subscribe().borrow().stories.is_empty());

        if is_logout {
            engine.logged_out(Service::Jira);
        } else {
            two.change();
            engine.login_changed(Service::Jira);
        }
        engine.saved().await;

        assert!(!copy.exists() && !files_hold(folder, &title));
    }
}

/// Nobody knows whose board it was, but an older version can still need the log.
#[tokio::test(start_paused = true)]
async fn the_first_start_with_accounts_keeps_the_copy_without_its_board() {
    let two = Two::new().await;
    let dir = tempfile::tempdir().expect("temp dir");
    save_without_account(&database(&dir));
    assert!(files_hold(dir.path(), TITLE));
    let ports = two.switch.ports();

    let engine = Engine::with_pause(ports, open_store(&dir), false, Duration::ZERO);
    engine.saved().await;

    assert!(!files_hold(dir.path(), TITLE));
    let copy = dir.path().join("data.db.before-v11");
    assert!(copy.exists());

    engine.logged_out(Service::Jira);
    engine.saved().await;
    assert!(!copy.exists());
}

/// An engine after an upgrade, with the copy from before it. That one knows a
/// pull request with [`TITLE`].
async fn upgraded(t: &Setup) -> (Engine, PathBuf) {
    let without = of_demo(t).await;
    let mut data = without.clone();
    data.prs[0].title = TITLE.into();
    tell(t, data);
    t.engine.sync().await;
    t.engine.saved().await;
    let store = open_next(&database(&t.dir));
    let engine = Engine::with_pause(t.fake.ports(), store, false, Duration::ZERO);
    engine.saved().await;
    tell(t, without);
    (engine, t.dir.path().join("data.db.before-v12"))
}

#[tokio::test(start_paused = true)]
async fn after_a_github_logout_no_copy_holds_a_pull_request() {
    let t = synced_engine().await;
    let (engine, copy) = upgraded(&t).await;
    assert!(copy.exists() && files_hold(t.dir.path(), TITLE));

    engine.logged_out(Service::Github);
    engine.saved().await;

    assert!(copy.exists(), "an older version may need the rest");
    assert!(!files_hold(t.dir.path(), TITLE));
}

/// The new login has something to save too, and that is no reason to forget it.
#[tokio::test(start_paused = true)]
async fn a_copy_that_could_not_be_cleaned_is_cleaned_after_the_next_login() {
    let t = synced_engine().await;
    let (engine, copy) = upgraded(&t).await;
    let in_the_way = t.dir.path().join("data.db.before-v12-wal");
    std::fs::create_dir(&in_the_way).expect("create");
    engine.logged_out(Service::Github);
    engine.saved().await;
    assert!(files_hold(t.dir.path(), TITLE), "it could not be cleaned");
    assert!(engine.subscribe().borrow().prs.is_empty());
    let problems = engine.subscribe().borrow().problems.clone();
    assert!(!problems.is_empty(), "the user has to know");

    std::fs::remove_dir(&in_the_way).expect("remove");
    engine.login_changed(Service::Github);
    engine.sync().await;
    engine.saved().await;

    assert!(copy.exists() && !files_hold(t.dir.path(), TITLE));
    let now = engine.subscribe().borrow().clone();
    assert!(!now.prs.is_empty(), "the ones of the new login stay");
    let store = open_next(&database(&t.dir));
    assert_eq!(store.load::<Pr>().expect("load").items.len(), now.prs.len());
}
