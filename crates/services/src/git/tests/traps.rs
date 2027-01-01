//! Settings and files in a work folder and in the Git folder of an agent ask
//! Git to run a program or to talk to another address. The program here only
//! leaves a mark.

use std::fs;

use super::trapped::{HOOKS, SETTINGS, Trapped};
use crate::git::{Address, Kept, WorkFolder};

/// A work folder whose files ask for every kind of driver.
async fn trapped_folder() -> (Trapped, WorkFolder) {
    let trapped = Trapped::new().await;
    let folder = trapped.world.create().await;
    let write = |name: &str, text: &str| {
        fs::write(folder.path().join(name), text).expect("write");
    };
    write(".gitattributes", "* diff=evil merge=evil\n");
    write(
        ".gitmodules",
        "[submodule \"lib\"]\npath = lib\nurl = https://example.invalid/lib\n",
    );
    trapped.world.git_in(folder.path(), &["add", "."]);
    trapped.world.work(&folder, "round.rs");
    // Not in the repo, so a push is still allowed.
    let attributes = folder.path().join(".git/info/attributes");
    fs::write(attributes, "* filter=evil\n*.bin filter=lfs\n").expect("write");
    (trapped, folder)
}

fn append(folder: &WorkFolder, name: &str, text: &str) {
    let file = folder.path().join(".git").join(name);
    let old = fs::read_to_string(&file).unwrap_or_default();
    fs::create_dir_all(file.parent().expect("folder")).expect("folder");
    fs::write(file, format!("{old}\n{text}\n")).expect("write");
}

#[tokio::test]
async fn no_setting_of_the_clone_runs_a_program_or_changes_the_address() {
    let (mut trapped, folder) = trapped_folder().await;
    let start = trapped.world.save();
    for setting in SETTINGS {
        trapped.world.rewind(&start).await;
        append(&folder, "config", &trapped.filled(setting));
        if setting.contains("worktreeConfig") {
            let trap = trapped.filled("[core]\nfsmonitor = {trap}\nhooksPath = {hooks}");
            append(&folder, "config.worktree", &trap);
        }

        trapped.use_everything(&folder, setting).await;

        trapped.assert_untouched(setting);
    }
}

#[tokio::test]
async fn hooks_and_attributes_in_the_git_folder_do_nothing() {
    let (trapped, folder) = trapped_folder().await;
    let world = &trapped.world;
    let name = folder.path().strip_prefix(&world.root).expect("inside");
    let name = name.to_str().expect("text");
    for hook in HOOKS {
        let mark = fs::read_to_string(&trapped.trap).expect("trap");
        world.script(&format!("{name}/.git/hooks/{hook}"), &mark);
    }
    let filter = trapped.filled("[filter \"evil\"]\nclean = {trap}\nsmudge = {trap}");
    append(&folder, "config", &filter);

    trapped.use_everything(&folder, "hooks").await;

    trapped.assert_untouched("hooks");
}

/// The files that a repo picks for a filter are up to the repo, so not even a
/// filter of the user runs.
#[tokio::test]
async fn filters_and_monitors_of_the_user_do_nothing() {
    let (trapped, folder) = trapped_folder().await;
    let settings = "[filter \"lfs\"]\nclean = {trap}\nsmudge = {trap}\nprocess = {trap}\n\
        [filter \"evil\"]\nclean = {trap}\nsmudge = {trap}\n\
        [core]\nfsmonitor = {trap}\nhooksPath = {hooks}\n[push]\ngpgSign = true\n\
        [gpg]\nprogram = {trap}\n[protocol \"ext\"]\nallow = always";
    trapped
        .world
        .append("home/settings", &trapped.filled(settings));

    trapped.use_everything(&folder, "user").await;

    trapped.assert_untouched("user");
}

