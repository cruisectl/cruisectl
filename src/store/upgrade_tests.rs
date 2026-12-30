//! Tests of upgrading the database and of the copy made before it.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use super::noticed::tests::{noticed, noticed_gaps, of_step};
use super::numbers::tests::work_records;
use super::rules::tests::{kept_comments, read};
use super::sample_tests::{saved_hints, saved_replies, saved_rules, saved_split};
use super::tests::{entry, mode, open_version_one, stories, story, version_one};
use super::works::tests::{notes, saved_ready, saved_works, step_lines};
use super::*;
use crate::domain::replies::Replies;
use crate::domain::{Answered, ProposedSplit, RemarkId, ReviewHints, samples};

/// Another migration, as a later version might add it.
const NEXT: &str = "CREATE TABLE extra (id INTEGER)";

#[test]
fn migration_keeps_data() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    version_one(&path);
    let longer = [MIGRATIONS[0], NEXT];

    let store = Store::open_with(&path, &longer).expect("upgrade");

    assert_eq!(stories(&store), [story("PAY-1")]);
    store
        .conn
        .execute("INSERT INTO extra VALUES (1)", [])
        .expect("new table");
    let backup = dir.path().join("data.db.before-v2");
    assert_eq!(mode(&backup), 0o600);
    let old = open_version_one(&backup).expect("the copy is still version 1");
    assert_eq!(stories(&old), [story("PAY-1")]);
}

/// The stories of version 1 had no status, but the log stays readable.
#[test]
fn version_two_empties_the_cache_but_not_the_log() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    version_one(&path);
    let mut store = open_version_one(&path).expect("open");
    store.append_log(&entry("moved")).expect("log");
    drop(store);

    let store = Store::open(&path).expect("upgrade");

    assert!(stories(&store).is_empty());
    assert_eq!(store.recent_log(5).expect("log").items, [entry("moved")]);
}

/// Nobody else has them, so nothing could bring them back.
#[test]
fn links_drafts_and_works_survive_the_migration() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let link = PrLink {
        pr: samples::pr_id(),
        story: None,
    };
    let answer = RemarkAnswer {
        pr: samples::pr_id(),
        remark: RemarkId("IC_1".into()),
        answer: Answered::Seen,
        at: samples::at(5),
        edited: None,
        by_agent: false,
    };
    let draft = samples::review_draft();
    let on_folder = samples::folder_notes();
    let mut store = Store::open(&path).expect("open");
    store.replace(&[story("PAY-1")]).expect("stories");
    store.save_link(&link).expect("link");
    store.save_answer(&answer).expect("answer");
    let both = [&draft, &on_folder].map(|draft| (draft.of.clone(), Some(draft.clone())));
    store.save_drafts(&both).expect("drafts");
    let look = samples::last_look();
    store.save_last_look(&look).expect("last look");
    let work = saved_works().remove(0);
    let (id, lines) = (work.work.id, step_lines());
    let finding = (NoteKind::Finding, notes().remove(0));
    let notes = [finding.clone()];
    let record = work_records().remove(0);
    store
        .save_work_with(&work, &lines, &notes, Some(&record), &of_step())
        .expect("work");
    let ready = saved_ready().remove(0);
    store.save_ready(&ready).expect("ready");
    store.save_queue(&[id]).expect("queue");
    store.save_said(&saved_hints()).expect("hints");
    store.save_said(&saved_replies()).expect("answers");
    store.save_said(&saved_split()).expect("split");
    // A logout is about Jira. The hints have words of its stories.
    store.forget_board(Copies::Delete).expect("forget");
    store.replace(&[story("PAY-1")]).expect("stories");
    assert_eq!(store.said::<ReviewHints>().expect("hints").items, []);
    assert_eq!(store.said::<Replies>().expect("answers").items, []);
    assert_eq!(store.said::<ProposedSplit>().expect("split").items, []);
    store.save_said(&saved_hints()).expect("hints");
    store.save_said(&saved_replies()).expect("answers");
    store.save_said(&saved_split()).expect("split");
    let comments = read(&kept_comments());
    store.keep_comments(&comments).expect("comments");
    for saved in saved_rules() {
        store.save_rules(&saved).expect("rules");
    }
    drop(store);

    let next = [MIGRATIONS, &["DELETE FROM cache WHERE kind <> 'account'"]].concat();
    let store = Store::open_with(&path, &next).expect("upgrade");

    assert_eq!(stories(&store), []);
    assert_eq!(store.links().expect("links").items, [link]);
    assert_eq!(store.answers().expect("answers").items, [answer]);
    assert_eq!(store.drafts().expect("drafts").items, [draft, on_folder]);
    assert_eq!(store.last_looks().expect("last looks").items, [look]);
    assert_eq!(
        store.said::<ReviewHints>().expect("hints").items,
        [saved_hints()]
    );
    let replies = store.said::<Replies>().expect("answers");
    assert_eq!(replies.items, [saved_replies()]);
    let splits = store.said::<ProposedSplit>().expect("split");
    assert_eq!(splits.items, [saved_split()]);
    assert_eq!(store.works().expect("works").items, [work]);
    assert_eq!(store.work_steps(id).expect("steps").items, lines);
    let findings = store.notes(NoteKind::Finding, id).expect("notes");
    assert_eq!(findings.items, [finding.1]);
    assert_eq!(store.ready_records().expect("ready").items, [ready]);
    assert_eq!(store.queue().expect("queue").items, [id]);
    assert_eq!(store.work_records().expect("records").items, [record]);
    assert_eq!(store.noticed().expect("noticed").items, noticed());
    let gaps = store.noticed_gaps().expect("gaps").items;
    assert_eq!(gaps, noticed_gaps()[..1]);
    let comments = store.kept_comments("a1", &samples::pr_id().repo);
    assert_eq!(comments.expect("comments").items.len(), 3);
    assert_eq!(store.rules().expect("rules").items, saved_rules());
}

