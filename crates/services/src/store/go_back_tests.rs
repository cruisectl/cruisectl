//! Tests of the way back to an older version.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use tempfile::TempDir;

use super::tests::{open_version_one, stories, story, version_one};
use super::*;

const NEXT: &str = "CREATE TABLE extra (id INTEGER)";
const DOCS: &str = include_str!("../../../../docs/reference.md");

/// The database of version 1, which version 2 has changed since.
fn updated(folder: &Path) -> PathBuf {
    let path = folder.join("cruisectl.db");
    version_one(&path);
    let mut store = Store::open_with(&path, &[MIGRATIONS[0], NEXT]).expect("upgrade");
    store.replace(&[story("PAY-2")]).expect("save");
    path
}

/// What version 1 says about it.
fn refusal(path: &Path) -> String {
    let error = open_version_one(path).expect_err("too new");
    assert!(matches!(error, StoreError::Newer), "{error}");
    WayBack::find_for(path, 1).to_string()
}

/// A copy with this version and this story, made so many minutes ago.
fn copy_of(path: &Path, of: usize, version: usize, key: &str, minutes: u64) -> PathBuf {
    let copy = suffixed(path, &format!(".before-v{of}"));
    let migrations: Vec<&str> = [MIGRATIONS[0]]
        .into_iter()
        .chain([NEXT, "SELECT 1", "SELECT 1"])
        .take(version)
        .collect();
    let mut store = Store::open_with(&copy, &migrations).expect("open");
    store.replace(&[story(key)]).expect("save");
    drop(store);
    made(&copy, minutes);
    copy
}

fn made(copy: &Path, minutes_ago: u64) {
    let at = SystemTime::now() - Duration::from_secs(60 * minutes_ago);
    let file = File::options().append(true).open(copy).expect("open");
    file.set_modified(at).expect("change its time");
}

/// The only line that is a command.
fn command(text: &str) -> &str {
    let mut lines = text.lines().filter(|line| line.contains("mv "));
    let command = lines.next().expect("a command");
    assert_eq!(lines.next(), None);
    command
}

fn run(script: &str) {
    let status = Command::new("sh").args(["-ec", script]).status();
    assert!(status.expect("a shell").success(), "{script}");
}

#[test]
fn a_newer_database_names_the_copy_and_how_to_use_it() {
    let folder = TempDir::new().expect("temp dir");
    let path = updated(folder.path());
    let copy = suffixed(&path, ".before-v2");
    let made = SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_000_000);
    let file = File::options().append(true).open(&copy).expect("open");
    file.set_modified(made).expect("change its date");

    let text = refusal(&path);

    let (path, copy) = (path.display(), copy.display());
    let expected = format!(
        "Or go back to the copy of 2026-12-23 04:26 UTC, from before an update: {copy}\n\
         What was saved after that date isn't in it. The newer database stays beside it \
         until you delete it. This does it, then start cruisectl again:\n\
         test -e '{copy}' && test ! -e '{path}.newer-wal' && test ! -e '{path}.newer-shm' && \
         test ! -e '{path}.newer' && \
         mv '{path}-wal' '{path}.newer-wal' && mv '{path}-shm' '{path}.newer-shm' && \
         mv '{path}' '{path}.newer' && mv '{copy}' '{path}'"
    );
    assert_eq!(text, expected);
}

#[test]
fn following_the_steps_opens_the_old_data() {
    for name in ["plain", "with space", "it's \"$HOME\" `x` \\ *", "-é"] {
        let folder = TempDir::new().expect("temp dir");
        let folder = folder.path().join(name);
        fs::create_dir(&folder).expect("create");
        let path = updated(&folder);

        run(command(&refusal(&path)));

        let store = open_version_one(&path).expect("the old data");
        assert_eq!(stories(&store), [story("PAY-1")], "{name}");
        // Nothing is lost.
        let newer = suffixed(&path, ".newer");
        let store = Store::open_with(&newer, &[MIGRATIONS[0], NEXT]).expect("the newer data");
        assert_eq!(stories(&store), [story("PAY-2")], "{name}");
    }
}

