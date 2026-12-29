use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::slice;
use std::time::{Duration, SystemTime};

use jiff::Timestamp;

use super::world::{BRANCH, World};
use crate::git::{Agreed, GitError, Kept, Taken, TrashList, Trashed, UnreadTrash};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

#[tokio::test]
async fn a_removed_work_folder_can_be_restored() {
    let world = World::new().await;
    let folder = world.pushed().await;
    world.remove(&folder).await.expect("remove");
    let trash = world.folders.all_in("trash").await.expect("trash").entries;
    assert_eq!(trash.len(), 1);
    assert_eq!(trash[0].branch, BRANCH);

    let restored = world.folders.restore(&trash[0]).await;

    assert_eq!(restored, Ok(folder.clone()));
    assert_eq!(world.git_in(folder.path(), &["status", "--porcelain"]), "");
    assert!(folder.path().join("round.rs").exists());
    assert_eq!(
        world.folders.all_in("trash").await,
        Ok(TrashList::default())
    );
    assert!(world.folders.restore(&trash[0]).await.is_err(), "only once");
}

#[tokio::test]
async fn a_new_work_folder_is_not_replaced_by_an_old_one() {
    let world = World::new().await;
    let folder = world.pushed().await;
    let trashed = world.remove(&folder).await.expect("remove");
    let new = world.folders.adopt(BRANCH).await.expect("adopt").folder;

    let restored = world.folders.restore(&trashed).await;

    let taken = Taken::WorkFolder(new);
    assert_eq!(restored, Err(GitError::Taken(taken)));
    assert!(trashed.path.exists());
}

/// Two windows can ask for the same one.
#[tokio::test]
async fn a_removed_work_folder_that_is_gone_moves_nothing_else() {
    let world = World::new().await;
    let folder = world.pushed().await;
    let trashed = world.remove(&folder).await.expect("remove");
    fs::remove_dir_all(&trashed.path).expect("delete");
    let agent = world.folders.agent_of(BRANCH);
    fs::create_dir_all(&agent).expect("folder");

    let restored = world.folders.restore(&trashed).await;

    assert_eq!(restored, Err(GitError::Missing(trashed.path)));
    assert!(agent.exists());
}

#[tokio::test]
async fn the_trash_is_deleted_after_two_weeks() {
    let world = World::new().await;
    let precious = world.path("home/precious");
    fs::create_dir(&precious).expect("folder");
    fs::write(precious.join("notes"), "mine").expect("write");
    let later = Timestamp::now() + DAY * 20;
    for (branch, days) in [("feat/old", 15), ("feat/new", 13), ("feat/later", 0)] {
        let folder = world.create_for(branch).await;
        world.push(&folder).await.expect("push");
        let trashed = world.remove(&folder).await.expect("remove");
        symlink(&precious, trashed.path.join("link")).expect("link");
        let since = later - DAY * days;
        let name = format!("{}~{}", since.as_millisecond(), branch.replace('/', "~"));
        fs::rename(&trashed.path, trashed.path.with_file_name(name)).expect("rename");
    }

    let count = world.folders.clean_up(later).await;

    assert_eq!(count, Ok(1));
    let left = world.folders.all_in("trash").await.expect("trash").entries;
    let left: Vec<&str> = left.iter().map(|trashed| trashed.branch.as_str()).collect();
    assert_eq!(left, ["feat/later", "feat/new"]);
    assert!(precious.join("notes").exists(), "links are not followed");
    assert_eq!(world.leftovers(), 0);
}

#[tokio::test]
async fn folders_that_are_closed_can_be_deleted() {
    let world = World::new().await;
    let folder = world.pushed().await;
    let trashed = world.remove(&folder).await.expect("remove");
    let closed = trashed.path.join("cache/deep");
    fs::create_dir_all(&closed).expect("folder");
    fs::write(closed.join("file"), "x").expect("write");
    for path in [closed.as_path(), closed.parent().expect("folder")] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o500)).expect("chmod");
    }
    // The changes above were made before that.
    let since = Timestamp::now().as_millisecond() + 1;
    let old = trashed.path.with_file_name(format!("{since}~feat~old"));
    fs::rename(&trashed.path, &old).expect("rename");

    assert_eq!(
        world.folders.clean_up(Timestamp::now() + DAY * 15).await,
        Ok(1)
    );

    assert!(!old.exists());
    assert_eq!(world.leftovers(), 0);
}

