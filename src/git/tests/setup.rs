//! What a setup may change in a work folder, and when it runs again.

use std::fs;
use std::path::{Path, PathBuf};

use super::given::{FILE, give, original, story};
use super::story::Story;
use super::world::{World, has_sandbox};
use crate::git::{AgentGit, Busy, GitError, Had, NotGiven, Setup, SetupFiles, WhyNot};

const COMMAND: &str = "npm ci";

/// Main has a lock file and ignores logs and `.env*`.
async fn locked() -> Option<Story> {
    let story = Story::with_files(&[
        (".gitignore", "*.log\n.env*\n"),
        ("package-lock.json", "1\n"),
        ("old.txt", "old\n"),
    ])
    .await;
    has_sandbox(&story.world.git).then_some(story)
}

async fn begin(story: &Story, command: &str) -> Setup {
    let git = story.world.root.join("setup-git");
    let _ = fs::remove_dir_all(&git);
    fs::create_dir(&git).expect("folder");
    let begun = story
        .world
        .folders
        .begin_setup(&story.folder, command, &git);
    begun.await.expect("should look")
}

pub async fn begins(story: &Story, command: &str) -> AgentGit {
    match begin(story, command).await {
        Setup::Ready(git) => git,
        other => panic!("should begin: {other:?}"),
    }
}

pub async fn end(story: &Story, has_worked: bool) -> SetupFiles {
    let ended = story.world.folders.end_setup(&story.folder, has_worked);
    ended.await.expect("should look").unwrap_or_default()
}

fn paths(names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(PathBuf::from).collect()
}

fn changed(names: &[&str], new: &[&str]) -> SetupFiles {
    SetupFiles {
        changed: paths(names),
        new: paths(new),
        lost: Vec::new(),
    }
}

fn left_over(names: &[&str], new: &[&str]) -> Setup {
    Setup::LeftOver(changed(names, new))
}

#[tokio::test]
async fn a_setup_runs_once_as_long_as_nothing_changed() {
    let Some(story) = locked().await else { return };
    story.write("work.rs", "of the agent\n");
    begins(&story, COMMAND).await;
    story.write("install.log", "ignored\n");
    assert_eq!(end(&story, true).await, SetupFiles::default());

    // The agent goes on with its work.
    story.write("package-lock.json", "of the agent\n");
    assert_eq!(begin(&story, COMMAND).await, Setup::Already);

    begins(&story, "npm install").await;
    end(&story, false).await;
    begins(&story, "npm install").await;
    end(&story, true).await;
    assert_eq!(begin(&story, "npm install").await, Setup::Already);
    begins(&story, COMMAND).await;
}

#[tokio::test]
async fn a_new_copy_of_a_file_needs_the_setup_again() {
    let story = story().await;
    if !has_sandbox(&story.world.git) {
        return;
    }
    begins(&story, COMMAND).await;
    end(&story, true).await;
    give(&story, &[FILE]).await.expect("give");
    begins(&story, COMMAND).await;
    end(&story, true).await;
    give(&story, &[FILE]).await.expect("give");
    assert_eq!(begin(&story, COMMAND).await, Setup::Already);

    original(&story, FILE, "VALUE=another one\n");
    give(&story, &[FILE]).await.expect("give");
    begins(&story, COMMAND).await;
}

/// Else it would get into the pull request as if the agent had written it.
#[tokio::test]
async fn what_a_setup_changed_stops_the_next_one() {
    let Some(story) = locked().await else { return };
    story.write("work.rs", "of the agent\n");
    begins(&story, COMMAND).await;
    story.write("package-lock.json", "2\n");
    story.write("made.txt", "new\n");
    story.write("work.rs", "of the setup\n");
    fs::remove_file(story.path("old.txt")).expect("remove");

    let all = ["made.txt", "old.txt", "package-lock.json", "work.rs"];
    let new = ["made.txt", "work.rs"];
    assert_eq!(end(&story, true).await, changed(&all, &new));
    assert_eq!(begin(&story, COMMAND).await, left_over(&all, &new));
    // Also with another command.
    assert_eq!(begin(&story, "true").await, left_over(&all, &new));

    story.write("old.txt", "old\n");
    story.write("work.rs", "of the agent\n");
    fs::remove_file(story.path("made.txt")).expect("remove");
    let rest = left_over(&["package-lock.json"], &[]);
    assert_eq!(begin(&story, COMMAND).await, rest);
    // The user has seen it, and keeps it.
    story.commit(&story.start).await;
    begins(&story, COMMAND).await;
}

#[tokio::test]
async fn a_change_that_a_setup_takes_back_is_named_too() {
    let Some(story) = locked().await else { return };
    story.write("package-lock.json", "of the agent\n");
    begins(&story, COMMAND).await;
    story.write("package-lock.json", "1\n");
    let lost = SetupFiles {
        lost: paths(&["package-lock.json"]),
        ..SetupFiles::default()
    };
    assert_eq!(end(&story, true).await, lost);
    begins(&story, COMMAND).await;
}