/// The changes that a killed engine left beside its database belong to that one.
/// Next to the copy, they would destroy it.
#[test]
fn changes_that_are_not_in_the_newer_file_yet_go_with_it() {
    let folder = TempDir::new().expect("temp dir");
    let path = updated(folder.path());
    let mut store = Store::open_with(&path, &[MIGRATIONS[0], NEXT]).expect("open");
    store.replace(&[story("PAY-3")]).expect("save");
    let killed = TempDir::new().expect("temp dir");
    let left = killed.path().join("cruisectl.db");
    for end in ["", "-wal", ".before-v2"] {
        fs::copy(suffixed(&path, end), suffixed(&left, end)).expect("copy");
    }
    assert!(suffixed(&left, "-wal").metadata().expect("there").len() > 0);

    run(command(&refusal(&left)));

    let store = open_version_one(&left).expect("the old data");
    assert_eq!(stories(&store), [story("PAY-1")]);
    let newer = suffixed(&left, ".newer");
    let store = Store::open_with(&newer, &[MIGRATIONS[0], NEXT]).expect("the newer data");
    assert_eq!(stories(&store), [story("PAY-3")]);
}

/// Such as from the history of a shell. An engine that runs has its files beside the
/// database, so that every step but the last one would work.
#[test]
fn the_same_command_changes_nothing_the_second_time() {
    let folder = TempDir::new().expect("temp dir");
    let path = updated(folder.path());
    let text = refusal(&path);
    let command = command(&text);
    run(command);
    let old = open_version_one(&path).expect("the old data");
    assert!(suffixed(&path, "-wal").exists());

    changes_nothing(command, folder.path());

    // Nor once there is another copy with the same name.
    fs::copy(&path, suffixed(&path, ".before-v2")).expect("copy");
    changes_nothing(command, folder.path());
    drop(old);
}

fn changes_nothing(command: &str, folder: &Path) {
    let files = || {
        let files = fs::read_dir(folder).expect("list");
        let read = |file: PathBuf| (fs::read(&file).expect("read"), file);
        let mut files: Vec<_> = files
            .map(|file| read(file.expect("a file").path()))
            .collect();
        files.sort();
        files
    };
    let before = files();
    let status = Command::new("sh").args(["-c", command]).status();
    assert!(!status.expect("a shell").success(), "{command}");
    // Without showing whole files if this fails.
    let is_same = files() == before;
    assert!(is_same, "{command}");
}

/// The user can start the newer version again before running the command. It finishes a
/// logout, and leaves its own files beside the database while it runs.
#[test]
fn a_command_that_no_longer_fits_the_files_changes_nothing() {
    let folder = TempDir::new().expect("temp dir");
    let path = updated(folder.path());
    let note = OldGitHub::Copies.note(&path);
    fs::write(&note, "").expect("write");
    let text = refusal(&path);
    fs::remove_file(&note).expect("remove");
    changes_nothing(command(&text), folder.path());

    for side in ["-wal", "-shm"] {
        let side = suffixed(&path, side);
        fs::remove_file(&side).expect("remove");
        let text = WayBack::find_for(&path, 1).to_string();
        fs::write(&side, "of the newer database").expect("write");
        changes_nothing(command(&text), folder.path());
    }
}

#[test]
fn going_back_twice_keeps_both_newer_databases() {
    let folder = TempDir::new().expect("temp dir");
    let path = updated(folder.path());
    run(command(&refusal(&path)));
    let first = fs::read(suffixed(&path, ".newer")).expect("read");
    drop(Store::open_with(&path, &[MIGRATIONS[0], NEXT]).expect("upgrade again"));
    // Even if only a part of it is left.
    fs::write(suffixed(&path, ".newer-2-wal"), "").expect("write");

    run(command(&refusal(&path)));

    assert_eq!(fs::read(suffixed(&path, ".newer")).expect("read"), first);
    assert!(suffixed(&path, ".newer-3").exists());
    let store = open_version_one(&path).expect("the old data");
    assert_eq!(stories(&store), [story("PAY-1")]);
}

