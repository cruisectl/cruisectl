//! What of the old board is still on the disk at the next start, and what of the
//! copies that upgrades left.

use std::path::Path;

use rusqlite::Connection;

use super::github::{of_demo, tell};
use super::login::{NOT_IN_A_PULL_REQUEST, Two, assert_empty};
use super::*;
use crate::ports::GitHubAsk;
use crate::store::mark_github;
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
        let copy = folder.join("data.db.before-v15");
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
    let copy = dir.path().join("data.db.before-v15");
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
    (engine, t.dir.path().join("data.db.before-v15"))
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

fn problems(engine: &Engine) -> String {
    engine.subscribe().borrow().problems.join(" ")
}

/// Something that keeps the copy from being opened.
fn in_the_way(copy: &Path) -> PathBuf {
    let file = PathBuf::from(format!("{}-wal", copy.display()));
    std::fs::create_dir(&file).expect("create");
    file
}

#[tokio::test(start_paused = true)]
async fn a_copy_that_could_not_be_cleaned_is_cleaned_after_the_next_login() {
    let t = synced_engine().await;
    let (engine, copy) = upgraded(&t).await;
    let in_the_way = in_the_way(&copy);
    engine.logged_out(Service::Github);
    engine.saved().await;
    assert!(engine.subscribe().borrow().prs.is_empty());
    assert!(files_hold(t.dir.path(), TITLE), "it could not be cleaned");
    let name = copy.display().to_string();
    assert!(problems(&engine).contains(&name), "{}", problems(&engine));

    engine.login_changed(Service::Github);
    engine.sync().await;
    engine.saved().await;
    let saved = || {
        let store = Connection::open(database(&t.dir)).expect("open");
        let sql = "SELECT count(*) FROM cache WHERE kind = 'pr'";
        store.query_row(sql, [], |row| row.get::<_, u32>(0))
    };
    let count = saved().expect("count");
    assert!(count > 0, "a copy is no reason not to save the new ones");
    assert!(problems(&engine).contains(&name), "{}", problems(&engine));

    std::fs::remove_dir(&in_the_way).expect("remove");
    engine.sync().await;
    engine.saved().await;

    assert!(copy.exists() && !files_hold(t.dir.path(), TITLE));
    assert_eq!(saved().expect("count"), count);
    assert_eq!(problems(&engine), "");
}

/// Also if nobody logs in again.
#[tokio::test(start_paused = true)]
async fn the_next_start_goes_on_with_a_copy_that_could_not_be_cleaned() {
    let t = synced_engine().await;
    let (engine, copy) = upgraded(&t).await;
    let in_the_way = in_the_way(&copy);
    engine.logged_out(Service::Github);
    engine.saved().await;
    let start = || {
        let store = open_next(&database(&t.dir));
        Engine::with_pause(t.fake.ports(), store, false, Duration::ZERO)
    };

    let second = start();
    second.saved().await;
    let name = copy.display().to_string();
    assert!(problems(&second).contains(&name), "{}", problems(&second));

    std::fs::remove_dir(&in_the_way).expect("remove");
    let third = start();
    third.saved().await;
    assert_eq!(problems(&third), "");
    assert!(copy.exists() && !files_hold(t.dir.path(), TITLE));
}

/// The engine was killed before it heard of the logout.
#[tokio::test(start_paused = true)]
async fn the_next_start_deletes_what_a_github_logout_did_not_get_to() {
    let t = synced_engine().await;
    let title = t.now().prs[0].title.clone();
    assert!(files_hold(t.dir.path(), &title));
    mark_github(&database(&t.dir)).expect("mark");
    let start = || Engine::with_pause(t.fake.ports(), open_store(&t.dir), false, Duration::ZERO);

    let second = start();
    assert!(second.subscribe().borrow().prs.is_empty());
    second.saved().await;
    assert!(!files_hold(t.dir.path(), &title));

    second.sync().await;
    second.saved().await;
    let third = start();
    assert!(!third.subscribe().borrow().prs.is_empty(), "only once");
}

#[tokio::test(start_paused = true)]
async fn a_save_that_waits_does_not_bring_back_what_a_logout_deletes() {
    let t = synced_engine().await;
    let title = t.now().prs[0].title.clone();
    t.engine.lock().save_github();

    t.engine.logged_out(Service::Github);
    t.engine.saved().await;

    assert!(!files_hold(t.dir.path(), &title));
}

/// From here on, somebody else is logged in to GitHub. Nobody logged out.
async fn become_someone_else(t: &Setup) {
    let mut data = of_demo(t).await;
    data.me.as_mut().expect("me").id = "U_sam".into();
    tell(t, data);
}

