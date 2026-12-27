//! What each story has for itself.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

use super::world::World;
use crate::git::{GitError, WorkFolder, own_variables};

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
        let found = own_variables(root, place, Vec::new()).await;
        found.expect("can be read")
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
    assert_eq!(names.len(), branches.len());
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
    let found = own_variables(root, &other, Vec::new()).await;
    let found = both_of(&found.expect("should have some"));
    assert_ne!(found.0, own.0);
    assert_ne!(found.1, own.1);
}

#[tokio::test]
async fn two_profiles_seldom_give_the_same_port() {
    let (one, two) = (World::new().await, World::new().await);
    let folders = [
        one.create_for("feat/PAY-1").await,
        two.create_for("feat/PAY-2").await,
    ];
    let first = both(&one, &folders[0], &[]).await;
    assert_ne!(first.1, both(&two, &folders[1], &[]).await.1);
}

#[tokio::test]
async fn a_work_folder_that_is_gone_has_none() {
    let world = World::new().await;
    let folder = world.create().await;
    fs::remove_dir_all(folder.path()).expect("remove");
    let gone = world.folders.own_variables(&folder, Vec::new()).await;
    assert!(matches!(gone, Err(GitError::Missing(_))), "{gone:?}");
}
