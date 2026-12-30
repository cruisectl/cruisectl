//! What is left of a board in the files after it was deleted.

use std::fs::{self, OpenOptions};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use super::cache::ACCOUNT_KIND;
use super::rules::tests::{kept_comments, read};
use super::sample_tests::{saved_hints, saved_replies, saved_rules, saved_split};
use super::tests::{entry, meta, story, temp_store};
use super::*;
use crate::domain::replies::Proposed;
use crate::domain::review;
use crate::domain::samples::{alex, pr_id};
use crate::domain::{Person, Pr, Repo, Run, Story, StoryKey, samples};

pub const TITLE: &str = "A title that nobody else may read";

/// Whether any file in the folder has this text.
pub fn files_hold(folder: &Path, text: &str) -> bool {
    let files = fs::read_dir(folder).expect("list");
    files.map(|file| file.expect("entry").path()).any(|file| {
        let bytes = fs::read(&file).unwrap_or_default();
        bytes
            .windows(text.len())
            .any(|part| part == text.as_bytes())
    })
}

/// Enough for several pages, also of the kind for long texts.
fn board() -> Vec<Story> {
    let story = |number: usize| Story {
        title: TITLE.into(),
        description: TITLE.repeat(number),
        ..story(&format!("PAY-{number}"))
    };
    (1..200).map(story).collect()
}

#[test]
fn nothing_of_a_deleted_board_stays_in_the_files() {
    let (dir, mut store) = temp_store();
    store.append_log(&entry("moved")).expect("log");
    store.save_board(&meta(), &[], &board()).expect("save");
    store.save_board(&meta(), &[], &board()[..9]).expect("save");
    assert!(files_hold(dir.path(), TITLE));

    store.forget_board(Copies::Delete).expect("forget");

    assert!(!files_hold(dir.path(), TITLE), "while the store is open");
    assert_eq!(store.recent_log(9).expect("log").items.len(), 1);
    drop(store);
    assert!(!files_hold(dir.path(), TITLE));
}

#[test]
fn the_copies_from_before_an_upgrade_go_as_well() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    for version in 2..MIGRATIONS.len() {
        let mut store = Store::open_with(&path, &MIGRATIONS[..version]).expect("open");
        store.replace(&board()).expect("save");
    }
    let mut store = Store::open(&path).expect("upgrade");
    fs::write(suffixed(&path, ".before-v3.partial"), TITLE).expect("write");
    assert!(files_hold(dir.path(), TITLE));

    store.forget_board(Copies::Delete).expect("forget");

    assert!(!files_hold(dir.path(), TITLE));
}

/// Another program can still read what was there when it began.
#[test]
fn with_a_reader_the_rest_goes_at_the_next_save() {
    let (dir, mut store) = temp_store();
    store.save_board(&meta(), &[], &board()).expect("save");
    let reader = Connection::open(dir.path().join("data.db")).expect("open");
    let sql = "BEGIN; SELECT count(*) FROM cache";
    reader.execute_batch(sql).expect("read");

    store.forget_board(Copies::Delete).expect("forget");

    assert!(files_hold(dir.path(), TITLE), "the reader needs it");
    drop(reader);
    store.save_board(&meta(), &[], &[]).expect("save");
    assert!(!files_hold(dir.path(), TITLE));
}

#[test]
fn a_board_that_could_not_be_deleted_goes_at_the_next_save() {
    let (dir, mut store) = temp_store();
    store.save_board(&meta(), &[], &board()).expect("save");
    let writer = Connection::open(dir.path().join("data.db")).expect("open");
    writer.execute_batch("BEGIN IMMEDIATE").expect("lock");

    let error = store
        .forget_board(Copies::Delete)
        .expect_err("it is locked");

    assert!(error.is_locked(), "{error}");
    drop(writer);
    store.save_board(&meta(), &[], &[]).expect("save");
    assert!(!files_hold(dir.path(), TITLE));
}

/// Such as after the engine was killed.
#[test]
fn the_next_start_cleans_up_what_is_left() {
    let (dir, mut store) = temp_store();
    store.save_board(&meta(), &[], &board()).expect("save");
    let path = dir.path().join("data.db");
    let reader = Connection::open(&path).expect("open");
    reader
        .execute_batch("BEGIN; SELECT count(*) FROM cache")
        .expect("read");
    store.forget_board(Copies::Delete).expect("forget");
    // Without a last look at the files, as if it had been killed.
    std::mem::forget(store);
    drop(reader);
    assert!(files_hold(dir.path(), TITLE));

    let _store = Store::open(&path).expect("open");

    assert!(!files_hold(dir.path(), TITLE));
}

