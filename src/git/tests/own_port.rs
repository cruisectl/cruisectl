//! What each story has for itself.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

use super::world::World;
use crate::git::{ForShell, GitError, WorkFolder, variables_for_shell};

const FILE: &str = ".git/cruisectl-port";

async fn both(world: &World, folder: &WorkFolder, taken: &[u16]) -> (String, u16) {
    let found = world.folders.own_variables(folder, taken.to_vec()).await;
    both_of(&found.expect("should have some"))
}

fn both_of(found: &[(String, String)]) -> (String, u16) {
    let [(story, name), (port, number)] = found else {
        panic!("{found:?}");
    };
    assert_eq!([story, port], ["CRUISECTL_STORY", "CRUISECTL_PORT"]);
    (name.clone(), number.parse().expect("a number"))
}

#[tokio::test]
async fn each_folder_has_another_port() {
    let world = World::new().await;
    let mut folders = Vec::new();
    for step in 0..4 {
        folders.push(world.create_for(&format!("feat/PAY-{step}")).await);
    }
    let wanted = both(&world, &folders[0], &[]).await.1;
    fs::remove_file(folders[0].path().join(FILE)).expect("remove");
    // They ask at once, and only four ports are left.
    let taken: Vec<u16> = (20_000..30_000)
        .filter(|port| !(wanted..wanted + 4).contains(port))
        .collect();
    let ask = |step: usize| both(&world, &folders[step], &taken);
    let (a, b, c, d) = tokio::join!(ask(0), ask(1), ask(2), ask(3));
    let mut ports = [a, b, c, d].map(|x| x.1);
    ports.sort_unstable();
    assert_eq!(ports, [0, 1, 2, 3].map(|step| wanted + step));

    // A file of somebody else among the folders is no folder.
    let root = folders[0].path().ancestors().nth(3).expect("the root");
    fs::write(root.join("notes"), "x").expect("write");
    let more = world.create_for("feat/PAY-9").await;
    let none = world.folders.own_variables(&more, taken).await;
    assert!(none.is_err_and(|error| error.to_string().contains("no port is left")));
}

#[tokio::test]
async fn the_port_stays_after_a_restart() {
    let mut world = World::new().await;
    let folder = world.create().await;
    let before = both(&world, &folder, &[]).await;
    // One that has the first choice of the folder, and leaves again.
    let (_, other) = both(&world, &folder, &[before.1]).await;
    assert_ne!(before.1, other);
    world.start_again().await;
    assert_eq!(both(&world, &folder, &[]).await, (before.0, other));
}

#[tokio::test]
async fn a_folder_that_came_back_with_a_port_of_another_gets_a_new_one() {
    let world = World::new().await;
    let (old, new) = (
        world.create_for("feat/PAY-1").await,
        world.create_for("feat/PAY-2").await,
    );
    let (_, port) = both(&world, &new, &[]).await;
    fs::copy(new.path().join(FILE), old.path().join(FILE)).expect("copy");
    assert_ne!(both(&world, &old, &[]).await.1, port);
    assert_eq!(both(&world, &new, &[]).await.1, port);
}

#[tokio::test]
async fn a_damaged_number_is_replaced_but_an_unreadable_one_is_an_error() {
    let world = World::new().await;
    let folder = world.create_for("feat/PAY-1").await;
    let other = world.create_for("feat/PAY-2").await;
    let (_, port) = both(&world, &folder, &[]).await;
    for damaged in ["", "x", "80\n", "30000\n", "61217\n", "99999\n"] {
        fs::write(folder.path().join(FILE), damaged).expect("write");
        assert_eq!(both(&world, &folder, &[]).await.1, port, "{damaged}");
    }

    // Nobody knows which port this one has.
    let file = other.path().join(FILE);
    fs::create_dir(&file).expect("create");
    let failed = world.folders.own_variables(&folder, Vec::new()).await;
    let text = failed.expect_err("should fail").to_string();
    assert!(text.contains(&file.display().to_string()), "{text}");
}

#[tokio::test]
async fn nothing_of_it_is_seen_by_git_or_by_others() {
    let world = World::new().await;
    let folder = world.create().await;
    both(&world, &folder, &[]).await;
    let status = world.git_in(folder.path(), &["status", "--porcelain", "--ignored"]);
    assert_eq!(status, "");
    let rights = fs::metadata(folder.path().join(FILE)).expect("a file");
    assert_eq!(rights.permissions().mode() & 0o777, 0o600);
}

#[tokio::test]
async fn a_folder_below_has_the_same_and_one_elsewhere_has_none() {
    let world = World::new().await;
    let folder = world.create().await;
    let own = both(&world, &folder, &[]).await;
    let root = folder.path().ancestors().nth(3).expect("the root");
    let below = folder.path().join("src/deep");
    fs::create_dir_all(&below).expect("create");
    let link = world.path("link");
    symlink(folder.path(), &link).expect("link");
    let ask = async |place: &Path| {
        let found = variables_for_shell(root, place).await;
        assert_eq!(found.lacks, None);
        found.variables
    };

    assert_eq!(both_of(&ask(&below).await), own);
    assert_eq!(both_of(&ask(&link).await), own);
    let around = folder.path().parent().expect("a folder");
    let stray = around.join("stray");
    fs::create_dir(&stray).expect("create");
    // A repo that somebody made in the wrong place makes no work folder.
    fs::create_dir(around.join(".git")).expect("create");
    for place in [
        root,
        around,
        &stray,
        &world.path("remote"),
        Path::new("/no"),
    ] {
        assert_eq!(ask(place).await, [], "{}", place.display());
    }
}

