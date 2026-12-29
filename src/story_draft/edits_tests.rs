use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

use serde_json::json;

use super::super::json_folder::saved_if;
use super::*;
use crate::domain::samples::{account, account_on_github};
use crate::domain::{Base, IssueId, StoryKey, TITLE};
use crate::paths::{Folders, Profile};

fn store(home: &Path) -> EditStore {
    let folders = Folders {
        config: home.join("config"),
        data: home.join("data"),
        runtime: None,
        temp: home.join("temp"),
    };
    EditStore::new(&Paths::in_folders(&folders, 501, &Profile::demo()))
}

fn edit(title: &str) -> StoryEdit {
    let story = OpenStory {
        id: IssueId("1".into()),
        key: StoryKey("PAY-1".into()),
        project: "PAY".into(),
        kind: "Story".into(),
        url: String::new(),
        base: Base::new([(TITLE.to_string(), json!("Old"))].into(), String::new()),
        fields: Vec::new(),
        locked: [].into(),
        notes: Vec::new(),
    };
    let mut input = story.input();
    input.title = title.into();
    StoryEdit {
        id: Uuid::new_v4(),
        was: Vec::new(),
        account: None,
        story,
        input,
        version: Uuid::new_v4(),
        state: EditState::Writing,
        to_show: None,
        may_arrive: false,
        ai: None,
        since: Timestamp::now(),
    }
}

#[test]
fn an_edit_comes_back_as_it_was_and_only_the_user_can_read_it() {
    let home = tempfile::tempdir().expect("temp dir");
    let store = store(home.path());
    assert_eq!(store.all(), (Vec::new(), Vec::new()));

    let mut one = edit("New");
    store.save(&one).expect("saved");
    one.input.title = "Newer".into();
    store.save(&one).expect("saved again");
    // A crash left this.
    fs::write(store.folder().join("x.partial"), "half").expect("written");

    assert_eq!(store.all(), (vec![one.clone()], Vec::new()));
    let mode = |path: &Path| fs::metadata(path).expect("there").permissions().mode() & 0o777;
    assert_eq!(mode(&store.files.file(one.id)), 0o600);
    assert_eq!(mode(store.folder()), 0o700);

    store.remove(one.id).expect("removed");
    store.remove(one.id).expect("nothing to remove");
    assert_eq!(store.all(), (Vec::new(), Vec::new()));
}

#[test]
fn a_story_that_was_only_opened_is_forgotten_after_two_months() {
    let home = tempfile::tempdir().expect("temp dir");
    let store = store(home.path());
    let days = |days: i64| Timestamp::now() - SignedDuration::from_hours(24 * days);
    let (mut new, mut old, mut typed) = (edit("Old"), edit("Old"), edit("New"));
    // A window can be open for weeks.
    new.since = days(30);
    (old.since, typed.since) = (days(61), days(62));
    for edit in [&new, &old, &typed] {
        store.save(edit).expect("saved");
    }
    assert_eq!(store.all().0, [typed, new]);
}