#[test]
fn no_copy_is_made_without_an_upgrade() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");

    version_one(&path);
    version_one(&path);

    let names: Vec<_> = fs::read_dir(dir.path())
        .expect("list")
        .map(|file| file.expect("entry").file_name())
        .collect();
    assert_eq!(names, ["data.db"]);
}

#[test]
fn a_failed_migration_keeps_the_old_database() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    version_one(&path);
    let broken = [MIGRATIONS[0], NEXT, "NOT SQL"];

    let result = Store::open_with(&path, &broken);

    let error = result.expect_err("broken migration");
    assert!(matches!(error, StoreError::Migration { .. }), "{error}");
    let text = error.to_string();
    let start = format!("Could not update the database {}: ", path.display());
    assert!(text.starts_with(&start), "{text}");
    let end = "Your data is as before, and the version of cruisectl from before the update \
               still opens it. Please report this.";
    assert!(text.ends_with(end), "{text}");
    let store = open_version_one(&path).expect("still version 1");
    assert_eq!(stories(&store), [story("PAY-1")]);
}

#[test]
fn newer_database_is_refused() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let newer = [MIGRATIONS, &[NEXT]].concat();
    drop(Store::open_with(&path, &newer).expect("newer"));
    let before = fs::read(&path).expect("read");

    let error = Store::open(&path).expect_err("too new");

    assert_eq!(
        error.to_string(),
        "This database was made by a newer cruisectl. Please update."
    );
    assert_eq!(fs::read(&path).expect("read"), before);
}

#[test]
fn a_half_written_copy_does_not_block_the_upgrade() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    version_one(&path);
    let leftover = dir.path().join("data.db.before-v2.partial");
    fs::write(&leftover, "half a copy, not a database".repeat(200)).expect("write");

    let store = Store::open_with(&path, &[MIGRATIONS[0], NEXT]).expect("upgrade");

    assert_eq!(stories(&store), [story("PAY-1")]);
    assert!(!leftover.exists());
}

/// No file of an unfinished copy, including its WAL files.
fn assert_no_partial(dir: &Path) {
    for file in fs::read_dir(dir).expect("list") {
        let name = file.expect("entry").file_name();
        assert!(!name.to_string_lossy().contains(".partial"), "{name:?}");
    }
}

#[test]
fn a_later_upgrade_copies_the_current_data() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    version_one(&path);
    Store::open_with(&path, &[MIGRATIONS[0], "NOT SQL"]).expect_err("broken upgrade");
    let mut store = open_version_one(&path).expect("still version 1");
    store.replace(&[story("PAY-2")]).expect("more work");
    drop(store);

    drop(Store::open_with(&path, &[MIGRATIONS[0], NEXT]).expect("upgrade"));

    assert_no_partial(dir.path());
    let copy = open_version_one(&dir.path().join("data.db.before-v2")).expect("open the copy");
    assert_eq!(stories(&copy), [story("PAY-2")]);
}

#[test]
fn a_copy_that_does_not_hold_the_old_version_is_replaced() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let backup = dir.path().join("data.db.before-v2");
    version_one(&path);
    fs::write(&backup, "not a database".repeat(200)).expect("write");

    drop(Store::open_with(&path, &[MIGRATIONS[0], NEXT]).expect("upgrade"));

    let copy = open_version_one(&backup).expect("open the copy");
    assert_eq!(stories(&copy), [story("PAY-1")]);
}