/// Deeper than the number of files that a program may have open.
#[tokio::test]
async fn folders_that_are_very_deep_can_go_with_a_word_of_the_user() {
    let world = World::new().await;
    let folder = world.pushed().await;
    // In parts, since no path may be that long.
    let part: PathBuf = std::iter::repeat_n("d", 500).collect();
    for number in 1..=3 {
        let new = folder.path().join(number.to_string());
        fs::create_dir_all(new.join(&part)).expect("folders");
        let last = folder.path().join((number - 1).to_string());
        if last.exists() {
            fs::rename(last, new.join(&part).join("d")).expect("move");
        }
    }

    let kept = world.remove(&folder).await.expect_err("should stay");

    let Kept::TooDeep(paths) = kept else {
        panic!("should name them: {kept:?}");
    };
    assert!(folder.path().join(&paths[0]).exists());
    let state = world.folders.state(&folder, None).await.expect("state");
    assert_eq!(state.unseen, paths);
    let agreed = Agreed {
        too_deep: paths,
        ..Agreed::default()
    };
    let trashed = world.folders.remove(&folder, &agreed, None).await;
    let trashed = trashed.expect("remove");
    // The changes above were made before that.
    let since = Timestamp::now().as_millisecond() + 1;
    let old = trashed.path.with_file_name(format!("{since}~feat~old"));
    fs::rename(&trashed.path, &old).expect("rename");
    assert_eq!(
        world.folders.clean_up(Timestamp::now() + DAY * 15).await,
        Ok(1)
    );
    assert_eq!(world.leftovers(), 0);
}

/// A terminal or an editor goes along when its folder is moved, and nobody says so.
#[tokio::test]
async fn what_somebody_has_changed_in_the_trash_is_never_deleted() {
    type Change = fn(&Path);
    let changes: [(&str, Change); 4] = [
        ("a file", |folder| {
            fs::write(folder.join("total.rs"), "hours of work").expect("write");
        }),
        ("an old file from elsewhere", |folder| {
            let file = folder.join("deep/er/notes");
            fs::create_dir_all(file.parent().expect("a folder")).expect("folder");
            fs::write(&file, "mine").expect("write");
            let file = fs::File::options().write(true).open(file).expect("open");
            file.set_modified(SystemTime::UNIX_EPOCH).expect("old");
        }),
        ("a commit", |folder| {
            fs::write(folder.join(".git/refs/heads/mine"), "0".repeat(40)).expect("write");
        }),
        ("rights", |folder| {
            let all = fs::Permissions::from_mode(0o755);
            fs::set_permissions(folder.join("total.rs"), all).expect("chmod");
        }),
    ];
    let world = World::new().await;
    let mut folders = Vec::new();
    for (number, (what, change)) in changes.into_iter().enumerate() {
        let folder = world.create_for(&format!("feat/{number}")).await;
        let trashed = world.remove(&folder).await.expect("remove");
        change(&trashed.path);
        folders.push((what, trashed));
    }
    let same = world.create_for("feat/same").await;
    let same = world.remove(&same).await.expect("remove");

    let count = world.folders.clean_up(same.since + DAY * 15).await;

    for (what, trashed) in folders {
        assert!(trashed.path.exists(), "{what}");
    }
    assert!(!same.path.exists());
    assert_eq!(count, Ok(1));
}