/// Another migration that empties the cache, as a later version might add it.
pub fn open_next(path: &Path) -> Store {
    let next = "DELETE FROM cache WHERE kind <> 'account'";
    Store::open_with(path, &[MIGRATIONS, &[next]].concat()).expect("upgrade")
}

/// A database from before the board had an account.
pub fn save_without_account(path: &Path) {
    let mut old = Store::open_with(path, &MIGRATIONS[..3]).expect("open");
    old.replace(&board()).expect("save");
    old.append_log(&entry("moved")).expect("log");
}

/// Only an older version can still need it.
#[test]
fn of_a_copy_only_the_board_can_go() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    save_without_account(&path);
    fs::write(suffixed(&path, ".before-v2"), "no database".repeat(200)).expect("write");
    let mut store = Store::open(&path).expect("upgrade");

    store.forget_board(Copies::KeepLog).expect("forget");

    assert!(!files_hold(dir.path(), TITLE));
    assert!(!suffixed(&path, ".before-v2").exists(), "it helps nobody");
    let copy = suffixed(&path, &format!(".before-v{}", MIGRATIONS.len()));
    let old = Store::open_with(&copy, &MIGRATIONS[..3]).expect("open the copy");
    assert_eq!(old.recent_log(9).expect("log").items, [entry("moved")]);
}

/// Otherwise nobody knows whose data the next upgrade leaves.
#[test]
fn every_later_migration_keeps_the_account() {
    for sql in &MIGRATIONS[4..] {
        let empties = sql.contains("DELETE FROM cache");
        let keeps = ["kind <> 'account'", "kind = 'session'", "kind = 'run'"];
        assert!(!empties || keeps.iter().any(|x| sql.contains(x)), "{sql}");
    }
}

#[test]
fn nothing_that_github_told_stays_in_the_files() {
    let (dir, mut store) = temp_store();
    let pr = Pr {
        title: TITLE.into(),
        ..samples::pr()
    };
    store.replace(&[pr]).expect("save");
    assert!(files_hold(dir.path(), TITLE));

    store.forget_github().expect("forget");

    assert!(!files_hold(dir.path(), TITLE), "while the store is open");
}

/// The store after an upgrade. A pull request with [`TITLE`] is still in it and
/// in the copy from before.
fn with_a_pr_in_a_copy(path: &Path) -> Store {
    let prs = [Pr {
        title: TITLE.into(),
        ..samples::pr()
    }];
    let mut store = Store::open(path).expect("open");
    store.replace(&prs).expect("save");
    drop(store);
    let mut store = open_next(path);
    store.replace(&prs).expect("save");
    store
}

/// The copy that [`with_a_pr_in_a_copy`] made.
fn copy_of(path: &Path) -> PathBuf {
    suffixed(path, &format!(".before-v{}", MIGRATIONS.len() + 1))
}

/// What of a logout is still to be done, as the next start sees it.
fn left_for_the_next_start(path: &Path) -> Option<OldGitHub> {
    open_next(path).old_github()
}

fn pr_titles(store: &Store) -> Vec<String> {
    let loaded = store.load::<Pr>().expect("load");
    loaded.items.into_iter().map(|pr| pr.title).collect()
}

#[test]
fn copies_that_can_not_be_cleaned_are_named_and_do_not_keep_the_others() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let mut store = with_a_pr_in_a_copy(&path);
    let broken = ["2", "3"].map(|number| suffixed(&path, &format!(".before-v{number}")));
    for copy in &broken {
        fs::create_dir(copy).expect("create");
    }
    assert!(files_hold(dir.path(), TITLE));

    let error = store.forget_github().expect_err("the user has to know");

    let text = error.to_string();
    for copy in &broken {
        assert!(text.contains(&format!("{}, ", copy.display())), "{text}");
    }
    assert!(!files_hold(dir.path(), TITLE));
    for copy in &broken {
        fs::remove_dir(copy).expect("remove");
    }
    store.finish_github_logout().expect("finish");
}