#[test]
fn the_copy_holds_rows_that_are_only_in_the_wal_file() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    version_one(&path);
    let mut writer = open_version_one(&path).expect("open");
    writer
        .conn
        .execute_batch("PRAGMA wal_autocheckpoint = 0")
        .expect("no checkpoint");
    writer.replace(&[story("PAY-2")]).expect("save");
    let main_file_only = dir.path().join("main-file-only.db");
    fs::copy(&path, &main_file_only).expect("copy");
    let without_wal = open_version_one(&main_file_only).expect("open");
    assert_eq!(stories(&without_wal), [story("PAY-1")]);

    drop(Store::open_with(&path, &[MIGRATIONS[0], NEXT]).expect("upgrade"));

    let copy = open_version_one(&dir.path().join("data.db.before-v2")).expect("open");
    assert_eq!(stories(&copy), [story("PAY-2")]);
}

#[test]
fn upgraded_data_does_not_replace_a_good_copy() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let copy = dir.path().join("data.db.before-v2");
    version_one(&path);
    fs::copy(&path, &copy).expect("a good copy");
    let good = fs::read(&copy).expect("read");
    // Another process upgraded after this one had read version 1.
    let upgraded = Store::open_with(&path, &[MIGRATIONS[0], NEXT]).expect("upgrade");
    fs::write(&copy, &good).expect("restore the good copy");

    back_up(&upgraded.conn, &copy, 1).expect("discard the new copy");

    assert_eq!(fs::read(&copy).expect("read"), good);
    assert_no_partial(dir.path());
}

#[test]
fn a_failed_backup_leaves_no_partial_copy() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("source.db");
    // Without WAL, an exclusive lock also stops the reader that copies.
    let source = Connection::open(&path).expect("open");
    source.execute_batch("CREATE TABLE t (x)").expect("table");
    source.busy_timeout(Duration::ZERO).expect("no waiting");
    let other = Connection::open(&path).expect("open again");
    other.execute_batch("BEGIN EXCLUSIVE").expect("lock");

    let error = back_up(&source, &dir.path().join("copy"), 0).expect_err("locked");

    assert!(matches!(error, StoreError::Database(_)), "{error}");
    assert_no_partial(dir.path());
}

#[test]
fn a_copy_that_cannot_be_renamed_is_removed() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    version_one(&path);
    let target = dir.path().join("data.db.before-v2");
    fs::create_dir(&target).expect("a folder in the way");
    let store = open_version_one(&path).expect("open");

    let error = back_up(&store.conn, &target, 1).expect_err("cannot rename");

    assert!(matches!(error, StoreError::File { .. }), "{error}");
    assert_no_partial(dir.path());
}

/// Which database the test below upgrades.
const FULL: &str = "CRUISECTL_TEST_FULL_DISK";

/// A limit for the size of files does the same as a full disk. It holds for a whole
/// process, so the upgrade runs in one of its own.
#[test]
fn a_full_disk_while_copying_changes_nothing() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let mut store = open_version_one(&path).expect("open");
    let many: Vec<_> = (0..2000).map(|id| story(&format!("PAY-{id}"))).collect();
    store.replace(&many).expect("save");
    drop(store);
    let before = fs::read(&path).expect("read");
    assert!(before.len() > 2 * 128 * 512);
    let (_, tests) = module_path!().split_once("::").expect("a module");

    let output = Command::new("sh")
        .args(["-c", r#"trap '' XFSZ; ulimit -f 128; exec "$0" "$@""#])
        .arg(std::env::current_exe().expect("this program"))
        .args(["--exact", "--ignored", "--test-threads=1"])
        .arg(format!("{tests}::upgrades_on_a_full_disk"))
        .env(FULL, &path)
        .output()
        .expect("should run");

    let said = String::from_utf8_lossy(&output.stdout);
    assert!(said.contains(" 1 passed"), "{said}");
    assert_eq!(fs::read(&path).expect("read"), before);
    assert!(!dir.path().join("data.db.before-v2").exists());
    assert_no_partial(dir.path());
    let store = open_version_one(&path).expect("still version 1");
    assert_eq!(stories(&store).len(), many.len());
}

#[test]
#[ignore = "another test runs it with a limit"]
fn upgrades_on_a_full_disk() {
    let path = std::env::var_os(FULL).expect("a database");
    let error = Store::open_with(Path::new(&path), &[MIGRATIONS[0], NEXT]).expect_err("full");
    assert!(matches!(error, StoreError::Open { .. }), "{error}");
}
