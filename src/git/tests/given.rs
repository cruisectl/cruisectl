//! Files that Git ignores, in a work folder all the same.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use super::story::{Story, key_file};
use super::world::has_sandbox;
use crate::git::stops::watch;
use crate::git::{GitError, Given, NotGiven, WhyNot, give_copy};

pub const FILE: &str = "config/.env.test";
const SECRET: &str = "VALUE=made up 4711\n";
const MOST: usize = 5 * 1024 * 1024;

/// A repo that ignores `.env*`, with [`FILE`] in the user's folder.
pub async fn story() -> Story {
    let story = Story::with_files(&[(".gitignore", "*.log\n.env*\n/local\n")]).await;
    original(&story, FILE, SECRET);
    story
}

pub fn original(story: &Story, name: &str, text: &str) {
    story.world.write(&format!("repo/{name}"), text);
}

pub async fn give(story: &Story, names: &[&str]) -> Result<Given, GitError> {
    let names: Vec<String> = names.iter().map(ToString::to_string).collect();
    let from = story.world.path("repo");
    let folders = &story.world.folders;
    folders.give(&story.folder, &from, &names).await
}

/// Why each file wasn't copied. Nothing may be there then.
async fn refusals(story: &Story, names: &[&str]) -> Vec<(PathBuf, WhyNot)> {
    match give(story, names).await {
        Err(GitError::NotGiven(NotGiven(files))) => files,
        other => panic!("should be refused: {other:?}"),
    }
}

pub fn is_other(given: &Given) -> Vec<bool> {
    given.files.iter().map(|file| file.is_other).collect()
}

/// The names in our part of the Git folder.
pub fn ours(story: &Story) -> Vec<String> {
    let names = fs::read_dir(story.path(".git")).expect("a folder");
    let names = names.map(|entry| entry.expect("entry").file_name());
    let names = names.filter_map(|name| name.into_string().ok());
    names
        .filter(|name| name.starts_with("cruisectl-given"))
        .collect()
}

#[tokio::test]
async fn an_ignored_file_is_copied() {
    let story = story().await;
    original(&story, "run.log", "a script\n");
    let program = story.world.path("repo/run.log");
    fs::set_permissions(program, PermissionsExt::from_mode(0o755)).expect("chmod");
    let before = story.tree().await;

    let given = give(&story, &[FILE, "./run.log", "run.log"])
        .await
        .expect("give");

    let paths: Vec<_> = given.files.iter().map(|file| file.path.as_path()).collect();
    assert_eq!(paths, [Path::new(FILE), Path::new("run.log")]);
    assert_eq!(is_other(&given), [false, false]);
    assert_eq!(story.read(FILE).as_deref(), Some(SECRET));
    let mode = |name: &str| {
        let data = fs::metadata(story.path(name)).expect("a file");
        data.permissions().mode() & 0o777
    };
    assert_eq!((mode(FILE), mode("run.log")), (0o600, 0o700));
    assert_eq!(story.status(), "");
    assert_eq!(story.tree().await, before);
    assert_eq!(ours(&story), ["cruisectl-given.json"]);
}

#[tokio::test]
async fn without_a_name_nothing_is_copied() {
    let story = story().await;

    assert_eq!(give(&story, &[]).await, Ok(Given::default()));

    assert_eq!(story.read(FILE), None);
    assert!(ours(&story).is_empty());
}

#[tokio::test]
async fn a_file_that_git_would_take_is_refused() {
    let story = story().await;
    original(&story, "notes.txt", "mine\n");
    original(&story, "[a].txt", "mine\n");

    let why = refusals(&story, &["total.rs", "notes.txt", "[a].txt", FILE]).await;

    let expected = [
        ("total.rs", WhyNot::Known),
        ("notes.txt", WhyNot::NotIgnored),
        ("[a].txt", WhyNot::NotIgnored),
    ];
    assert_eq!(why, expected.map(|(path, why)| (path.into(), why)));
    assert_eq!(story.read(FILE), None);
    assert!(ours(&story).is_empty());
}

/// A commit has it, or the next one will, although a rule ignores it.
#[tokio::test]
async fn an_ignored_file_that_git_knows_is_refused() {
    let story = story().await;
    story
        .main_moves(&[("logs/main.log", "mine\n"), (":a.log", "mine\n")], &[])
        .await;
    for name in ["tip.log", "staged.log"] {
        original(&story, name, "mine\n");
        story.write(name, "from an agent\n");
    }
    story.git(&["add", "--force", "tip.log"]);
    story.git(&["commit", "--quiet", "-m", "by hand"]);
    story.git(&["add", "--force", "staged.log"]);

    // Deleted there, but nobody has committed that yet.
    story.git(&["rm", "--quiet", "--cached", "tip.log"]);

    // Git reads a sign at the start of a name as an order.
    for name in ["logs/main.log", ":a.log", "tip.log", "staged.log"] {
        let why = refusals(&story, &[name]).await;
        assert_eq!(why, [(name.into(), WhyNot::Known)]);
    }
}