/// Its rows go too, but only the end of the other program empties its WAL file.
#[test]
fn a_copy_that_is_in_use_stays_and_is_cleaned_later() {
    let dir = tempfile::tempdir().expect("temp dir");
    for sql in ["BEGIN; SELECT count(*) FROM cache", "BEGIN IMMEDIATE"] {
        let path = dir.path().join("data.db");
        let mut store = with_a_pr_in_a_copy(&path);
        let other = Connection::open(copy_of(&path)).expect("open");
        other.execute_batch(sql).expect("use");
        let start = Instant::now();

        let error = store.forget_github().expect_err("it is in use");

        assert!(start.elapsed() < Duration::from_secs(4), "others wait too");
        let text = error.to_string();
        let name = copy_of(&path).display().to_string();
        assert!(text.contains(&name) && !text.contains("Restart"), "{text}");
        assert!(!error.is_locked(), "nobody has to wait for it");
        assert!(copy_of(&path).exists(), "{sql}");
        drop(store);
        drop(other);
        let mut store = open_next(&path);
        assert_eq!(store.old_github(), Some(OldGitHub::Copies));
        store.finish_github_logout().expect("finish");
        assert!(!files_hold(dir.path(), TITLE), "{sql}");
        assert!(copy_of(&path).exists(), "{sql}");
        assert_eq!(left_for_the_next_start(&path), None);
        fs::remove_file(&path).expect("remove");
        fs::remove_file(copy_of(&path)).expect("remove");
    }
}

#[test]
fn the_board_in_a_copy_that_is_in_use_keeps_the_log() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    save_without_account(&path);
    let mut store = Store::open(&path).expect("upgrade");
    let copy = suffixed(&path, &format!(".before-v{}", MIGRATIONS.len()));
    let reader = Connection::open(&copy).expect("open");
    let sql = "BEGIN; SELECT count(*) FROM cache";
    reader.execute_batch(sql).expect("read");

    store
        .forget_board(Copies::KeepLog)
        .expect_err("it is in use");

    assert!(copy.exists());
    drop(reader);
    store.save_board(&meta(), &[], &[]).expect("save");
    assert!(copy.exists() && !files_hold(dir.path(), TITLE));
}

/// The user's own rows in it can still be fine.
#[test]
fn a_damaged_copy_is_named_and_stays() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let mut store = with_a_pr_in_a_copy(&path);
    let copy = copy_of(&path);
    let conn = Connection::open(&copy).expect("open");
    let of = |sql: &str| {
        let number: rusqlite::Result<u32> = conn.query_row(sql, [], |row| row.get(0));
        u64::from(number.expect("a number"))
    };
    let page = of("SELECT rootpage FROM sqlite_schema WHERE name = 'cache'");
    let size = of("PRAGMA page_size");
    drop(conn);
    let file = OpenOptions::new().write(true).open(&copy).expect("open");
    file.write_all_at(&[0xff; 64], (page - 1) * size)
        .expect("damage");

    let error = store.forget_github().expect_err("the user has to know");

    let text = error.to_string();
    assert!(text.contains(&copy.display().to_string()), "{text}");
    assert!(copy.exists());
}

/// Such as after a stop while the copy was deleted.
#[test]
fn a_wal_file_without_its_copy_goes() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let mut store = Store::open(&path).expect("open");
    fs::write(suffixed(&path, ".before-v3-wal"), TITLE).expect("write");

    store.forget_github().expect("forget");

    assert!(!files_hold(dir.path(), TITLE));
}

/// It is there before anything is deleted, so a stop at any moment loses nothing.
#[test]
fn a_github_logout_that_could_not_begin_is_left_for_the_next_start() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let mut store = with_a_pr_in_a_copy(&path);
    let writer = Connection::open(&path).expect("open");
    writer.execute_batch("BEGIN IMMEDIATE").expect("lock");

    let error = store.forget_github().expect_err("it is locked");

    assert!(error.is_locked(), "{error}");
    drop((writer, store));
    let mut store = open_next(&path);
    assert_eq!(store.old_github(), Some(OldGitHub::All));
    assert_eq!(pr_titles(&store), [TITLE]);
    store.finish_github_logout().expect("finish");
    assert!(!files_hold(dir.path(), TITLE));
    drop(store);
    assert_eq!(left_for_the_next_start(&path), None);
}

#[test]
fn what_a_new_login_saved_outlives_the_rest_of_a_logout() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    for is_locked in [true, false] {
        let mut store = with_a_pr_in_a_copy(&path);
        let broken = suffixed(&path, ".before-v2");
        fs::create_dir(&broken).expect("create");
        let other = Connection::open(&path).expect("open");
        if is_locked {
            other.execute_batch("BEGIN IMMEDIATE").expect("lock");
        }
        store.forget_github().expect_err("something is in the way");
        drop(other);
        let new = samples::pr();
        store
            .save_github(&[], &[], std::slice::from_ref(&new), &[])
            .expect("save");
        drop(store);
        fs::remove_dir(&broken).expect("remove");

        let mut store = open_next(&path);
        assert_eq!(store.old_github(), Some(OldGitHub::Copies));
        store.finish_github_logout().expect("finish");

        assert_eq!(pr_titles(&store), [new.title]);
        assert!(!files_hold(dir.path(), TITLE), "{is_locked}");
        drop(store);
        assert_eq!(left_for_the_next_start(&path), None);
        fs::remove_file(&path).expect("remove");
        fs::remove_file(copy_of(&path)).expect("remove");
    }
}