#[test]
fn the_newest_copy_that_this_version_can_read_is_named() {
    let folder = TempDir::new().expect("temp dir");
    let path = updated(folder.path());
    // Who has gone back before can have a newer copy with a lower number.
    copy_of(&path, 4, 1, "PAY-4", 50);
    let expected = copy_of(&path, 2, 1, "PAY-5", 40);
    // One that is newer itself.
    copy_of(&path, 3, 2, "PAY-6", 30);
    // Older ones than the best, one of them damaged.
    copy_of(&path, 13, 1, "PAY-8", 60);
    fs::write(suffixed(&path, ".before-v14"), "old").expect("write");
    made(&suffixed(&path, ".before-v14"), 70);
    // Damaged ones: at the start, further on, cut off, empty and without tables.
    let damaged = |of: usize, change: &dyn Fn(&mut Vec<u8>)| {
        let copy = copy_of(&path, of, 1, "PAY-7", 0);
        let mut bytes = fs::read(&copy).expect("read");
        change(&mut bytes);
        fs::write(&copy, bytes).expect("write");
        made(&copy, 20 - of as u64);
    };
    damaged(5, &|bytes| bytes[..16].fill(b'x'));
    damaged(6, &|bytes| bytes[4096..].fill(0xff));
    damaged(7, &|bytes| bytes.truncate(4096));
    damaged(8, &Vec::clear);
    damaged(12, &|bytes| bytes[100..4096].fill(0xff));
    // Without a version, as before anything was saved.
    damaged(11, &|bytes| bytes[60..64].fill(0));
    // Half a copy, and files that only look like one.
    for name in [
        ".before-v9.partial",
        ".before-v",
        ".before-vx",
        "-before-v9",
    ] {
        fs::copy(&expected, suffixed(&path, name)).expect("copy");
    }
    fs::create_dir(suffixed(&path, ".before-v10")).expect("create");

    let text = refusal(&path);

    let line = format!("before an update: {}\n", expected.display());
    assert!(text.contains(&line), "{text}");
    // A later one can be missed, so the user has to know.
    let last = suffixed(&path, ".before-v12");
    let line = format!(
        "\nA later copy is damaged: {} (and 5 more)\n",
        last.display()
    );
    assert!(text.contains(&line), "{text}");
    run(command(&text));
    let store = open_version_one(&path).expect("the old data");
    assert_eq!(stories(&store), [story("PAY-5")]);
}

#[test]
fn without_a_copy_no_command_is_shown() {
    let folder = TempDir::new().expect("temp dir");
    let path = updated(folder.path());
    fs::remove_file(suffixed(&path, ".before-v2")).expect("remove");
    let expected = "There is no copy from before an update that this version can open.";
    assert_eq!(refusal(&path), expected);

    copy_of(&path, 3, 2, "PAY-6", 0);
    assert_eq!(refusal(&path), expected);

    let damaged = suffixed(&path, ".before-v4");
    fs::write(&damaged, "damaged").expect("write");
    let expected = format!("{expected}\nA copy is damaged: {}", damaged.display());
    assert_eq!(refusal(&path), expected);
}

fn unclear(copy: &Path, text: &str) {
    let start = format!(
        "There may be a copy from before an update, but {} could not be checked: ",
        copy.display()
    );
    assert!(text.starts_with(&start), "{text}");
    assert!(!text.contains("mv "), "{text}");
}

/// It may be the best one, so an older one doesn't take its place in silence.
#[test]
fn a_copy_that_can_not_be_checked_is_not_passed_over() {
    let folder = TempDir::new().expect("temp dir");
    let path = updated(folder.path());
    made(&suffixed(&path, ".before-v2"), 10);
    let copy = copy_of(&path, 3, 1, "PAY-3", 0);
    let other = open_version_one(&copy).expect("open");
    let sql = "PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE";
    other.conn.execute_batch(sql).expect("lock");

    unclear(&copy, &refusal(&path));

    let damaged = suffixed(&path, ".before-v4");
    fs::write(&damaged, "damaged").expect("write");
    let text = refusal(&path);
    unclear(&copy, &text);
    let line = format!("\nA copy is damaged: {}", damaged.display());
    assert!(text.ends_with(&line), "{text}");
}