/// Both are looked at: the agent can write to one, and the other counts after a merge.
#[tokio::test]
async fn a_rule_has_to_be_on_main_and_in_the_work_folder() {
    let story = story().await;
    let rules = story.read(".gitignore").expect("rules");
    story.write(".gitignore", "*.log\n");
    assert_eq!(
        refusals(&story, &[FILE]).await,
        [(FILE.into(), WhyNot::NotIgnored)]
    );

    story.write(".gitignore", format!("{rules}*.key\n"));
    original(&story, "a.key", "key\n");
    assert_eq!(
        refusals(&story, &["a.key"]).await,
        [("a.key".into(), WhyNot::NotIgnored)]
    );

    give(&story, &[FILE]).await.expect("give");
}

/// Whether main has the file isn't known then, and that isn't fine.
#[tokio::test]
async fn without_a_main_branch_nothing_is_copied() {
    let story = story().await;
    let remove = ["update-ref", "-d", "refs/heads/main"];
    story.world.git_in("remote", &remove);
    let store = story.world.folders.store();
    store.fetch().await.expect("fetch");

    let given = give(&story, &[FILE]).await;

    assert_eq!(given, Err(GitError::NoCommit("main".into())));
    assert_eq!(story.read(FILE), None);
}

#[tokio::test]
async fn one_file_that_cannot_be_copied_means_none_is() {
    let story = story().await;
    original(&story, "local/a", "a\n");
    let large = "x".repeat(MOST + 1);
    original(&story, "large.log", &large);
    original(&story, "fits.log", &large[1..]);

    let why = refusals(
        &story,
        &[FILE, "gone.log", "local", "large.log", "fits.log"],
    )
    .await;

    let expected = [
        ("gone.log", WhyNot::Missing),
        ("local", WhyNot::NoFile),
        ("large.log", WhyNot::TooLarge),
    ];
    assert_eq!(why, expected.map(|(path, why)| (path.into(), why)));
    assert_eq!((story.read(FILE), story.read("fits.log")), (None, None));
    assert!(ours(&story).is_empty());
    give(&story, &["fits.log"]).await.expect("exactly 5 MB");
}

#[tokio::test]
async fn many_large_files_are_too_much() {
    let story = story().await;
    let names: Vec<String> = (0..11).map(|at| format!("{at}.log")).collect();
    for name in &names {
        let file = fs::File::create(story.world.path("repo").join(name)).expect("a file");
        file.set_len(MOST as u64).expect("a size");
    }
    let names: Vec<&str> = names.iter().map(String::as_str).collect();

    let why = refusals(&story, &names).await;

    assert_eq!(why, [("10.log".into(), WhyNot::TooLarge)]);
    give(&story, &names[..10]).await.expect("exactly 50 MB");
}

#[tokio::test]
async fn nothing_outside_of_the_repo_is_copied() {
    let story = story().await;
    story.world.write("home/other.env", SECRET);
    let link = |to: &str, name: &str| {
        symlink(story.world.path(to), story.world.path("repo").join(name)).expect("link");
    };
    link("home/other.env", "out.log");
    link("repo/.git/config", "git.log");
    link("home", "local");
    let absolute = story.world.path("repo").join(FILE);
    let names = [
        "out.log",
        "git.log",
        "local/other.env",
        "../home/other.env",
        absolute.to_str().expect("text"),
        ".git/config",
        "config/.GIT/config",
        "",
    ];

    let mut why = refusals(&story, &names).await;

    why.sort_by_key(|(path, _)| names.iter().position(|name| path == Path::new(name)));
    assert_eq!(why, names.map(|name| (name.into(), WhyNot::Outside)));

    // One that stays inside is fine, and the copy is a file.
    link(&format!("repo/{FILE}"), "in.log");
    give(&story, &["in.log"]).await.expect("give");
    let copy = fs::symlink_metadata(story.path("in.log")).expect("a copy");
    assert!(copy.is_file());
}