/// The user is still logged in to Jira, and an older version may need the rest.
#[test]
fn of_a_copy_only_what_github_told_can_go() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let pr = samples::pr();
    let link = PrLink {
        pr: pr.id.clone(),
        story: None,
    };
    let mut old = Store::open(&path).expect("open");
    old.replace(&[samples::alex()]).expect("save");
    old.replace(&[samples::repo()]).expect("save");
    old.replace(&[Pr {
        title: TITLE.into(),
        ..pr
    }])
    .expect("save");
    old.replace(&[samples::run()]).expect("save");
    old.save_board(&meta(), &[], &[story("PAY-1")])
        .expect("save");
    old.save_link(&link).expect("save");
    old.append_log(&entry("moved")).expect("log");
    drop(old);
    let mut store = open_next(&path);
    let broken = suffixed(&path, ".before-v2");
    fs::write(&broken, "no database".repeat(200)).expect("write");
    fs::write(suffixed(&path, ".before-v3.partial"), TITLE).expect("write");
    assert!(files_hold(dir.path(), TITLE));

    store.forget_github().expect("forget");

    assert!(!files_hold(dir.path(), TITLE), "while the store is open");
    assert!(!broken.exists(), "nobody knows what it holds");
    let copy = Store::open(&copy_of(&path)).expect("open the copy");
    assert_eq!(copy.load::<Person>().expect("load").items, []);
    assert_eq!(copy.load::<Repo>().expect("load").items, []);
    assert_eq!(copy.load::<Pr>().expect("load").items, []);
    assert_eq!(copy.load::<Run>().expect("load").items, []);
    assert_eq!(copy.load_meta().expect("load"), Some(meta()));
    assert_eq!(copy.load::<Story>().expect("load").items, [story("PAY-1")]);
    assert_eq!(copy.links().expect("links").items, [link]);
    assert_eq!(copy.recent_log(9).expect("log").items, [entry("moved")]);
}

/// An upgrade empties the database, and then only the copy knows that they were issues.
#[test]
fn with_what_github_told_the_issues_in_a_copy_go() {
    for (account, goes) in [
        (Some(samples::account_on_github()), true),
        (Some(samples::account()), false),
        (None, false),
    ] {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("data.db");
        let board = Meta { account, ..meta() };
        let one = Story {
            title: TITLE.into(),
            ..story("PAY-1")
        };
        let mut old = Store::open(&path).expect("open");
        old.save_board(&board, &[], &[one]).expect("save");
        old.append_log(&entry("moved")).expect("log");
        drop(old);
        let mut store = open_next(&path);
        store.conn.execute("DELETE FROM cache", []).expect("empty");
        store.empty_wal().expect("empty");

        store.forget_github().expect("forget");

        assert_eq!(files_hold(dir.path(), TITLE), !goes);
        let copy = Store::open(&copy_of(&path)).expect("open the copy");
        let stories = copy.load::<Story>().expect("load").items;
        assert_eq!(stories.is_empty(), goes);
        assert_eq!(
            copy.load_account().expect("load").is_none(),
            goes || board.account.is_none()
        );
        assert_eq!(copy.recent_log(9).expect("log").items, [entry("moved")]);
    }
}

/// It is from a version that nobody here knows.
#[test]
fn a_copy_that_does_not_say_whose_board_it_has_keeps_none_after_a_logout() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let one = Story {
        title: TITLE.into(),
        ..story("PAY-1")
    };
    let mut old = Store::open(&path).expect("open");
    old.save_board(&meta(), &[], &[one]).expect("save");
    let sql = "UPDATE cache SET json = '{}' WHERE kind = ?1";
    assert_eq!(old.conn.execute(sql, [ACCOUNT_KIND]).expect("edit"), 1);
    drop(old);
    let mut store = open_next(&path);

    store.forget_github().expect("forget");

    let copy = Store::open(&copy_of(&path)).expect("open the copy");
    assert!(copy.load::<Story>().expect("load").items.is_empty());
}

fn person(id: &str) -> Person {
    Person {
        id: id.into(),
        name: "Alex".into(),
    }
}