fn saved_github_ids(t: &Setup) -> Vec<String> {
    let store = Connection::open(database(&t.dir)).expect("open");
    let mut ids = store
        .prepare("SELECT id FROM cache WHERE kind = 'github_me'")
        .expect("prepare");
    let ids = ids.query_map([], |row| row.get(0)).expect("query");
    ids.map(|id| id.expect("read")).collect()
}

#[tokio::test(start_paused = true)]
async fn a_copy_keeps_its_pull_requests_until_another_person_logs_in_to_github() {
    let t = synced_engine().await;
    let (engine, copy) = upgraded(&t).await;
    engine.sync().await;
    engine.saved().await;
    engine.login_changed(Service::Github);
    engine.sync().await;
    engine.saved().await;
    assert!(files_hold(t.dir.path(), TITLE), "it is still the same user");

    become_someone_else(&t).await;
    engine.sync().await;
    engine.saved().await;

    assert!(copy.exists(), "an older version may need the rest");
    assert!(!files_hold(t.dir.path(), TITLE));
    assert_eq!(saved_github_ids(&t), ["U_sam"]);
    assert_eq!(problems(&engine), "");
}

/// The upgrade emptied the database, so only the copy knows whose it is.
#[tokio::test(start_paused = true)]
async fn another_person_can_log_in_to_github_before_the_first_sync_after_an_upgrade() {
    let t = synced_engine().await;
    let (engine, copy) = upgraded(&t).await;

    become_someone_else(&t).await;
    engine.sync().await;
    engine.saved().await;

    assert!(copy.exists() && !files_hold(t.dir.path(), TITLE));
    assert_eq!(saved_github_ids(&t), ["U_sam"]);
}

#[tokio::test(start_paused = true)]
async fn a_copy_of_another_person_that_could_not_be_cleaned_is_cleaned_later() {
    let t = synced_engine().await;
    let (engine, copy) = upgraded(&t).await;
    let in_the_way = in_the_way(&copy);
    become_someone_else(&t).await;
    engine.sync().await;
    engine.saved().await;
    let name = copy.display().to_string();
    assert!(problems(&engine).contains(&name), "{}", problems(&engine));
    assert_eq!(saved_github_ids(&t), ["U_sam"]);

    std::fs::remove_dir(&in_the_way).expect("remove");
    let store = open_next(&database(&t.dir));
    let again = Engine::with_pause(t.fake.ports(), store, false, Duration::ZERO);
    again.saved().await;

    assert!(copy.exists() && !files_hold(t.dir.path(), TITLE));
    assert_eq!(saved_github_ids(&t), ["U_sam"]);
}

/// The new login is there before the disk got to the logout.
#[tokio::test(start_paused = true)]
async fn a_quick_login_after_a_github_logout_does_not_keep_the_old_pull_requests() {
    let t = synced_engine().await;
    let (engine, copy) = upgraded(&t).await;
    let fetched = t.fake.ports().github.fetch(&GitHubAsk::default()).await;

    {
        let mut state = engine.lock();
        state.empty_github();
        state.take_github(&GitHubAsk::default(), fetched, &[]);
    }
    engine.saved().await;

    assert!(copy.exists() && !files_hold(t.dir.path(), TITLE));
    assert_eq!(saved_github_ids(&t).len(), 1);
}

/// The copies had a problem before, and another answer comes before the disk got to
/// the one that names the new person.
#[tokio::test(start_paused = true)]
async fn a_quick_second_answer_does_not_keep_the_pull_requests_of_another_person() {
    let t = synced_engine().await;
    let (engine, copy) = upgraded(&t).await;
    let clean = of_demo(&t).await;
    let mut old = clean.clone();
    old.prs[0].title = TITLE.into();
    let in_the_way = in_the_way(&copy);
    tell(&t, old);
    engine.sync().await;
    engine.saved().await;
    assert!(!problems(&engine).is_empty());
    std::fs::remove_dir(&in_the_way).expect("remove");
    tell(&t, clean);
    become_someone_else(&t).await;
    let github = t.fake.ports().github;
    let ask = GitHubAsk::default();
    let answers = [github.fetch(&ask).await, github.fetch(&ask).await];

    {
        let mut state = engine.lock();
        for answer in answers {
            state.take_github(&ask, answer, &[]);
        }
    }
    engine.saved().await;

    assert!(!files_hold(t.dir.path(), TITLE));
    assert_eq!(saved_github_ids(&t), ["U_sam"]);
}