#[tokio::test]
async fn the_name_of_a_branch_cannot_become_a_command() {
    let world = World::new().await;
    let branches = [
        "feat/$(touch,made)",
        "feat/a;b&c|d'e\"f`g`",
        "fix/%n!{x}<y>",
        "1-first",
        "-",
        "合計",
        "Übersicht/Ändern",
    ];
    for branch in branches {
        let folder = world.folders.folder_of(branch);
        fs::create_dir_all(folder.path().join(".git")).expect("create");
        let (name, _) = both(&world, &folder, &[]).await;
        let is_plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
        assert!(name.chars().all(is_plain), "{name}");
        assert!(name.starts_with(|c: char| c.is_ascii_lowercase()), "{name}");
        assert!(!name.contains("__") && name.len() <= 40, "{name}");
    }
}

#[tokio::test]
async fn a_long_branch_keeps_a_name_of_its_own() {
    let world = World::new().await;
    let long = "feat/PAY-142-round-the-totals-of-every-invoice-in-the-same-way".to_string();
    let branches = [
        format!("{long}-one"),
        format!("{long}-two"),
        format!("{long}-{}", "x".repeat(200)),
        format!("{long}-{}y", "x".repeat(200)),
        // They differ only in what a name can't have.
        "feat/PAY-1".into(),
        "feat/pay-1".into(),
        "feat/PAY_1".into(),
    ];
    // To the disk of a Mac, "PAY" and "pay" are the same folder.
    let count = branches.len() - usize::from(cfg!(target_os = "macos"));
    let mut names = Vec::new();
    for branch in &branches {
        let folder = world.folders.folder_of(branch);
        fs::create_dir_all(folder.path().join(".git")).expect("create");
        names.push(both(&world, &folder, &[]).await.0);
    }
    assert!(
        names[0].starts_with("feat_pay_142_round_the_totals_o_"),
        "{names:?}"
    );
    assert!(names[4].starts_with("feat_pay_1_"), "{names:?}");
    assert!(names.iter().all(|name| name.len() <= 40), "{names:?}");
    names.sort();
    names.dedup();
    assert_eq!(names.len(), count);
}

/// Both can use one database.
#[tokio::test]
async fn the_same_branch_of_two_repos_has_two_names_and_two_ports() {
    let world = World::new().await;
    let folder = world.create().await;
    let own = both(&world, &folder, &[]).await;
    let root = folder.path().ancestors().nth(3).expect("the root");
    let name = folder.path().file_name().expect("a name");
    let other = root.join("shop/api").join(name);
    fs::create_dir_all(other.join(".git")).expect("create");
    fs::copy(folder.path().join(FILE), other.join(FILE)).expect("copy");
    let found = both_of(&variables_for_shell(root, &other).await.variables);
    assert_ne!(found.0, own.0);
    assert_ne!(found.1, own.1);
}

/// Both can use one database, and the terminals of both use the ports of this computer.
#[tokio::test]
async fn the_same_story_in_two_profiles_has_two_names_and_two_ports() {
    let world = World::new().await;
    let ask = async |profile: &str| {
        let root = world.path(profile).join("work");
        let folder = root.join("shop/pay/feat~PAY-1");
        fs::create_dir_all(folder.join(".git")).expect("create");
        let found = both_of(&variables_for_shell(&root, &folder).await.variables);
        fs::remove_file(folder.join(FILE)).expect("remove");
        found
    };
    let (one, two) = (ask("default").await, ask("work").await);
    assert_ne!(one.0, two.0);
    assert_ne!(one.1, two.1);
    // Somebody moves the data folder.
    assert_eq!(ask("elsewhere/default").await, one);
}

/// The port can be in use by now, whoever asks first.
#[tokio::test]
async fn a_folder_from_the_trash_takes_no_port_away() {
    let world = World::new().await;
    let old = world.create_for("feat/PAY-1").await;
    let (_, port) = both(&world, &old, &[]).await;
    let trashed = world.remove(&old).await.expect("should remove");
    let new = world.create_for("feat/PAY-2").await;
    let others: Vec<u16> = (20_000..30_000).filter(|other| *other != port).collect();
    assert_eq!(both(&world, &new, &others).await.1, port);

    world.folders.restore(&trashed).await.expect("restore");

    assert_eq!(both(&world, &new, &[]).await.1, port);
    assert_ne!(both(&world, &old, &[]).await.1, port);
    assert_eq!(both(&world, &new, &[]).await.1, port);
}