/// What GitHub told `U_alex`, in the database and in a copy, if they know it.
fn of_alex(path: &Path, is_known: [bool; 2]) -> Store {
    let prs = [Pr {
        title: TITLE.into(),
        ..samples::pr()
    }];
    let alex = [person("U_alex")];
    let save = |store: &mut Store, is_known: bool| {
        let me = if is_known { alex.as_slice() } else { &[] };
        store.save_github(me, &[], &prs, &[]).expect("save");
    };
    save(&mut Store::open(path).expect("open"), is_known[0]);
    let mut store = open_next(path);
    save(&mut store, is_known[1]);
    store
}

#[test]
fn what_github_told_the_same_person_stays() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let mut store = of_alex(&path, [true, true]);
    let made = set_date(&copy_of(&path), 1_000_000_000);

    let forgot = store.forget_github_of_others(&person("U_alex"));

    forgot.expect("look");
    assert_eq!(pr_titles(&store), [TITLE]);
    assert_eq!(store.old_github(), None);
    drop(store);
    let about = fs::metadata(copy_of(&path)).expect("a copy");
    let date = about.modified().expect("a date");
    assert_eq!(date, made, "the way back goes by it");
    let copy = Store::open(&copy_of(&path)).expect("open");
    assert_eq!(pr_titles(&copy), [TITLE]);
}

/// Either the database or its copy is enough, also if nobody knows whose it is.
#[test]
fn what_github_told_somebody_else_goes_everywhere() {
    let cases = [
        ("U_sam", [true, true]),
        ("U_alex", [false, true]),
        ("U_alex", [true, false]),
    ];
    for (me, is_known) in cases {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("data.db");
        let mut store = of_alex(&path, is_known);

        let forgot = store.forget_github_of_others(&person(me));

        forgot.expect("forget");
        assert!(!files_hold(dir.path(), TITLE), "{me} {is_known:?}");
        assert!(copy_of(&path).exists());
        assert_eq!(store.old_github(), None);
    }
}

#[test]
fn what_is_left_beside_a_copy_that_is_gone_goes_without_the_rest() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let mut store = of_alex(&path, [true, true]);
    let left = suffixed(&path, ".before-v2-wal");
    fs::write(&left, "of somebody else").expect("write");

    let forgot = store.forget_github_of_others(&person("U_alex"));

    forgot.expect("look");
    assert!(!left.exists());
    assert_eq!(pr_titles(&store), [TITLE]);
}

/// Nobody can tell whose it is, so the user hears of it, and a later sync goes on.
#[test]
fn a_copy_that_can_not_be_read_counts_as_somebody_elses() {
    for broken in [".before-v2", ".before-v2.partial"] {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("data.db");
        let mut store = of_alex(&path, [true, true]);
        let broken = suffixed(&path, broken);
        fs::create_dir(&broken).expect("create");

        let error = store.forget_github_of_others(&person("U_alex"));

        let text = error.expect_err("the user has to know").to_string();
        assert!(text.contains(&broken.display().to_string()), "{text}");
        assert_eq!(store.old_github(), Some(OldGitHub::Copies));
    }
}

/// All other saves wait for the look too.
#[test]
fn a_look_does_not_wait_long_for_a_locked_copy() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let mut store = of_alex(&path, [true, true]);
    let other = Connection::open(copy_of(&path)).expect("open");
    let lock = "PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE";
    other.execute_batch(lock).expect("lock");
    let start = Instant::now();

    let error = store.forget_github_of_others(&person("U_alex"));

    assert!(start.elapsed() < Duration::from_secs(4), "others wait too");
    assert!(matches!(error, Err(StoreError::CopyInUse { .. })));
}

/// A program that was killed leaves such a WAL file, and a look moves it into the copy.
#[test]
fn a_copy_that_was_only_looked_at_keeps_its_date() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let mut store = of_alex(&path, [true, true]);
    let copy = copy_of(&path);
    let wal = suffixed(&copy, "-wal");
    let [old_copy, old_wal] = ["copy", "wal"].map(|name| dir.path().join(name));
    let killed = Connection::open(&copy).expect("open");
    let write = "PRAGMA journal_mode = WAL; CREATE TABLE new (text TEXT)";
    killed.execute_batch(write).expect("write");
    fs::copy(&copy, &old_copy).expect("copy");
    fs::copy(&wal, &old_wal).expect("copy");
    drop(killed);
    fs::rename(&old_copy, &copy).expect("rename");
    fs::rename(&old_wal, &wal).expect("rename");
    let made = set_date(&copy, 1_000_000_000);

    let forgot = store.forget_github_of_others(&person("U_alex"));

    forgot.expect("look");
    assert!(!wal.exists(), "it is in the copy now");
    let date = copy.metadata().expect("metadata").modified();
    assert_eq!(date.expect("a date"), made);
}

