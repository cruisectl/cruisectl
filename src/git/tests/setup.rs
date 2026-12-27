//! What a setup may change in a work folder, and when it runs again.

use std::fs;
use std::path::{Path, PathBuf};

use super::given::{FILE, give, original, story};
use super::story::Story;
use super::world::{World, has_sandbox};
use crate::git::{AgentGit, GitError, NotGiven, Setup, SetupFiles, WhyNot};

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

async fn begins(story: &Story, command: &str) -> AgentGit {
    match begin(story, command).await {
        Setup::Ready(git) => git,
        other => panic!("should begin: {other:?}"),
    }
}

async fn end(story: &Story, has_worked: bool) -> Vec<PathBuf> {
    let ended = story.world.folders.end_setup(&story.folder, has_worked);
    ended.await.expect("should look").map_or(vec![], |x| x.0)
}

fn left_over(names: &[&str]) -> Setup {
    Setup::LeftOver(SetupFiles(names.iter().map(PathBuf::from).collect()))
}

#[tokio::test]
async fn a_setup_runs_once_as_long_as_nothing_changed() {
    let Some(story) = locked().await else { return };
    story.write("work.rs", "of the agent\n");
    begins(&story, COMMAND).await;
    story.write("install.log", "ignored\n");
    assert_eq!(end(&story, true).await, [""; 0].map(PathBuf::from));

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
    assert_eq!(end(&story, true).await, all.map(PathBuf::from));
    assert_eq!(begin(&story, COMMAND).await, left_over(&all));
    // Also with another command.
    assert_eq!(begin(&story, "true").await, left_over(&all));

    story.write("old.txt", "old\n");
    story.write("work.rs", "of the agent\n");
    fs::remove_file(story.path("made.txt")).expect("remove");
    let rest = left_over(&["package-lock.json"]);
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
    let named = end(&story, true).await;
    assert_eq!(named, [Path::new("package-lock.json")]);
    begins(&story, COMMAND).await;
}

/// The engine can crash while it runs.
#[tokio::test]
async fn a_setup_cut_short_is_no_setup() {
    let Some(story) = locked().await else { return };
    story.write("work.rs", "of the agent\n");
    begins(&story, COMMAND).await;
    begins(&story, COMMAND).await;
    story.write("package-lock.json", "2\n");
    let rest = left_over(&["package-lock.json"]);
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
    for wrong in [
        String::new(),
        text.replace("\"version\":1", "\"version\":2"),
    ] {
        fs::write(&note, wrong).expect("write");
        let git = story.world.root.join("other-git");
        let begun = story.world.folders.begin_setup(&story.folder, "x", &git);
        assert!(matches!(begun.await, Err(GitError::File { .. })));
    }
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

    assert_eq!(end(&story, true).await, [""; 0].map(PathBuf::from));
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
async fn names_are_checked_without_a_copy() {
    let story = story().await;
    let folders = &story.world.folders;
    let check = async |names: &[&str]| {
        let names: Vec<String> = names.iter().map(ToString::to_string).collect();
        folders.check_given(&story.folder, &names).await
    };
    check(&[]).await.expect("nothing");
    check(&[FILE]).await.expect("an ignored one");
    assert_eq!(story.read(FILE), None);
    match check(&[FILE, "notes.txt", "../a"]).await {
        Err(GitError::NotGiven(NotGiven(files))) => {
            let paths: Vec<_> = files.iter().map(|(path, _)| path.as_path()).collect();
            assert_eq!(paths, [Path::new("../a"), Path::new("notes.txt")]);
            assert!(matches!(files[0].1, WhyNot::Outside));
        }
        other => panic!("should be refused: {other:?}"),
    }
}