/// The disk of the data folder can be too small for all repos.
#[tokio::test]
async fn a_repo_or_an_owner_behind_a_link_has_both_too() {
    for depth in [1, 2] {
        let world = World::new().await;
        let folder = world.create().await;
        let before = both(&world, &folder, &[]).await;
        let part = folder.path().ancestors().nth(depth).expect("a folder");
        let disk = world.path("disk");
        fs::rename(part, &disk).expect("move");
        symlink(&disk, part).expect("link");
        for _ in 0..2 {
            assert_eq!(both(&world, &folder, &[]).await, before, "{depth}");
        }
        let root = folder.path().ancestors().nth(3).expect("the root");
        let shell = variables_for_shell(root, folder.path()).await;
        assert_eq!(shell, ForShell::default());
    }
}

/// Such as after the owner got another name.
#[tokio::test]
async fn a_folder_with_two_names_is_no_other_one() {
    let world = World::new().await;
    let folder = world.create().await;
    let before = both(&world, &folder, &[]).await;
    let owner = folder.path().ancestors().nth(2).expect("the owner");
    let link = owner.with_file_name("old");
    symlink(owner, &link).expect("link");
    assert_eq!(both(&world, &folder, &[]).await, before);
    let root = owner.parent().expect("the root");
    let name = folder.path().strip_prefix(owner).expect("below");
    let shell = variables_for_shell(root, &link.join(name)).await;
    assert_eq!(both_of(&shell.variables), before);

    // The other way round, a story still has the same name in both.
    fs::remove_file(&link).expect("remove");
    fs::rename(owner, &link).expect("rename");
    symlink(&link, owner).expect("link");
    let shell = variables_for_shell(root, folder.path()).await;
    let own = both(&world, &folder, &[]).await;
    assert_eq!(both_of(&shell.variables), own);
}

/// Nobody can say that such a shell is in no work folder.
#[tokio::test]
async fn a_path_that_can_not_be_read_is_an_error() {
    let world = World::new().await;
    let root = world.path("data/work");
    let around = world.path("around");
    symlink(&around, &around).expect("a link to itself");
    let shell = variables_for_shell(&root, &around).await;
    assert_eq!(shell.variables, []);
    let why = shell.lacks.expect("a reason").to_string();
    assert!(why.contains(&around.display().to_string()), "{why}");

    let folder = root.join("shop/pay/feat");
    fs::create_dir_all(&folder).expect("create");
    symlink(".git", folder.join(".git")).expect("a link to itself");
    let shell = variables_for_shell(&root, &folder).await;
    assert!(shell.lacks.is_some(), "{shell:?}");
}

/// Somebody has a folder with the name of ours there.
#[tokio::test]
async fn nothing_is_changed_beside_the_target_of_a_link() {
    let world = World::new().await;
    let folder = world.create().await;
    let before = both(&world, &folder, &[]).await;
    let root = folder.path().ancestors().nth(3).expect("the root");
    let theirs = world.path("disk/git");
    fs::create_dir_all(&theirs).expect("create");
    fs::set_permissions(&theirs, fs::Permissions::from_mode(0o755)).expect("chmod");
    fs::rename(root, world.path("disk/work")).expect("move");
    symlink(world.path("disk/work"), root).expect("link");

    assert_eq!(both(&world, &folder, &[]).await, before);
    let shell = variables_for_shell(root, folder.path()).await;
    assert_eq!(both_of(&shell.variables), before);

    let rights = fs::metadata(&theirs).expect("a folder").permissions();
    assert_eq!(rights.mode() & 0o777, 0o755);
    assert_eq!(fs::read_dir(&theirs).expect("read").count(), 0);
}

/// It has nothing to do with this story.
#[tokio::test]
async fn while_others_get_their_ports_a_story_says_so() {
    let world = World::new().await;
    let folder = world.create().await;
    both(&world, &folder, &[]).await;
    let lock = fs::File::open(world.path("data/git/ports")).expect("the lock");
    lock.lock().expect("lock");
    let busy = world.folders.own_variables(&folder, Vec::new()).await;
    assert_eq!(busy, Err(GitError::PortsBusy));
}

#[tokio::test]
async fn a_work_folder_that_is_gone_has_none() {
    let world = World::new().await;
    let folder = world.create().await;
    fs::remove_dir_all(folder.path()).expect("remove");
    let gone = world.folders.own_variables(&folder, Vec::new()).await;
    assert!(matches!(gone, Err(GitError::Missing(_))), "{gone:?}");
}

/// Each time it is in another folder, and whatever has this name should be found again.
#[tokio::test]
async fn work_folders_apart_have_one_name_that_no_story_has() {
    let world = World::new().await;
    let base = world.commit_of("remote", "main");
    let mut names = Vec::new();
    for (aside, branch) in [("one", "a-check-1"), ("two", "a-check-2")] {
        let folders = world.folders.apart(&world.path(aside), "a-check");
        let made = folders.create(branch, &base).await.expect("create");
        let own = folders.own_variables(&made.folder, Vec::new()).await;
        names.push(both_of(&own.expect("should have some")).0);
    }
    assert_eq!(names[0], names[1]);
    assert!(names[0].starts_with("a_check_"), "{names:?}");
    let story = world.create_for("a-check").await;
    assert_ne!(both(&world, &story, &[]).await.0, names[0]);
}