/// Whoever went back to this version after an update can have copies that only newer
/// ones made.
#[test]
fn copies_of_newer_versions_are_not_left_out() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    drop(with_a_pr_in_a_copy(&path));
    let made = MIGRATIONS.len() + 1;
    let later = suffixed(&path, &format!(".before-v{}", made + 7));
    fs::rename(copy_of(&path), &later).expect("rename");
    let half = suffixed(&path, &format!(".before-v{}.partial", made + 8));
    fs::write(&half, TITLE).expect("write");
    let mut store = open_next(&path);

    store.forget_github().expect("forget");

    assert!(!files_hold(dir.path(), TITLE));
    assert!(later.exists() && !half.exists());
    store.forget_board(Copies::Delete).expect("forget");
    assert!(!later.exists());
}

fn set_date(copy: &Path, seconds: u64) -> SystemTime {
    let made = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
    let file = fs::File::options().append(true).open(copy).expect("open");
    file.set_modified(made).expect("change its date");
    made
}

/// It tells which copy is the newest.
#[test]
fn a_copy_that_is_cleaned_keeps_its_date() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let mut store = with_a_pr_in_a_copy(&path);
    let made = set_date(&copy_of(&path), 1_000_000_000);

    store.forget_github().expect("forget");

    assert!(!files_hold(dir.path(), TITLE));
    let date = copy_of(&path).metadata().expect("metadata").modified();
    assert_eq!(date.expect("a date"), made);
}

/// Runs the command that this version shows for a newer database.
fn go_back(path: &Path) {
    let text = WayBack::find(path).to_string();
    let command = text.lines().last().expect("a command");
    let status = std::process::Command::new("sh")
        .args(["-c", command])
        .status();
    assert!(status.expect("a shell").success(), "{text}");
}

#[test]
fn going_back_after_a_logout_opens_the_right_copy_without_pull_requests() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let mut store = with_a_pr_in_a_copy(&path);
    // An older one with a higher number, as after going back once.
    let older = suffixed(&path, &format!(".before-v{}", MIGRATIONS.len() + 5));
    fs::copy(copy_of(&path), &older).expect("copy");
    let mut old = Store::open(&older).expect("open");
    old.replace(&[story("PAY-1")]).expect("save");
    drop(old);
    let mut newest = Store::open(&copy_of(&path)).expect("open");
    newest.replace(&[story("PAY-2")]).expect("save");
    drop(newest);
    set_date(&older, 1_000_000_000);
    set_date(&copy_of(&path), 1_000_000_060);

    store.forget_github().expect("forget");
    drop(store);
    go_back(&path);

    let store = Store::open(&path).expect("open");
    assert_eq!(store.load::<Story>().expect("load").items, [story("PAY-2")]);
    assert_eq!(store.load::<Pr>().expect("load").items, []);
}

/// The logout couldn't clean it, and then it becomes the database.
#[test]
fn going_back_to_a_copy_that_a_logout_did_not_get_to_goes_on_with_the_logout() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let mut store = with_a_pr_in_a_copy(&path);
    let writer = Connection::open(copy_of(&path)).expect("open");
    writer.execute_batch("BEGIN IMMEDIATE").expect("lock");
    store.forget_github().expect_err("it is locked");
    drop((store, writer));
    assert!(files_hold(dir.path(), TITLE));

    go_back(&path);

    let mut store = Store::open(&path).expect("open");
    store.finish_github_logout().expect("goes on");
    assert_eq!(store.load::<Pr>().expect("load").items, []);
    assert!(!files_hold(dir.path(), TITLE));
}

/// They have words of GitHub and of Jira.
#[test]
fn hints_about_pull_requests_go_with_either_logout() {
    goes_with_either_logout(|| {
        let mut hints = saved_hints();
        hints.told.said.summary = TITLE.into();
        hints
    });
}

#[test]
fn prepared_answers_go_with_either_logout() {
    goes_with_either_logout(|| {
        let mut replies = saved_replies();
        replies.told.said.proposals[0].what = Proposed::Reply(TITLE.into());
        replies
    });
}

#[test]
fn a_proposed_split_goes_with_either_logout() {
    goes_with_either_logout(|| {
        let mut split = saved_split();
        split.told.said.why = TITLE.into();
        split
    });
}