/// Nobody finds them later, and whoever was to be told may be gone by then.
#[tokio::test]
async fn lost_changes_stay_noted_until_somebody_was_told() {
    let Some(story) = locked().await else { return };
    let folders = &story.world.folders;
    let lost = async || folders.lost_by_setup(&story.folder).await.expect("a note");
    let undone = paths(&["package-lock.json"]);
    // Also of one that was cut off, for which the next one looks.
    for is_cut in [true, false] {
        story.write("package-lock.json", "of the agent\n");
        begins(&story, COMMAND).await;
        story.write("package-lock.json", "1\n");
        if !is_cut {
            end(&story, false).await;
        }
        let left = folders.left_by_setup(&story.folder).await;
        assert_eq!(left, Ok(None));
        assert_eq!(lost().await, undone);
        begins(&story, COMMAND).await;
        end(&story, true).await;
        assert_eq!(lost().await, undone);
        folders.told_of_lost(&story.folder).await.expect("a note");
        assert_eq!(lost().await, paths(&[]));
        begins(&story, "npm install").await;
        end(&story, true).await;
    }
}

/// The user can do that in a terminal of their own while the setup runs.
#[tokio::test]
async fn what_somebody_commits_meanwhile_is_not_lost() {
    let Some(story) = locked().await else { return };
    story.write("package-lock.json", "of the agent\n");
    story.write("work.rs", "of the agent\n");
    fs::remove_file(story.path("old.txt")).expect("remove");
    begins(&story, COMMAND).await;
    story.commit(&story.start).await;
    assert_eq!(end(&story, true).await, SetupFiles::default());

    // One of the two is gone.
    story.write("package-lock.json", "again\n");
    story.write("work.rs", "again\n");
    begins(&story, "npm install").await;
    story.git(&["checkout", "--quiet", "HEAD", "--", "package-lock.json"]);
    story.git(&["add", "work.rs"]);
    story.git(&["commit", "--quiet", "-m", "by hand"]);
    let files = end(&story, true).await;
    assert_eq!(files.lost, paths(&["package-lock.json"]));
}

/// The engine can crash while it runs.
#[tokio::test]
async fn a_setup_cut_short_is_no_setup() {
    let Some(story) = locked().await else { return };
    story.write("work.rs", "of the agent\n");
    begins(&story, COMMAND).await;
    let folders = &story.world.folders;
    let had = folders.has_had(&story.folder, &story.world.root, Some(COMMAND), &[]);
    assert_eq!(had.await.expect("a look"), Had::RunsAgain);
    begins(&story, COMMAND).await;
    story.write("package-lock.json", "2\n");
    let rest = left_over(&["package-lock.json"], &[]);
    assert_eq!(begin(&story, COMMAND).await, rest);
    assert_eq!(begin(&story, COMMAND).await, rest);
    story.write("package-lock.json", "1\n");
    begins(&story, COMMAND).await;
    end(&story, true).await;
    assert_eq!(begin(&story, COMMAND).await, Setup::Already);

    // Another one, that can have undone what this one did.
    begins(&story, "npm install").await;
    begins(&story, COMMAND).await;
    end(&story, true).await;

    let ended = story.world.folders.end_setup(&story.folder, true).await;
    assert!(ended.is_err(), "none has begun");
}

#[tokio::test]
async fn without_a_sandbox_no_setup_begins() {
    let mut world = World::new().await;
    world.git = world.git.clone().without_sandbox();
    world.link().await;
    let folder = world.create().await;
    let git = world.root.join("setup-git");
    let begun = world.folders.begin_setup(&folder, COMMAND, &git).await;
    assert_eq!(begun, Err(GitError::NoSandbox));
}

#[tokio::test]
async fn a_note_that_nobody_can_read_is_an_error() {
    let Some(story) = locked().await else { return };
    begins(&story, COMMAND).await;
    end(&story, true).await;
    let note = story.path(".git/cruisectl-setup.json");
    let text = fs::read_to_string(&note).expect("a note");
    let folders = &story.world.folders;
    for wrong in [
        String::new(),
        text.replace("\"version\":1", "\"version\":2"),
    ] {
        fs::write(&note, wrong).expect("write");
        let git = story.world.root.join("other-git");
        let begun = folders.begin_setup(&story.folder, "x", &git).await;
        let error = begun.expect_err("nobody can read it");
        let way_out = "Undo what the setup may have changed in the work folder, delete this note, \
                       and try again.";
        let text = error.to_string();
        assert!(text.contains(way_out), "{text}");
        assert!(text.contains(".git/cruisectl-setup.json"), "{text}");
        // Also without a command.
        assert_eq!(folders.left_by_setup(&story.folder).await, Err(error));
    }
    fs::remove_file(&note).expect("delete");
    assert_eq!(folders.left_by_setup(&story.folder).await, Ok(None));
    begins(&story, COMMAND).await;
}