#[test]
fn what_can_t_be_read_stays_and_is_named() {
    let home = tempfile::tempdir().expect("temp dir");
    let store = store(home.path());
    store.save(&edit("New")).expect("saved");
    let broken = [("a.json", "half"), ("b.json", r#"{"version": 99}"#)];
    for (name, text) in broken {
        fs::write(store.folder().join(name), text).expect("written");
    }
    let (edits, mut problems) = store.all();
    problems.sort();
    assert_eq!(edits.len(), 1);
    assert_eq!(problems.len(), 2);
    assert!(problems[0].contains("its file is damaged"), "{problems:?}");
    assert!(problems[1].contains("newer cruisectl"), "{problems:?}");
    assert!(store.folder().join("a.json").exists());
}

#[test]
fn a_folder_that_can_t_be_read_is_named() {
    let home = tempfile::tempdir().expect("temp dir");
    let store = store(home.path());
    fs::create_dir_all(store.folder().parent().expect("a parent")).expect("a folder");
    fs::write(store.folder(), "no folder").expect("written");
    let (edits, problems) = store.all();
    assert!(edits.is_empty());
    let [why] = &problems[..] else {
        panic!("{problems:?}")
    };
    assert!(
        why.starts_with("cruisectl can't read your unsaved changes of stories:"),
        "{why}"
    );
    let folder = store.folder().display().to_string();
    assert!(
        why.contains("start cruisectl again") && why.contains(&folder),
        "{why}"
    );
}

/// Such as to a disk that isn't connected.
#[test]
fn a_folder_behind_a_link_to_nowhere_is_not_empty() {
    let home = tempfile::tempdir().expect("temp dir");
    let store = store(home.path());
    fs::create_dir_all(store.folder().parent().expect("a parent")).expect("a folder");
    symlink(home.path().join("disk"), store.folder()).expect("a link");
    let (edits, problems) = store.all();
    assert!(edits.is_empty());
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("leads nowhere"), "{problems:?}");
}

/// Such as on a disk of the network.
#[test]
fn a_folder_that_ends_in_the_middle_is_named_once() {
    let home = tempfile::tempdir().expect("temp dir");
    let store = store(home.path());
    let one = edit("New");
    store.save(&one).expect("saved");
    let lost = || Err(io::ErrorKind::TimedOut.into());
    let files = [lost(), Ok(store.files.file(one.id)), lost()];
    let (records, problems) = store.files.read::<Record>(files.into_iter());
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].edit, one);
    assert_eq!(problems.len(), 1);
    assert!(
        problems[0].contains("some of your unsaved changes"),
        "{problems:?}"
    );
}

/// The disk took the file, but can't promise that it survives a power cut.
#[test]
fn an_edit_counts_as_saved_also_if_it_may_not_last() {
    assert!(saved_if::<Record>(Err(io::ErrorKind::Other.into())).is_ok());
}

/// Its name says which one is removed later.
#[test]
fn a_file_with_a_wrong_name_says_how_to_get_the_words_back() {
    let home = tempfile::tempdir().expect("temp dir");
    let store = store(home.path());
    let one = edit("New");
    store.save(&one).expect("saved");
    let (right, wrong) = (store.files.file(one.id), store.folder().join("copy.json"));
    fs::copy(&right, &wrong).expect("copied");
    let (edits, problems) = store.all();
    assert_eq!(edits, std::slice::from_ref(&one));
    assert_eq!(problems.len(), 1);
    // Renaming it now would replace the other one.
    assert!(problems[0].contains("Compare them"), "{problems:?}");
    assert!(wrong.exists());

    fs::remove_file(&right).expect("removed");
    let (edits, problems) = store.all();
    assert!(edits.is_empty());
    let step = format!("Rename it to {}.json.", one.id);
    assert!(problems[0].contains(&step), "{problems:?}");
    fs::rename(&wrong, &right).expect("renamed");
    assert_eq!(store.all(), (vec![one], Vec::new()));
}

#[test]
fn a_damaged_file_is_named_without_its_words() {
    let home = tempfile::tempdir().expect("temp dir");
    let store = store(home.path());
    store.save(&edit("New")).expect("saved");
    let damaged = r#"{"version": 2, "edit": "private words"}"#;
    fs::write(store.folder().join("a.json"), damaged).expect("written");
    let (_, problems) = store.all();
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("its file is damaged."), "{problems:?}");
    assert!(!problems[0].contains("private words"), "{problems:?}");
}

/// The first version didn't know which edits an AI wrote.
#[test]
fn an_edit_of_the_first_version_is_one_of_the_user() {
    let home = tempfile::tempdir().expect("temp dir");
    let store = store(home.path());
    let one = edit("New");
    store.save(&one).expect("saved");
    let path = store.files.file(one.id);
    let mut file: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).expect("read")).expect("JSON");
    // A program of the first version would send the change of an AI without a word.
    assert_eq!(file["version"], 2);
    file["version"] = json!(1);
    file["edit"].as_object_mut().expect("fields").remove("ai");
    fs::write(&path, file.to_string()).expect("written");
    assert_eq!(store.all(), (vec![one], Vec::new()));
}