/// `said` has [`TITLE`] in it.
fn goes_with_either_logout<T: Said + PartialEq + std::fmt::Debug>(said: fn() -> SavedSaid<T>) {
    let logouts: [fn(&mut Store); 3] = [
        |store| store.forget_board(Copies::Delete).expect("log out"),
        |store| store.forget_board(Copies::KeepLog).expect("log out"),
        |store| store.forget_github().expect("log out"),
    ];
    for logout in logouts {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("data.db");
        let mut store = Store::open(&path).expect("open");
        store.save_said(&said()).expect("save");
        drop(store);
        let mut store = open_next(&path);
        store.save_said(&said()).expect("save");
        assert_eq!(store.said::<T>().expect("load").items, [said()]);
        assert!(copy_of(&path).exists());

        logout(&mut store);

        assert_eq!(store.said::<T>().expect("load").items, []);
        assert!(!files_hold(dir.path(), TITLE), "while the store is open");
        drop(store);
        assert!(!files_hold(dir.path(), TITLE));
    }
}

fn comments_of(whose: &str) -> CommentsOfPr {
    let mut comments = kept_comments();
    for comment in &mut comments {
        comment.words = review::Said::of(TITLE).expect("words");
    }
    CommentsOfPr {
        whose: whose.into(),
        ..read(&comments)
    }
}

fn known_comments(store: &Store, whose: &str) -> usize {
    let repo = pr_id().repo;
    let kept = store.kept_comments(whose, &repo).expect("load");
    let prs = store.commented_prs(whose, &repo).expect("load");
    assert_eq!(prs.items.is_empty(), kept.items.is_empty(), "both go");
    kept.items.len()
}

/// About a story that no pull request here names.
fn keeps_a_promise(store: &mut Store) {
    let story = (&StoryKey("OPS-9".into()), None);
    let now = samples::at(60);
    store.keep_promise(story, None, None, now).expect("keep");
}

#[test]
fn comments_of_reviews_go_with_a_logout_from_github() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let mut store = Store::open(&path).expect("open");
    store.keep_comments(&comments_of("a1")).expect("save");
    keeps_a_promise(&mut store);
    drop(store);
    let mut store = open_next(&path);
    assert_eq!(known_comments(&store, "a1"), 3);
    assert!(copy_of(&path).exists());

    store
        .forget_board(Copies::KeepLog)
        .expect("log out of Jira");
    assert_eq!(known_comments(&store, "a1"), 3);
    let in_copy = || {
        let copy = Connection::open(copy_of(&path)).expect("open");
        ["review_comments", "commented_prs", "promised_stories"].map(|table| {
            let sql = format!("SELECT count(*) FROM {table}");
            let count: i64 = copy.query_row(&sql, [], |row| row.get(0)).expect("count");
            count
        })
    };
    assert_eq!(in_copy(), [3, 1, 1]);

    store.forget_github().expect("log out");

    assert_eq!(known_comments(&store, "a1"), 0);
    assert_eq!(in_copy(), [0, 0, 0]);
    assert_eq!(store.promised_stories().expect("load"), []);
    assert!(!files_hold(dir.path(), TITLE), "while the store is open");
    drop(store);
    assert!(!files_hold(dir.path(), TITLE));
}

/// The disk failed at the logout, and then the data of the next login was saved.
#[test]
fn comments_go_too_if_new_data_takes_the_place_of_the_old() {
    let (_dir, mut store) = temp_store();
    store.keep_comments(&comments_of("a1")).expect("save");
    keeps_a_promise(&mut store);
    store.old_github = Some(OldGitHub::All);

    store.save_github(&[], &[], &[], &[]).expect("save");

    assert_eq!(known_comments(&store, "a1"), 0);
    assert_eq!(store.promised_stories().expect("load"), []);
}

#[test]
fn an_answer_about_a_suggested_setup_goes_too_if_new_data_takes_the_place_of_the_old() {
    let (_dir, mut store) = temp_store();
    let answer = SavedSetupAnswer::new("shop/pay", Some("npm ci".into()));
    store.save_setup_answer(&answer).expect("save");
    store.old_github = Some(OldGitHub::All);

    store.save_github(&[], &[], &[], &[]).expect("save");

    assert_eq!(store.load::<SavedSetupAnswer>().expect("load").items, []);
}

#[test]
fn what_the_tests_have_printed_goes_too_if_new_data_takes_the_place_of_the_old() {
    let (_dir, mut store) = temp_store();
    let run = SavedMainRun::new("shop/pay", String::new(), samples::last_run());
    store.save_main_run(&run).expect("save");
    store.old_github = Some(OldGitHub::All);

    store.save_github(&[], &[], &[], &[]).expect("save");

    assert_eq!(store.load::<SavedMainRun>().expect("load").items, []);
}