/// An agent could let us write, read or delete somewhere else with it.
#[tokio::test]
async fn a_planted_link_is_not_followed() {
    let story = story().await;
    let elsewhere = story.world.path("home");
    symlink(&elsewhere, story.path("config")).expect("link");
    assert_eq!(
        refusals(&story, &[FILE]).await,
        [(FILE.into(), WhyNot::InTheWay)]
    );
    assert!(!elsewhere.join(".env.test").exists());

    fs::remove_file(story.path("config")).expect("delete");
    give(&story, &[FILE]).await.expect("give");
    fs::remove_dir_all(story.path("config")).expect("delete");
    symlink(&elsewhere, story.path("config")).expect("link");
    story.world.write("home/.env.test", SECRET);
    assert_eq!(
        refusals(&story, &[FILE]).await,
        [(FILE.into(), WhyNot::InTheWay)]
    );
    let given = give(&story, &[]).await.expect("give");
    // The link is there now, so our copy isn't.
    assert_eq!(given, Given::default());
    assert!(elsewhere.join(".env.test").exists());

    fs::remove_file(story.path("config")).expect("delete");
    fs::create_dir(story.path("config")).expect("folder");
    symlink(elsewhere.join("new"), story.path(FILE)).expect("link");
    assert_eq!(
        refusals(&story, &[FILE]).await,
        [(FILE.into(), WhyNot::InTheWay)]
    );
    assert!(!elsewhere.join("new").exists());
}

#[tokio::test]
async fn a_folder_or_a_file_in_the_way_is_named() {
    let story = story().await;
    story.write("local", "a file\n");
    original(&story, "local/a", "a\n");
    fs::create_dir(story.path("run.log")).expect("folder");
    original(&story, "run.log", "log\n");

    let why = refusals(&story, &["local/a", "run.log"]).await;

    let expected = ["local/a", "run.log"].map(|path| (path.into(), WhyNot::InTheWay));
    assert_eq!(why, expected);
}

#[tokio::test]
async fn a_newer_original_replaces_an_unchanged_copy() {
    let mut story = story().await;
    give(&story, &[FILE]).await.expect("give");
    original(&story, FILE, "VALUE=new\n");
    story.world.start_again().await;

    let given = give(&story, &[FILE]).await.expect("give");

    assert_eq!(is_other(&given), [false]);
    assert_eq!(story.read(FILE).as_deref(), Some("VALUE=new\n"));
    assert_eq!(ours(&story), ["cruisectl-given.json"]);
}

#[tokio::test]
async fn a_changed_copy_and_an_own_file_stay() {
    let story = story().await;
    original(&story, "own.log", "original\n");
    story.write("own.log", "own\n");
    give(&story, &[FILE]).await.expect("give");
    story.write(FILE, "VALUE=for this story\n");
    original(&story, FILE, "VALUE=new\n");

    let files = [FILE, "own.log"].map(|name| story.path(name));
    let is_there = move || assert!(files.iter().all(|file| file.exists()));
    let given = watch(is_there, give(&story, &[FILE, "own.log"])).await;

    assert_eq!(is_other(&given.expect("give")), [true, true]);
    assert_eq!(story.read(FILE).as_deref(), Some("VALUE=for this story\n"));
    assert_eq!(story.read("own.log").as_deref(), Some("own\n"));

    // It would be an unchanged copy if only the list of names counted.
    let given = give(&story, &[]).await.expect("give");
    assert_eq!(
        given.left,
        ["config/.env.test", "own.log"].map(PathBuf::from)
    );
    assert!(story.read(FILE).is_some() && story.read("own.log").is_some());
}

/// Whoever doesn't name a file any more doesn't want an agent to read it.
#[tokio::test]
async fn a_copy_that_is_not_named_any_more_goes() {
    let story = story().await;
    original(&story, "last.log", "log\n");
    give(&story, &[FILE, "last.log"]).await.expect("give");
    fs::remove_file(story.world.path("repo/last.log")).expect("delete");

    let given = give(&story, &[]).await.expect("give");

    assert_eq!(story.read(FILE), None);
    assert!(!story.path("config").exists());
    // The original is gone, so this is the only one.
    assert_eq!(given.left, [PathBuf::from("last.log")]);
    assert_eq!(story.read("last.log").as_deref(), Some("log\n"));
}

/// The message about such a file says not to name it any more.
#[tokio::test]
async fn a_copy_that_got_into_the_repo_stays_there() {
    let story = story().await;
    original(&story, "both.log", "log\n");
    give(&story, &[FILE, "both.log"]).await.expect("give");
    story.git(&["add", "--force", FILE]);
    story.git(&["commit", "--quiet", "-m", "by hand"]);
    story.git(&["add", "--force", "both.log"]);

    let given = give(&story, &[]).await.expect("give");

    assert_eq!(given, Given::default());
    assert_eq!(story.status(), "A  both.log");
}

#[tokio::test]
async fn a_list_that_cannot_be_read_is_no_empty_one() {
    let story = story().await;
    give(&story, &[FILE]).await.expect("give");
    for text in ["{", r#"{"version":2,"files":{}}"#] {
        story.write(".git/cruisectl-given.json", text);
        let given = give(&story, &[FILE]).await;
        assert!(matches!(given, Err(GitError::File { .. })), "{given:?}");
        assert_eq!(
            story.read(".git/cruisectl-given.json").as_deref(),
            Some(text)
        );
    }
}