/// Such as all packages, in a folder that nobody ignores.
#[tokio::test]
async fn thousands_of_files_are_no_way_into_a_dead_end() {
    const MANY: usize = 1500;
    let Some(story) = locked().await else { return };
    let fill = |folder: &str| {
        for number in 0..MANY {
            let name = format!("{folder}/some-long-name-of-a-package-{number}/index.js");
            story.write(&name, format!("{number}\n"));
        }
    };
    fill("of-the-agent");
    begins(&story, COMMAND).await;
    assert_eq!(end(&story, true).await, SetupFiles::default());
    assert_eq!(begin(&story, COMMAND).await, Setup::Already);

    begins(&story, "npm install").await;
    fill("packages");
    let files = end(&story, true).await;
    assert_eq!((files.changed.len(), files.new.len()), (MANY, MANY));
    let again = begin(&story, "npm install").await;
    assert_eq!(again, Setup::LeftOver(files));
    fs::remove_dir_all(story.path("packages")).expect("delete");
    begins(&story, "npm install").await;
}

/// The obvious answer to a setup that makes trouble is to take it out of the settings.
#[tokio::test]
async fn what_is_left_over_counts_without_a_command_too() {
    let Some(story) = locked().await else { return };
    let folders = &story.world.folders;
    let left = async || folders.left_by_setup(&story.folder).await.expect("a look");
    assert_eq!(left().await, None);
    begins(&story, COMMAND).await;
    story.write("package-lock.json", "2\n");
    end(&story, true).await;
    for _ in 0..2 {
        assert_eq!(left().await, Some(changed(&["package-lock.json"], &[])));
    }
    story.write("package-lock.json", "1\n");
    assert_eq!(left().await, None);

    // One that was cut off has changed nothing, and then the agent works.
    begins(&story, COMMAND).await;
    assert_eq!(left().await, None);
    story.write("package-lock.json", "of the agent\n");
    begins(&story, COMMAND).await;
}

#[tokio::test]
async fn while_git_is_at_work_nothing_is_compared() {
    let Some(story) = locked().await else { return };
    let folders = &story.world.folders;
    let lock = story.path(".git/index.lock");
    let busy = GitError::from(Busy::GitRunning);
    let git = story.world.root.join("other-git");
    fs::create_dir(&git).expect("folder");
    fs::write(&lock, "").expect("write");
    let begun = folders.begin_setup(&story.folder, COMMAND, &git).await;
    assert_eq!(begun, Err(busy.clone()));
    fs::remove_file(&lock).expect("delete");

    begins(&story, COMMAND).await;
    fs::write(&lock, "").expect("write");
    let ended = folders.end_setup(&story.folder, true).await;
    assert_eq!(ended, Err(busy.clone()));
    let left = folders.left_by_setup(&story.folder).await;
    assert_eq!(left, Err(busy));
    fs::remove_file(&lock).expect("delete");
    // It is still there to be ended.
    assert_eq!(end(&story, true).await, SetupFiles::default());
}

/// With the work of the agent, and so that nothing of its own comes back.
#[tokio::test]
async fn a_setup_has_a_git_folder_of_its_own() {
    let Some(story) = locked().await else { return };
    story.write("work.rs", "of the agent\n");
    let agent = begins(&story, COMMAND).await;
    let world = &story.world;
    let head = world.agent_git(&agent, &["rev-parse", "HEAD"]);
    assert_eq!(head, story.start.to_string());
    let status = world.agent_git(&agent, &["status", "--porcelain"]);
    assert_eq!(status, "A  work.rs");
    world.agent_git(&agent, &["commit", "--quiet", "-m", "setup"]);

    assert_eq!(end(&story, true).await, SetupFiles::default());
    world.folders.import(&story.folder).await.expect("import");
    assert_eq!(story.head(), story.start);
}

#[tokio::test]
async fn the_folders_of_submodules_are_covered() {
    let Some(story) = locked().await else { return };
    let id = story.start.to_string();
    let entry = format!("160000,{id},parts/lib");
    story.git(&["update-index", "--add", "--cacheinfo", &entry]);
    story.git(&["commit", "--quiet", "-m", "a submodule"]);
    fs::create_dir_all(story.path("parts/lib")).expect("folder");
    let agent = begins(&story, COMMAND).await;
    assert_eq!(agent.submodules, [story.path("parts/lib")]);
}

/// The copy for the tests must not have a file that the next commit lacks.
#[tokio::test]
async fn names_are_checked_before_files_are_in_a_copy() {
    let story = story().await;
    let folders = &story.world.folders;
    let (from, copy) = (story.world.path("repo"), story.world.path("copy"));
    fs::create_dir(&copy).expect("folder");
    let check = async |names: &[&str]| {
        let names: Vec<String> = names.iter().map(ToString::to_string).collect();
        folders.give_copy(&story.folder, &copy, &from, &names).await
    };
    check(&[]).await.expect("nothing");
    match check(&[FILE, "notes.txt", "../a"]).await {
        Err(GitError::NotGiven(NotGiven(files))) => {
            let paths: Vec<_> = files.iter().map(|(path, _)| path.as_path()).collect();
            assert_eq!(paths, [Path::new("../a"), Path::new("notes.txt")]);
            assert!(matches!(files[0].1, WhyNot::Outside));
        }
        other => panic!("should be refused: {other:?}"),
    }
    assert!(!copy.join("config").exists());
}