/// It has no table for them.
#[test]
fn an_older_copy_without_comments_is_still_the_same_users() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    // The comments came with the version after this one.
    let old = 15;
    let mut store = Store::open_with(&path, &MIGRATIONS[..old]).expect("open");
    store.replace(&[alex()]).expect("login");
    drop(store);
    let mut store = Store::open(&path).expect("upgrade");
    store.keep_comments(&comments_of(&alex().id)).expect("save");

    store.forget_github_of_others(&alex()).expect("nobody else");
    assert_eq!(known_comments(&store, &alex().id), 3);

    store.forget_github().expect("the copy can be cleaned");
    assert_eq!(store.old_github(), None);
}

/// An upgrade empties what tells who was logged in.
#[test]
fn comments_that_somebody_else_has_read_go_once_the_login_is_known() {
    let (_dir, mut store) = temp_store();
    let me = alex();
    store.keep_comments(&comments_of(&me.id)).expect("save");
    store.forget_github_of_others(&me).expect("nobody else");
    assert_eq!(known_comments(&store, &me.id), 3);

    store.keep_comments(&comments_of("b2")).expect("save");
    store.forget_github_of_others(&me).expect("forget");

    assert_eq!(known_comments(&store, "b2"), 0);
}

#[test]
fn what_is_known_about_pull_requests_without_comments_goes_with_them() {
    let (_dir, mut store) = temp_store();
    let without = CommentsOfPr {
        comments: Vec::new(),
        ..comments_of("b2")
    };
    store.keep_comments(&without).expect("save");
    let known = |store: &Store| {
        let known = store.commented_prs("b2", &pr_id().repo).expect("load");
        known.items.len()
    };
    assert_eq!(known(&store), 1);

    store.forget_github_of_others(&alex()).expect("forget");

    assert_eq!(known(&store), 0);
}

#[test]
fn suggested_rules_go_with_github_only() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let mut store = Store::open(&path).expect("open");
    let [saved, _] = saved_rules();
    store.save_rules(&saved).expect("save");
    drop(store);
    let mut store = open_next(&path);
    let words = "Find calls of Instant::now.";
    assert!(files_hold(&copy_of(&path).with_file_name(""), words));

    store
        .forget_board(Copies::KeepLog)
        .expect("log out of Jira");
    let me = Person {
        id: saved.whose.clone(),
        ..alex()
    };
    store.forget_github_of_others(&me).expect("nobody else");
    let kept = store.rules().expect("load").items;
    assert_eq!(kept, std::slice::from_ref(&saved));

    let other = Person {
        id: "b2".into(),
        ..alex()
    };
    store.forget_github_of_others(&other).expect("forget");
    assert_eq!(store.rules().expect("load").items, []);
    assert!(!files_hold(dir.path(), words), "also not in the copy");

    store.save_rules(&saved).expect("save");
    store.forget_github().expect("log out");
    assert_eq!(store.rules().expect("load").items, []);
}

/// They have words of GitHub, and copies from before an upgrade have them too.
#[test]
fn answers_about_a_suggested_setup_go_with_the_logout_from_github() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let answer = SavedSetupAnswer::new("shop/pay", Some(TITLE.into()));
    let mut store = Store::open(&path).expect("open");
    store.save_setup_answer(&answer).expect("save");
    drop(store);
    let mut store = open_next(&path);
    store.save_setup_answer(&answer).expect("save");
    store.forget_board(Copies::KeepLog).expect("log out");
    assert_eq!(
        store.load::<SavedSetupAnswer>().expect("load").items,
        [answer]
    );

    store.forget_github().expect("log out");

    assert_eq!(store.load::<SavedSetupAnswer>().expect("load").items, []);
    drop(store);
    assert!(!files_hold(dir.path(), TITLE));
}

/// Its output can have the code of the repo.
#[test]
fn the_last_run_of_the_tests_goes_with_the_logout_from_github() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let mut run = samples::last_run();
    run.tests.as_mut().expect("they ran").seen.output = TITLE.into();
    let run = SavedMainRun::new("shop/pay", String::new(), run);
    let mut store = Store::open(&path).expect("open");
    store.save_main_run(&run).expect("save");
    drop(store);
    // What an update keeps of the old file holds it too.
    let mut store = open_next(&path);
    store.save_main_run(&run).expect("save");
    store.forget_board(Copies::KeepLog).expect("log out");
    assert_eq!(store.load::<SavedMainRun>().expect("load").items, [run]);

    store.forget_github().expect("log out");

    assert_eq!(store.load::<SavedMainRun>().expect("load").items, []);
    drop(store);
    assert!(!files_hold(dir.path(), TITLE));
}