#[tokio::test]
async fn an_agent_sees_the_copy_but_not_the_list() {
    let story = story().await;
    if !has_sandbox(&story.world.git) {
        return;
    }
    give(&story, &[FILE]).await.expect("give");
    let agent = story.world.prepare(&story.folder).await;
    let script = format!("cat {FILE} && ! ls .git/cruisectl-given.json");
    assert!(story.world.agent_runs(&agent, &script));
}

#[tokio::test]
async fn what_may_be_secret_is_known_by_name_and_content() {
    let story = story().await;
    original(&story, "plain.log", "log\n");
    let key = format!("text\n{}", key_file("PRIVATE KEY"));
    original(&story, "key.log", &key);
    original(&story, "changed.log", "log\n");
    story.write("changed.log", key);
    let names = [FILE, "plain.log", "key.log", "changed.log"];

    let given = give(&story, &names).await.expect("give");

    let secret: Vec<bool> = given.files.iter().map(|file| file.may_be_secret).collect();
    assert_eq!(secret, [true, false, true, true]);
}

/// Not in an error, in `Debug`, in Git or in a file that stays behind.
#[tokio::test]
async fn the_content_is_nowhere_else() {
    let story = story().await;
    let refused = give(&story, &[FILE, "gone.log"])
        .await
        .expect_err("missing");
    let given = give(&story, &[FILE]).await.expect("give");

    for text in [format!("{refused:?} {refused}"), format!("{given:?}")] {
        assert!(text.contains(".env.test") || text.contains("gone.log"));
        assert!(!text.contains("4711"), "{text}");
    }
    let found = std::process::Command::new("grep")
        .args(["-rl", "4711"])
        .arg(&story.world.root)
        .output()
        .expect("grep");
    let found = String::from_utf8_lossy(&found.stdout);
    let mut found: Vec<&str> = found.lines().collect();
    found.sort_unstable();
    let copy = story.path(FILE);
    let original = story.world.path("repo").join(FILE);
    let mut expected = [
        copy.to_str().expect("text"),
        original.to_str().expect("text"),
    ];
    expected.sort_unstable();
    assert_eq!(found, expected);
    // Objects are packed, so a search doesn't find it there.
    let id = story.git(&["hash-object", "--no-filters", FILE]);
    let objects = story
        .world
        .try_git(story.folder.path(), &["cat-file", "-e", &id]);
    assert!(!objects.status.success());
}

#[tokio::test]
async fn a_message_names_each_file_and_what_to_do() {
    let story = story().await;
    original(&story, "notes.txt", "mine\n");
    let refused = give(&story, &["notes.txt", "gone\u{1b}.log", "total.rs"]).await;
    assert_eq!(
        refused.expect_err("refused").to_string(),
        "No file was copied into the work folder. Missing in your folder of the repo: gone.log. \
         Create them there, or don't name them any more. Already in the repo: total.rs. The work \
         folder has them from there, so don't name them. Not ignored by Git, so they could get \
         into a commit: notes.txt. Add them to .gitignore on the main branch and in the work \
         folder."
    );
}

/// A copy for tests has what an agent has committed, so also its links.
#[tokio::test]
async fn a_copy_for_tests_gets_them_from_the_user() {
    let story = story().await;
    let from = story.world.path("repo");
    let (copy, elsewhere) = (story.world.path("copy"), story.world.path("home"));
    fs::create_dir(&copy).expect("folder");
    let give = async |name: &str| give_copy(&copy, &from, &[name.to_string()]).await;

    let given = give(FILE).await.expect("give");
    assert_eq!(is_other(&given), [false]);
    assert_eq!(
        fs::read_to_string(copy.join(FILE)).ok().as_deref(),
        Some(SECRET)
    );
    assert!(given.files[0].may_be_secret);

    original(&story, FILE, "VALUE=new\n");
    let given = give(FILE).await.expect("give");
    assert_eq!(is_other(&given), [true]);
    assert_eq!(
        fs::read_to_string(copy.join(FILE)).ok().as_deref(),
        Some(SECRET)
    );

    fs::remove_dir_all(copy.join("config")).expect("delete");
    symlink(&elsewhere, copy.join("config")).expect("link");
    let refused = give(FILE).await.expect_err("a link");
    let expected = NotGiven(vec![(FILE.into(), WhyNot::InTheWay)]);
    assert_eq!(refused, GitError::NotGiven(expected));
    assert!(!elsewhere.join(".env.test").exists());
    let refused = give("../a").await.expect_err("outside");
    assert_eq!(
        refused,
        GitError::NotGiven(NotGiven(vec![("../a".into(), WhyNot::Outside)]))
    );
}
