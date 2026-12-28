//! What the user has mounted in a work folder belongs somewhere else, so nobody deletes it.

use std::cell::Cell;
use std::fs::{self, Permissions};
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use jiff::Timestamp;
use tempfile::TempDir;

use super::world::{World, has_sandbox};
use crate::git::stops::watch;
use crate::git::walk::delete;
use crate::git::{GitError, GivenUp};

/// Where the test that sees the mount finds it.
const ROOT: &str = "CRUISECTL_TEST_MOUNT";

/// A mount needs rights, so the other half of this test runs in a sandbox that has it already.
#[tokio::test]
async fn what_is_mounted_in_a_folder_stays() {
    if !has_sandbox(&World::new().await.git) {
        return;
    }
    let root = TempDir::new().expect("temp dir");
    let [photos, place] = ["photos", "holder/data"].map(|name| root.path().join(name));
    fs::create_dir_all(&place).expect("folder");
    fs::create_dir(&photos).expect("folder");
    fs::write(photos.join("1.jpg"), "of the user").expect("write");
    fs::set_permissions(&photos, Permissions::from_mode(0o500)).expect("chmod");

    let mut inside = Command::new("bwrap");
    inside.args(["--dev-bind", "/", "/", "--bind"]);
    inside.arg(&photos).arg(&place);
    inside.arg(std::env::current_exe().expect("this program"));
    inside.args(["--exact", "git::tests::mounts::inside", "--nocapture"]);
    let output = inside.env(ROOT, root.path()).output().expect("bwrap");

    let text = String::from_utf8_lossy(&output.stdout);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{text}{errors}");
    assert!(text.contains("1 passed"), "{text}");
    let text = fs::read_to_string(photos.join("1.jpg"));
    assert_eq!(text.expect("it is there"), "of the user");
    let mode = photos.metadata().expect("a folder").permissions().mode();
    assert_eq!(mode & 0o777, 0o500);
    fs::set_permissions(&photos, Permissions::from_mode(0o700)).expect("chmod");
}

/// The other half. By itself, it does nothing.
#[tokio::test]
async fn inside() {
    let Some(root) = std::env::var_os(ROOT) else {
        return;
    };
    let holder = PathBuf::from(root).join("holder");
    let world = World::new().await;
    let folder = world.pushed().await;
    let trashed = world.remove(&folder).await.expect("remove");
    let mark = match world.folders.give_up(&trashed, None).await {
        Ok(GivenUp::Asks(loss)) => loss.mark,
        other => panic!("should ask: {other:?}"),
    };
    let within = trashed.path.join("holder");
    // A mount goes along with the folder around it.
    fs::rename(&holder, &within).expect("rename");

    let mounted = Err(GitError::Mounted(within.join("data")));
    for agreed in [None, Some(&*mark)] {
        assert_eq!(world.folders.give_up(&trashed, agreed).await, mounted);
    }
    let later = Timestamp::now() + Duration::from_secs(15 * 24 * 60 * 60);
    assert_eq!(world.folders.clean_up(later).await, Ok(0));
    assert!(trashed.path.join(".git").exists());
    let other = world.path("other");
    fs::create_dir(&other).expect("folder");
    fs::rename(&within, other.join("holder")).expect("rename");
    let error = delete(&other).expect_err("the rest stays");
    assert_eq!(error.kind(), ErrorKind::CrossesDevices);
    fs::rename(other.join("holder"), &holder).expect("rename");

    // Mounted in the last moment, when the entry was already moved away.
    let mark = match world.folders.give_up(&trashed, None).await {
        Ok(GivenUp::Asks(loss)) => loss.mark,
        other => panic!("should ask: {other:?}"),
    };
    let (scratch, entry) = (world.path("data/git/scratch"), trashed.path.clone());
    let from = holder.clone();
    let is_done = Cell::new(false);
    let mount = move || {
        if entry.exists() || is_done.replace(true) {
            return;
        }
        let starts = fs::read_dir(&scratch).expect("folder").flatten();
        let mut moved = starts.flat_map(|start| fs::read_dir(start.path()).into_iter().flatten());
        let moved = moved.find_map(|one| one.ok().filter(|one| one.path().join(".git").exists()));
        let to = moved.expect("the entry").path().join("holder");
        fs::rename(&from, to).expect("rename");
    };
    let answer = watch(mount, world.folders.give_up(&trashed, Some(&mark))).await;
    let Ok(GivenUp::Deleted { rest: Some(rest) }) = answer else {
        panic!("a part should be left: {answer:?}");
    };
    assert!(rest.join("holder/data/1.jpg").exists());
    // The end of this test deletes its own folder, and what is mounted there with it.
    fs::rename(rest.join("holder"), &holder).expect("rename");
}