/// Git takes a short address for the name of a file with another address.
#[tokio::test]
async fn an_old_file_for_a_remote_does_not_change_the_address() {
    let mut trapped = Trapped::new().await;
    let root = trapped.world.root.display().to_string();
    let short = format!("[url \"{root}/\"]\ninsteadOf = work:");
    trapped.world.append("home/settings", &short);
    trapped.world.repo.address = Address::parse("work:remote").expect("address");
    trapped.world.link().await;
    let other = trapped.filled("URL: {other}\nPush: refs/heads/*:refs/heads/*\n");
    let folder = trapped.world.create().await;
    trapped.world.work(&folder, "round.rs");
    append(&folder, "remotes/work:remote", &other);
    append(
        &folder,
        "branches/work:remote",
        &trapped.filled("{other}\n"),
    );
    // Not even in the repo of the user.
    trapped.world.write("repo/.git/remotes/work:remote", &other);

    trapped.use_everything(&folder, "remotes").await;

    trapped.assert_untouched("remotes");
}

#[tokio::test]
async fn a_repo_inside_of_the_work_folder_runs_nothing() {
    let (trapped, folder) = trapped_folder().await;
    let world = &trapped.world;
    world.git_in(folder.path(), &["init", "--quiet", "lib"]);
    let lib = folder.path().join("lib");
    world.git_in(&lib, &["commit", "--quiet", "--allow-empty", "-m", "lib"]);
    world.git_in(folder.path(), &["add", "lib"]);
    world.git_in(folder.path(), &["commit", "--quiet", "-m", "lib"]);
    let trap = trapped.filled("[core]\nfsmonitor = {trap}\n[filter \"evil\"]\nclean = {trap}");
    fs::write(lib.join(".git/config"), trap).expect("write");

    let state = world.folders.state(&folder, None).await.expect("state");
    let kept = world.remove(&folder).await;

    assert_eq!(state.changed, 1);
    assert_eq!(kept, Err(Kept::Changes(1)));
    world.push(&folder).await.expect("push");
    trapped.assert_untouched("submodule");
}

/// Shows that the traps are real: a plain Git walks into them.
#[tokio::test]
async fn a_plain_git_is_caught() {
    let push: &[&str] = &["push", "{remote}", "HEAD:refs/heads/x"];
    let cases: [(&str, &[&str]); 11] = [
        ("[core]\nfsmonitor = {trap}", &["status"]),
        ("[core]\nhooksPath = {hooks}", push),
        (
            "[filter \"evil\"]\nclean = {trap}",
            &["add", "--renormalize", "."],
        ),
        (
            "[filter \"evil\"]\nsmudge = {trap}",
            &["checkout", "origin/main", "--", "total.rs"],
        ),
        ("[diff]\nexternal = {trap}", &["diff", "HEAD~1"]),
        ("[alias]\nst = !{trap}", &["st"]),
        (
            "[url \"ext::{trap} \"]\ninsteadOf = {remote}\n[protocol \"ext\"]\nallow = always",
            push,
        ),
        ("[url \"{other}\"]\ninsteadOf = {remote}", push),
        ("[url \"{other}\"]\npushInsteadOf = {remote}", push),
        (
            "[remote \"{remote}\"]\nurl = {remote}\nreceivepack = {trap}",
            push,
        ),
        ("[remote \"{remote}\"]\nurl = {other}", push),
    ];
    for (setting, words) in cases {
        let (trapped, folder) = trapped_folder().await;
        append(&folder, "config", &trapped.filled(setting));
        fs::write(folder.path().join("total.rs"), "changed\n").expect("write");
        trapped.clear();
        let words: Vec<String> = words.iter().map(|word| trapped.filled(word)).collect();
        let words: Vec<&str> = words.iter().map(String::as_str).collect();

        trapped.world.try_git(folder.path(), &words);

        let elsewhere = trapped.world.git_in("other", &["for-each-ref"]);
        assert!(
            trapped.marks().is_some() || !elsewhere.is_empty(),
            "{setting}"
        );
    }

    let (trapped, folder) = trapped_folder().await;
    let broken = trapped.filled("[include]\npath = {broken}");
    append(&folder, "config", &broken);
    let status = trapped.world.try_git(folder.path(), &["status"]).status;
    assert!(!status.success(), "it reads the settings");
}