/// So deep that a look at a work folder leaves it out.
#[tokio::test]
async fn a_change_far_below_in_the_trash_counts_too() {
    let world = World::new().await;
    let folder = world.pushed().await;
    let trashed = world.remove(&folder).await.expect("remove");
    let deep: PathBuf = std::iter::repeat_n("d", 700).collect();
    let deep = trashed.path.join(deep);
    fs::create_dir_all(&deep).expect("folders");
    // All but the last one were there before.
    let since = Timestamp::now().as_millisecond() + 50;
    let old = trashed.path.with_file_name(format!("{since}~feat~old"));
    fs::rename(&trashed.path, &old).expect("rename");
    tokio::time::sleep(Duration::from_millis(100)).await;
    let deep: PathBuf = std::iter::repeat_n("d", 700).collect();
    fs::write(old.join(deep).join("notes"), "mine").expect("write");

    let count = world.folders.clean_up(Timestamp::now() + DAY * 15).await;

    assert_eq!(count, Ok(0));
    assert!(old.exists());
}

/// Whoever looks for lost work has to hear that there is more.
#[tokio::test]
async fn what_can_not_be_read_in_the_trash_is_named() {
    let world = World::new().await;
    let folder = world.pushed().await;
    let good = world.remove(&folder).await.expect("remove");
    let place = good.path.parent().expect("place").to_path_buf();
    // The name of a branch that is too long for a folder is in a note, which can get lost.
    let cut = format!(
        "{}~feat~long~~0123456789abcdef",
        good.since.as_millisecond()
    );
    let names = ["notes", "yesterday~feat~old", "1~..", cut.as_str()];
    for name in names {
        fs::create_dir(place.join(name)).expect("folder");
    }

    let trash = world.folders.all_in("trash").await.expect("trash");

    assert_eq!(trash.entries, std::slice::from_ref(&good));
    let mut unread: Vec<(PathBuf, GitError)> = Vec::new();
    for name in names {
        let path = place.join(name);
        unread.push((path.clone(), GitError::UnknownName(path)));
    }
    let mut found: Vec<(PathBuf, GitError)> = trash
        .unread
        .into_iter()
        .map(|unread| (unread.path, unread.why))
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    unread.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(found, unread);

    let count = world.folders.clean_up(good.since + DAY * 15).await;
    assert_eq!(count, Ok(1), "the others are no reason to keep it");
    assert!(names.iter().all(|name| place.join(name).exists()));
}

#[tokio::test]
async fn a_full_name_that_can_not_be_read_is_the_reason() {
    let world = World::new().await;
    let branch = format!("feat/{}", "long".repeat(60));
    let folder = world.create_for(&branch).await;
    let trashed = world.remove(&folder).await.expect("remove");
    let name = folder.path().file_name().expect("name");
    let note = world.path("data/git/names/shop/pay").join(name);
    fs::remove_file(&note).expect("delete");
    fs::create_dir(&note).expect("folder");

    let trash = world.folders.all_in("trash").await.expect("trash");

    assert_eq!(trash.entries, []);
    assert_eq!(trash.unread[0].path, trashed.path);
    let why = &trash.unread[0].why;
    assert!(
        matches!(why, GitError::File { path, .. } if *path == note),
        "{why:?}"
    );
}

#[tokio::test]
async fn a_trash_that_can_not_be_read_is_not_empty() {
    let world = World::new().await;
    assert_eq!(
        world.folders.all_in("trash").await,
        Ok(TrashList::default())
    );
    let folder = world.pushed().await;
    let trashed = world.remove(&folder).await.expect("remove");
    let place = trashed.path.parent().expect("place");
    fs::rename(place, place.with_file_name("elsewhere")).expect("move");
    fs::write(place, "no folder").expect("write");

    let trash = world.folders.all_in("trash").await.expect("trash");

    assert_eq!(trash.entries, []);
    assert_eq!(trash.unread.len(), 1, "{:?}", trash.unread);
    assert_eq!(trash.unread[0].path, place);
    assert_eq!(world.folders.clean_up(Timestamp::now()).await, Ok(0));
}

#[tokio::test]
async fn a_removed_work_folder_says_how_long_it_stays() {
    let world = World::new().await;
    let folder = world.pushed().await;
    let trashed = world.remove(&folder).await.expect("remove");
    let until = trashed.stays_until();

    assert_eq!(until, trashed.since + DAY * 14);
    let before = until - Duration::from_millis(1);
    assert_eq!(world.folders.clean_up(before).await, Ok(0));
    assert_eq!(world.folders.clean_up(until).await, Ok(1));
}

