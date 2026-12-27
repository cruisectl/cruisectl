//! Which commit the build finds for `cruisectl --version`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

#[path = "../build.rs"]
#[expect(dead_code, reason = "only Cargo calls `main`")]
mod build;

use build::{commit, lines};

const FULL: &str = "0123456789abcdef0123456789abcdef01234567";
const SHORT: &str = "01234567";

fn git(folder: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(["-c", "user.name=A", "-c", "user.email=a@example.com"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").expect("a path"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("should run");
    assert!(output.status.success(), "{args:?}: {output:?}");
    String::from_utf8(output.stdout)
        .expect("text")
        .trim()
        .into()
}

fn commit_in(folder: &Path) -> String {
    git(folder, &["commit", "-q", "--allow-empty", "-m", "a"]);
    git(folder, &["rev-parse", "HEAD"])[..8].into()
}

/// A repo with one commit. Returns that too.
fn repo() -> (TempDir, String) {
    let folder = TempDir::new().expect("temp dir");
    git(folder.path(), &["init", "-q", "-b", "topic/a"]);
    let first = commit_in(folder.path());
    (folder, first)
}

fn found(folder: &Path) -> Option<String> {
    commit(folder, None, true).0
}

#[test]
fn a_build_outside_of_git_names_none() {
    let folder = TempDir::new().expect("temp dir");
    assert_eq!(commit(folder.path(), None, true), (None, vec![]));
}

#[test]
fn the_commit_is_found_however_git_keeps_it() {
    let (folder, first) = repo();
    let folder = folder.path();
    assert_eq!(found(folder), Some(first));

    let second = commit_in(folder);
    assert_eq!(found(folder), Some(second.clone()));
    git(folder, &["pack-refs", "--all"]);
    assert_eq!(found(folder), Some(second.clone()));
    git(folder, &["checkout", "-q", "--detach"]);
    assert_eq!(found(folder), Some(second));

    // A second folder of the same repo, on a branch of its own.
    let beside = TempDir::new().expect("temp dir");
    let beside = beside.path().join("work");
    let path = beside.to_str().expect("text");
    git(folder, &["worktree", "add", "-q", "-b", "b", path]);
    let third = commit_in(&beside);
    assert_eq!(found(&beside), Some(third.clone()));
    assert_ne!(found(folder), Some(third));
}

#[test]
fn a_build_for_development_does_not_look_for_one() {
    let (folder, _) = repo();
    assert_eq!(commit(folder.path(), None, false), (None, vec![]));
    let named = commit(folder.path(), Some(FULL), false);
    assert_eq!(named, (Some(SHORT.into()), vec![]));
}

/// What is in these files. Of a folder, Cargo looks at everything in it.
fn read(files: &[PathBuf]) -> Vec<Vec<u8>> {
    let mut all = Vec::new();
    for file in files {
        if let Ok(folder) = fs::read_dir(file) {
            let mut inside: Vec<_> = folder.map(|file| file.expect("a file").path()).collect();
            inside.sort();
            all.extend(read(&inside));
        } else {
            all.push(fs::read(file).unwrap_or_else(|error| panic!("{file:?}: {error}")));
        }
    }
    all
}

/// Cargo builds again if one of these files changes, or is told of one that isn't there.
#[test]
fn a_new_commit_changes_a_file_that_the_build_watches() {
    let (folder, _) = repo();
    let folder = folder.path();
    let pack: &[&str] = &["pack-refs", "--all"];
    let no_log: &[&str] = &["config", "core.logAllRefUpdates", "false"];
    for prepare in [&["status"], pack, no_log, pack] {
        git(folder, prepare);
        if prepare == no_log {
            fs::remove_dir_all(folder.join(".git/logs")).expect("remove");
        }
        let (_, files) = commit(folder, None, true);
        let before = read(&files);

        commit_in(folder);
        assert_ne!(read(&files), before, "{prepare:?}");
    }
}

#[test]
fn the_first_commit_changes_a_file_that_the_build_watches() {
    let folder = TempDir::new().expect("temp dir");
    let folder = folder.path();
    git(folder, &["init", "-q", "-b", "topic/a"]);
    git(folder, &["config", "core.logAllRefUpdates", "false"]);
    let (none, files) = commit(folder, None, true);
    assert_eq!(none, None);
    let before = read(&files);

    commit_in(folder);
    assert_ne!(read(&files), before);
}

/// As in a submodule.
#[test]
fn a_link_to_the_repo_can_begin_in_this_folder() {
    let (folder, first) = repo();
    let inside = folder.path().join("inside");
    fs::create_dir(&inside).expect("create");
    fs::write(inside.join(".git"), "gitdir: ../.git\n").expect("write");
    assert_eq!(found(&inside), Some(first));
}

#[test]
fn cargo_gets_the_version_with_the_commit_and_what_can_change_it() {
    let always = |version: &str| {
        vec![
            "cargo::rerun-if-changed=build.rs".to_string(),
            "cargo::rerun-if-env-changed=CRUISECTL_COMMIT".to_string(),
            format!("cargo::rustc-env=CRUISECTL_VERSION={version}"),
        ]
    };
    let folder = TempDir::new().expect("temp dir");
    let of = |variable| lines("1.2.3", folder.path(), variable, true);
    assert_eq!(of(None), always("1.2.3"));
    assert_eq!(of(Some(FULL)), always(&format!("1.2.3 ({SHORT})")));

    let (folder, first) = repo();
    let (_, files) = commit(folder.path(), None, true);
    assert!(!files.is_empty());
    let files = files.iter();
    let files = files.map(|file| format!("cargo::rerun-if-changed={}", file.display()));
    let mut expected = always(&format!("1.2.3 ({first})"));
    expected.extend(files);
    assert_eq!(lines("1.2.3", folder.path(), None, true), expected);
}

/// Such as one that keeps the code of its libraries in a folder.
#[test]
fn a_folder_inside_of_another_repo_does_not_take_its_commit() {
    let (folder, _) = repo();
    let inside = folder.path().join("vendor/cruisectl");
    fs::create_dir_all(&inside).expect("create");
    assert_eq!(found(&inside), None);
}

#[test]
fn a_package_knows_the_commit_that_it_was_made_from() {
    let folder = TempDir::new().expect("temp dir");
    let about = folder.path().join(".cargo_vcs_info.json");
    let write = |git: &str| {
        let text = format!("{{\n  \"git\": {{\n    {git}\n  }},\n  \"path_in_vcs\": \"\"\n}}");
        fs::write(&about, text).expect("write");
    };
    write(&format!("\"sha1\": \"{FULL}\""));
    assert_eq!(
        commit(folder.path(), None, true),
        (Some(SHORT.into()), vec![about.clone()])
    );
    // The code in it isn't that of the commit.
    write(&format!("\"sha1\": \"{FULL}\",\n    \"dirty\": true"));
    assert_eq!(found(folder.path()), None);
}

#[test]
fn only_a_commit_is_taken_from_the_variable() {
    let folder = TempDir::new().expect("temp dir");
    let of = |text: &str| commit(folder.path(), Some(text), true).0;
    assert_eq!(of(FULL).as_deref(), Some(SHORT));
    assert_eq!(of("0123abc").as_deref(), Some("0123abc"));
    for text in [
        "",
        "012345",
        "main",
        "0123456g",
        "0123456 ",
        "0123456-dirty",
        "0123456\ncargo::warning=a",
        &format!("{FULL}0"),
    ] {
        assert_eq!(of(text), None, "{text:?}");
    }

    let (folder, first) = repo();
    assert_eq!(
        commit(folder.path(), Some(FULL), true).0.as_deref(),
        Some(SHORT)
    );
    assert_eq!(commit(folder.path(), Some(""), true).0, Some(first));
}
