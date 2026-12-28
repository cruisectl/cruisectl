//! Crashes and full disks.

use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Write as _};
use std::panic::{AssertUnwindSafe, catch_unwind};

use super::*;
use crate::domain::StoryKey;
use crate::domain::noticed::NoticedId;
use crate::domain::noticed::NoticedPart;

pub(super) type Write = fn(&mut File, &[u8]) -> io::Result<()>;
pub(super) type Rename = fn(&Path, &Path) -> io::Result<()>;

pub(super) fn half(file: &mut File, bytes: &[u8]) -> io::Result<()> {
    file.write_all(&bytes[..bytes.len() / 2])
}

pub(super) fn write_all(file: &mut File, bytes: &[u8]) -> io::Result<()> {
    file.write_all(bytes)
}

fn full(file: &mut File, bytes: &[u8]) -> io::Result<()> {
    half(file, bytes)?;
    Err(io::ErrorKind::StorageFull.into())
}

/// Stops the save like a crash: nothing after it runs, but the lock is freed.
pub(super) fn crash(_: &Path, _: &Path) -> io::Result<()> {
    panic!("crashes on purpose")
}

pub(super) fn with_disk(store: &DraftStore, disk: Disk) -> DraftStore {
    DraftStore {
        disk,
        ..store.clone()
    }
}

pub(super) fn save_and_crash(store: &DraftStore, draft: &Draft, write: Write) {
    let rename = crash;
    let crashing = with_disk(
        store,
        Disk {
            write,
            rename,
            ..store.disk
        },
    );
    let crashed = catch_unwind(AssertUnwindSafe(|| crashing.save(draft)));
    assert!(crashed.is_err());
}

#[test]
fn a_draft_survives_a_crash() {
    let home = Home::new();
    let store = home.store("work");
    let old = save(&store, &draft("old"));

    for write in [half, write_all] {
        save_and_crash(&store, &with_text(&old, "new"), write);

        let found = home.store("work").all().expect("lists");
        assert!(found.drafts.contains(&old));
    }

    let new = save(&store, &with_text(&old, "newer"));
    assert!(store.all().expect("lists").drafts.contains(&new));
}

#[test]
fn a_full_disk_keeps_the_old_draft() {
    let home = Home::new();
    let store = home.store("work");
    let old = save(&store, &draft("old"));
    let new = with_text(&old, "new");
    let no_space = with_disk(
        &store,
        Disk {
            write: full,
            ..store.disk
        },
    );

    let error = no_space.save(&new).expect_err("fails").to_string();

    let folder = store.folder.display().to_string();
    assert!(
        error.contains("no storage space") && error.contains(&folder),
        "{error}"
    );
    assert_eq!(all(&store), [old]);
    assert_eq!(files(&store).len(), 1, "nothing half is left");
    // And the next try works.
    let new = save(&store, &new);
    assert_eq!(all(&store), [new]);
}

/// The caller must not take the text off the screen then.
#[test]
fn text_that_could_not_be_kept_is_reported() {
    let home = Home::new();
    let store = home.store("work");
    let write = full;
    let disk = Disk {
        write,
        ..store.disk
    };
    let no_space = with_disk(&store, disk);
    let start = save(&store, &draft("start"));
    let theirs = save(&store, &with_text(&start, "theirs"));
    let first = save(&store, &sent(&draft("sent")));

    let stopped = no_space.save(&sent(&with_text(&start, "ours")));
    let here = no_space.created(&with_text(&first, "more"), first.mark);

    for (error, on_disk) in [(stopped.map(drop), &theirs), (here.map(drop), &first)] {
        let error = error.expect_err("fails");
        let message = error.to_string();
        assert!(
            message.contains("keep this window open") && message.contains("no storage space"),
            "{message}"
        );
        assert!(
            matches!(error, DraftError::NotKept { other: Some(other), .. } if *other == *on_disk)
        );
    }
    assert_eq!(all(&store), [first, theirs]);
}

#[test]
fn a_rename_that_fails_keeps_the_old_draft() {
    let home = Home::new();
    let store = home.store("work");
    let old = save(&store, &draft("old"));
    let rename = |_: &Path, _: &Path| Err(io::ErrorKind::PermissionDenied.into());

    let failing = Disk {
        rename,
        ..store.disk
    };
    let failed = with_disk(&store, failing).save(&with_text(&old, "new"));

    failed.expect_err("fails");
    assert_eq!(all(&store), [old]);
    assert_eq!(files(&store).len(), 1);
}

#[test]
fn a_folder_that_cannot_be_used_is_named() {
    let home = Home::new();
    let store = home.store("work");
    fs::create_dir_all(store.folder.parent().expect("parent")).expect("create");
    fs::write(&store.folder, "in the way").expect("write");
    let folder = store.folder.display().to_string();

    let saved = store.save(&draft("a")).expect_err("fails").to_string();
    let listed = store.all().expect_err("fails").to_string();

    assert!(saved.contains(&folder), "{saved}");
    assert!(listed.contains(&folder), "{listed}");
}

thread_local! {
    static SYNCED: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// A new folder is only safe once the one around it is on disk too.
#[test]
fn the_folder_around_a_new_folder_is_written_too() {
    let home = Home::new();
    let store = home.store("work");
    let disk = Disk {
        sync: |folder| {
            SYNCED.with_borrow_mut(|synced| synced.push(folder.to_path_buf()));
            Err(io::ErrorKind::Unsupported.into())
        },
        ..store.disk
    };
    let store = with_disk(&store, disk);
    let folder = store.folder.clone();
    let parent = folder.parent().expect("parent").to_path_buf();

    // A failure is only logged: the draft is there.
    let first = save(&store, &draft("a"));
    save(&store, &first);

    assert_eq!(SYNCED.take(), [parent, folder.clone(), folder]);
}

#[test]
fn a_draft_over_4_mb_is_refused_before_it_is_written() {
    let home = Home::new();
    let store = home.store("work");
    let old = save(&store, &draft("old"));

    let error = store.save(&with_text(&old, &"a".repeat(4 << 20)));

    assert!(matches!(error, Err(DraftError::TooLarge)), "{error:?}");
    assert_eq!(all(&store), std::slice::from_ref(&old));
    let nearly = save(&store, &with_text(&old, &"a".repeat((4 << 20) - 9_000)));
    assert_eq!(all(&store), [nearly]);
}

/// An older cruisectl would drop the notes of a draft, and nobody would link its story.
#[test]
fn older_versions_leave_new_drafts_alone_and_theirs_are_still_read() {
    let part = NoticedPart {
        notes: vec![NoticedId {
            step: Uuid::from_u128(1),
            nth: 2,
        }],
        stories: vec![StoryKey("PAY-142".into())],
    };
    for account in [None, Some(account()), Some(account_on_github())] {
        let home = Home::new();
        let store = home.store("work");
        let of_note = Draft {
            account,
            noticed: Some(part.clone()),
            ..draft("a")
        };
        save(&store, &of_note);
        let path = store.folder.join(format!("{}.json", of_note.id));
        let file = fs::read(&path).expect("read");
        let mut file: Value = serde_json::from_slice(&file).expect("JSON");
        assert_eq!(file["version"], 5);
        assert_eq!(all(&store)[0].noticed, Some(part.clone()));

        for older in [3, 4] {
            file["version"] = json!(older);
            let draft = file["draft"].as_object_mut().expect("a draft");
            draft.remove("noticed");
            fs::write(&path, file.to_string()).expect("write");
            assert_eq!(all(&store)[0].noticed, None);
        }
    }
}