/// The notes came later, and a file without them has the same version.
#[test]
fn an_edit_without_notes_can_be_read() {
    let home = tempfile::tempdir().expect("temp dir");
    let store = store(home.path());
    let one = edit("New");
    store.save(&one).expect("saved");
    let path = store.files.file(one.id);
    let mut file: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).expect("read")).expect("JSON");
    let story = file["edit"]["story"].as_object_mut().expect("fields");
    assert_eq!(story.remove("notes"), Some(json!([])));
    fs::write(&path, file.to_string()).expect("written");
    assert_eq!(store.all(), (vec![one], Vec::new()));
}

/// The same as with drafts of new stories.
#[test]
fn only_an_edit_on_github_needs_the_newest_version() {
    for (account, version) in [
        (None, 2),
        (Some(account()), 2),
        (Some(account_on_github()), 4),
    ] {
        let home = tempfile::tempdir().expect("temp dir");
        let store = store(home.path());
        let one = StoryEdit {
            account,
            ..edit("New")
        };
        store.save(&one).expect("saved");
        let file = fs::read(store.files.file(one.id)).expect("read");
        let file: serde_json::Value = serde_json::from_slice(&file).expect("JSON");
        assert_eq!(file["version"], version);
        assert_eq!(store.all(), (vec![one], Vec::new()));
    }
}

#[test]
fn a_failed_save_says_so() {
    let home = tempfile::tempdir().expect("temp dir");
    let store = store(home.path());
    fs::create_dir_all(store.folder().parent().expect("a parent")).expect("a folder");
    fs::write(store.folder(), "no folder").expect("written");
    let why = store.save(&edit("New")).expect_err("no place for it");
    assert!(why.starts_with("Could not save the change"), "{why}");
    assert!(why.contains(&store.folder().display().to_string()), "{why}");
}

/// The disk hung, and nobody waits for the older ones any more.
#[test]
fn a_late_save_never_undoes_a_newer_one() {
    let home = tempfile::tempdir().expect("temp dir");
    let store = store(home.path());
    for round in 0..40 {
        let old = edit("Old words");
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
        let new = StoryEdit {
            input: edit("New words").input,
            ..old.clone()
        };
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

/// A crash came after the new file and before the old one was removed.
#[test]
fn an_edit_that_another_one_goes_on_with_does_not_come_back() {
    let home = tempfile::tempdir().expect("temp dir");
    let store = store(home.path());
    let old = edit("Mine");
    let new = StoryEdit {
        was: vec![old.id],
        since: old.since,
        ..edit("Mine and newer")
    };
    for edit in [&old, &new] {
        store.save(edit).expect("saved");
    }
    assert_eq!(store.all(), (vec![new], Vec::new()));
    assert!(!store.files.file(old.id).exists());
}

/// The disk hung while the user threw the change away. They typed on meanwhile.
#[test]
fn a_late_removal_never_takes_newer_words() {
    let home = tempfile::tempdir().expect("temp dir");
    let store = store(home.path());
    for round in 0..40 {
        let older = edit("Older words");
        let old = StoryEdit {
            was: [older.id].into_iter().filter(|_| round % 2 == 1).collect(),
            ..edit("Old words")
        };
        store.save(&old).expect("saved");
        let hold = store.files.order.hold();
        let count = store.files.order.count();
        let wait_for = |more| {
            while store.files.order.count() < count + more {
                std::thread::yield_now();
            }
        };
        let removal = {
            let (store, old) = (store.clone(), old.clone());
            std::thread::spawn(move || store.remove_with_older(&old).expect("removed"))
        };
        wait_for(1);
        let new = StoryEdit {
            input: edit("New words").input,
            ..old
        };
        let save = {
            let (store, new) = (store.clone(), new.clone());
            std::thread::spawn(move || store.save(&new).expect("saved"))
        };
        wait_for(2);
        drop(hold);
        removal.join().expect("done");
        save.join().expect("done");

        let id = new.id;
        assert_eq!(store.all().0, [new], "round {round}");
        store.remove(id).expect("removed");
    }
}