/// They would stay behind, and get into the next copy with the same name.
#[test]
fn a_copy_with_changes_beside_it_is_not_offered() {
    let folder = TempDir::new().expect("temp dir");
    let path = updated(folder.path());
    let copy = suffixed(&path, ".before-v2");
    let mut other = open_version_one(&copy).expect("open");
    other.replace(&[story("PAY-9")]).expect("save");
    assert!(suffixed(&copy, "-wal").metadata().expect("there").len() > 0);

    unclear(&copy, &refusal(&path));

    // Once nobody uses it, the check takes them in.
    let killed = TempDir::new().expect("temp dir");
    let left = killed.path().join("cruisectl.db");
    for end in ["", ".before-v2", ".before-v2-wal"] {
        fs::copy(suffixed(&path, end), suffixed(&left, end)).expect("copy");
    }
    run(command(&refusal(&left)));
    assert!(!suffixed(&left, ".before-v2-wal").exists());
    let store = open_version_one(&left).expect("the old data");
    assert_eq!(stories(&store), [story("PAY-9")]);
}

#[test]
fn a_link_that_leads_nowhere_is_named() {
    let folder = TempDir::new().expect("temp dir");
    let path = updated(folder.path());
    let link = suffixed(&path, ".before-v3");
    std::os::unix::fs::symlink("nowhere", &link).expect("link");

    unclear(&link, &refusal(&path));
}

/// A changed command could move something else.
#[test]
fn a_path_that_can_not_be_shown_as_it_is_leads_to_the_docs() {
    let long = "long".repeat(35);
    let long = format!("{long}/{long}");
    for name in ["line\nbreak", "\u{1b}[31mred", "hidden\u{202e}", &long] {
        let folder = TempDir::new().expect("temp dir");
        let folder = folder.path().join(name);
        fs::create_dir_all(&folder).expect("create");
        let path = updated(&folder);

        let text = refusal(&path);

        assert!(!text.contains("mv "), "{text}");
        let link = "https://github.com/cruisectl/cruisectl/blob/main/docs/reference.md#updates";
        assert!(text.ends_with(link), "{text}");
    }
    assert!(DOCS.contains("\n## Updates\n"));
}

#[test]
fn the_steps_in_the_docs_open_the_old_data() {
    let folder = TempDir::new().expect("temp dir");
    let path = updated(folder.path());
    // A start of the older version leaves both files beside it.
    refusal(&path);
    let copy = fs::read(suffixed(&path, ".before-v2")).expect("read");
    let (_, updates) = DOCS.split_once("\n## Updates\n").expect("the section");
    let steps: Vec<&str> = updates
        .split("```")
        .skip(1)
        .step_by(2)
        .filter(|block| block.contains("mv "))
        .collect();
    let [steps] = steps[..] else {
        panic!("one block with the steps: {steps:?}")
    };
    let folder = "~/.local/share/cruisectl/default";
    let newest = format!("v{}", MIGRATIONS.len());
    assert!(steps.contains(folder), "{steps}");
    let mut copies = updates.split(".before-").skip(1);
    assert!(copies.all(|copy| copy.starts_with(&newest)), "not {newest}");
    let here = path.parent().expect("a folder").display().to_string();
    let steps = steps.replace(folder, &here).replace(&newest, "v2");

    run(&steps);

    let assert_whole = || {
        let store = open_version_one(&path).expect("the old data");
        assert_eq!(stories(&store), [story("PAY-1")]);
        let newer = suffixed(&path, ".newer");
        let store = Store::open_with(&newer, &[MIGRATIONS[0], NEXT]).expect("the newer data");
        assert_eq!(stories(&store), [story("PAY-2")]);
    };
    assert_whole();
    // The second time with the same names, `mv` asks before it overwrites one. Nobody
    // says yes here.
    fs::write(suffixed(&path, ".before-v2"), copy).expect("write");
    let store = open_version_one(&path).expect("open");
    let again = Command::new("sh")
        .args(["-c", &steps])
        .stdin(std::process::Stdio::null())
        .output();
    again.expect("a shell");
    drop(store);
    assert_whole();
}