/// The repo of the user isn't needed for it, and our data folder can be a link.
#[tokio::test]
async fn the_trash_can_be_read_with_the_data_folder_alone() {
    let world = World::new().await;
    let long = format!("feat/{}", "x".repeat(230));
    for branch in [BRANCH, &long] {
        let folder = world.create_for(branch).await;
        world.remove(&folder).await.expect("remove");
    }
    let data = &world.folders.store().data;
    let link = world.path("a-link");
    symlink(data, &link).expect("link");
    let repo = &world.folders.store().repo().name;

    let trash = TrashList::of_work_folders(&link, repo);

    assert_eq!(trash.entries.len(), 2);
    assert_eq!(world.folders.all_in("trash").await, Ok(trash));
    assert_eq!(TrashList::of_old_agents(&link, repo), TrashList::default());
    let old = data.join("git/old").join(repo.as_str());
    fs::create_dir_all(old.join("1767225600000~plain")).expect("folder");
    let old = TrashList::of_old_agents(&link, repo);
    assert_eq!(old.entries.len(), 1);
    assert_eq!(world.folders.old_agents().await, Ok(old));
}

#[tokio::test]
async fn a_trash_on_a_disk_that_is_not_there_is_not_empty() {
    let world = World::new().await;
    let folder = world.pushed().await;
    world.remove(&folder).await.expect("remove");
    let place = world.folders.store().data.join("trash");
    fs::rename(&place, world.path("away")).expect("rename");
    symlink("/not/there", &place).expect("link");

    let trash = world.folders.all_in("trash").await.expect("a list");

    assert_eq!((trash.entries.len(), trash.unread.len()), (0, 1));
}

/// The user has deleted the work folder by hand, and nothing says so.
#[tokio::test]
async fn an_agent_whose_work_folder_is_gone_has_left_its_git_folder() {
    let world = World::new().await;
    let left = || TrashList::left_by_agents(&world.path("data"), &world.repo.name);
    assert_eq!(left(), TrashList::default());
    let folder = world.create().await;
    let agent = world.folders.agent_of(BRANCH);
    fs::create_dir_all(&agent).expect("folder");
    assert_eq!(left(), TrashList::default(), "it belongs to a work folder");
    let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_225_600);
    let since = Timestamp::try_from(time).expect("a time");
    let file = fs::File::open(&agent).expect("open");
    file.set_modified(time).expect("set");
    fs::create_dir(agent.with_file_name("no..branch")).expect("folder");

    fs::remove_dir_all(folder.path()).expect("delete");

    let found = left();
    let expected = Trashed {
        branch: BRANCH.into(),
        since,
        path: agent.clone(),
    };
    assert_eq!(found.entries, slice::from_ref(&expected));
    let strange = agent.with_file_name("no..branch");
    let why = GitError::UnknownName(strange.clone());
    assert_eq!(
        found.unread,
        [UnreadTrash {
            path: strange,
            why,
            is_whole_place: false
        }]
    );
    fs::write(folder.path(), "no folder").expect("write");
    assert_eq!(left().entries, [expected]);
}

/// The work folders can be on a disk that isn't connected now.
#[tokio::test]
async fn nobody_takes_a_work_folder_that_can_not_be_seen_for_gone() {
    let world = World::new().await;
    let folder = world.create().await;
    let agent = world.folders.agent_of(BRANCH);
    fs::create_dir_all(&agent).expect("folder");
    let works = [folder.path().to_path_buf(), world.path("data/work")];
    for (at, works) in works.iter().enumerate() {
        fs::rename(works, world.path(&format!("away-{at}"))).expect("rename");
        symlink("/not/there", works).expect("link");

        let found = TrashList::left_by_agents(&world.path("data"), &world.repo.name);

        assert_eq!(found.entries, [], "{}", works.display());
        let unread: Vec<_> = found.unread.iter().map(|one| &one.path).collect();
        assert_eq!(unread, [&agent], "{}", works.display());
        let why = found.unread[0].why.to_string();
        assert!(why.contains(&*folder.path().to_string_lossy()), "{why}");
    }
}
