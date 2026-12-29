use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

use tempfile::TempDir;

use super::super::json_folder::saved_if;
use super::*;
use crate::domain::samples::{account, account_on_github, audience, key};
use crate::paths::{Folders, Profile};

fn store() -> (TempDir, PostStore) {
    let dir = tempfile::tempdir().expect("a folder");
    let folder = |name: &str| dir.path().join(name);
    let folders = Folders {
        config: folder("config"),
        data: folder("data"),
        runtime: None,
        temp: folder("temp"),
    };
    let paths = Paths::in_folders(&folders, 501, &Profile::demo());
    let store = PostStore::new(&paths);
    (dir, store)
}

fn post(number: u128, text: &str) -> PostDraft {
    PostDraft {
        id: Uuid::from_u128(number),
        account: Some(account()),
        key: key(),
        kind: PostKind::Reply("7".into()),
        audience: Some(audience()),
        knows_readers: true,
        opened: Some(OpenedComment {
            text: "Before".into(),
            body: serde_json::json!({"type": "doc"}),
        }),
        input: PostInput {
            text: text.into(),
            ..PostInput::default()
        },
        version: Uuid::from_u128(8),
        mark: Uuid::from_u128(9),
        state: PostState::Refused("No.".into()),
        is_from_before: false,
        tries: vec![PostTry {
            mark: Uuid::from_u128(9),
            is_missing: true,
            input: PostInput::default(),
            first: Timestamp::UNIX_EPOCH,
            last: Timestamp::UNIX_EPOCH,
            started: Some(Timestamp::UNIX_EPOCH),
            audience: Some(audience()),
        }],
        since: Timestamp::from_second(i64::try_from(number).expect("small")).expect("a time"),
    }
}

/// The same as with drafts of new stories.
#[test]
fn only_a_comment_on_github_needs_the_newest_version() {
    for (account, version) in [
        (None, 1),
        (Some(account()), 1),
        (Some(account_on_github()), 2),
    ] {
        let (_dir, store) = store();
        let one = PostDraft {
            account,
            ..post(1, "One")
        };
        store.save(&one).expect("saved");
        let file = fs::read(store.files.file(one.id)).expect("read");
        let file: serde_json::Value = serde_json::from_slice(&file).expect("JSON");
        assert_eq!(file["version"], version);
        assert_eq!(store.all(), (vec![one], Vec::new()));
    }
}

#[test]
fn a_comment_is_the_same_after_a_restart() {
    let (_dir, store) = store();
    let (first, second) = (post(1, "One"), post(2, "Two"));
    store.save(&second).expect("saved");
    store.save(&first).expect("saved");

    assert_eq!(store.all(), (vec![first, second.clone()], Vec::new()));

    let changed = PostDraft {
        state: PostState::Sent,
        ..second
    };
    store.save(&changed).expect("saved");
    store.remove(Uuid::from_u128(1)).expect("removed");
    store.remove(Uuid::from_u128(1)).expect("nothing to do");
    assert_eq!(store.all(), (vec![changed], Vec::new()));
}

#[test]
fn nobody_else_can_read_a_comment() {
    let (_dir, store) = store();
    store.save(&post(1, "One")).expect("saved");

    let mode = |path: &Path| {
        let data = fs::metadata(path).expect("there");
        data.permissions().mode() & 0o777
    };
    let file = store.files.file(Uuid::from_u128(1));
    assert_eq!((mode(store.folder()), mode(&file)), (0o700, 0o600));
}

#[test]
fn what_a_crash_left_harms_nothing() {
    let (_dir, store) = store();
    store.save(&post(1, "One")).expect("saved");
    let partial = store
        .folder()
        .join(format!("{}.partial", Uuid::from_u128(1)));
    fs::write(&partial, "{").expect("written");

    assert_eq!(store.all().0.len(), 1);
    store.save(&post(1, "Two")).expect("saved");
    assert_eq!(store.all().0[0].input.text, "Two");
    assert!(!partial.exists());
}

#[test]
fn a_file_that_cannot_be_read_stays_and_is_named() {
    let (_dir, store) = store();
    store.save(&post(1, "One")).expect("saved");
    let write = |id: u128, text: &str| {
        let path = store.files.file(Uuid::from_u128(id));
        fs::write(&path, text).expect("written");
        path
    };
    let damaged = write(2, "{\"version\": 1, \"post\": \"private words\"}");
    let newer = write(3, "{\"version\": 99}");
    let copy = fs::read_to_string(store.files.file(Uuid::from_u128(1))).expect("text");
    let renamed = write(4, &copy);

    let (posts, problems) = store.all();

    assert_eq!(posts.len(), 1);
    let text = problems.join("\n");
    for part in ["its file is damaged.", "newer cruisectl", "Compare them"] {
        assert!(text.contains(part), "{part}");
    }
    assert!(!text.contains("private words"));
    for path in [damaged, newer, renamed] {
        assert!(path.exists());
    }
}

#[test]
fn a_full_disk_is_said_in_words() {
    let (_dir, store) = store();
    fs::create_dir_all(store.folder().parent().expect("a parent")).expect("created");
    fs::write(store.folder(), "in the way").expect("written");

    let why = store.save(&post(1, "One")).expect_err("no folder");

    assert!(
        why.starts_with("Could not save this on this computer:"),
        "{why}"
    );
    let (posts, problems) = store.all();
    assert!(posts.is_empty());
    assert_eq!(problems.len(), 1);
}

/// Such as to a disk that isn't connected.
#[test]
fn a_folder_behind_a_link_to_nowhere_is_not_empty() {
    let (dir, store) = store();
    fs::create_dir_all(store.folder().parent().expect("a parent")).expect("created");
    symlink(dir.path().join("disk"), store.folder()).expect("a link");
    let (posts, problems) = store.all();
    assert!(posts.is_empty());
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("leads nowhere"), "{problems:?}");
}

/// If the file from before it was sent came back after a power cut, the user could send
/// it twice.
#[test]
fn a_comment_that_may_not_last_does_not_count_as_saved() {
    assert!(saved_if::<Record>(Err(io::ErrorKind::Other.into())).is_err());
    assert!(saved_if::<Record>(Ok(())).is_ok());
}

#[test]
fn the_demo_begins_without_any() {
    let (_dir, store) = store();
    store.clear().expect("nothing to do");
    store.save(&post(1, "One")).expect("saved");
    store.clear().expect("cleared");
    assert_eq!(store.all(), (Vec::new(), Vec::new()));
}

/// The disk hung, and nobody waits for the older ones any more.
#[test]
fn a_late_save_never_undoes_a_newer_one() {
    let (_dir, store) = store();
    for round in 0..40 {
        let old = post(1, "Old words");
        let hold = store.files.order.hold();
        let count = store.files.order.count();
        let late = [(); 3].map(|()| {
            let (store, old) = (store.clone(), old.clone());
            std::thread::spawn(move || store.save(&old).expect("saved"))
        });
        while store.files.order.count() < count + 3 {
            std::thread::yield_now();
        }
        drop(hold);
        let new = post(1, "New words");
        let is_removed = round % 2 == 1;
        if is_removed {
            store.remove(old.id).expect("removed");
        } else {
            store.save(&new).expect("saved");
        }
        for one in late {
            one.join().expect("done");
        }
        let left = if is_removed { vec![] } else { vec![new] };
        assert_eq!(store.all().0, left, "round {round}");
        store.remove(old.id).expect("removed");
    }
}
