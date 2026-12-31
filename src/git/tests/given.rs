//! Files that Git ignores, in a work folder all the same.

use std::cell::Cell;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::story::{Story, key_file};
use super::world::{BRANCH, has_sandbox};
use crate::git::originals::copy_all;
use crate::git::stops::watch;
use crate::git::{GitError, Given, Harmless, NotGiven, WhyNot};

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
    let nothing = Harmless::Named(Vec::new());
    folders.give(&story.folder, &from, &names, &nothing).await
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

fn rights(story: &Story, name: &str) -> u32 {
    let data = fs::metadata(story.path(name)).expect("a file");
    data.permissions().mode() & 0o777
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
    let modes = [FILE, "run.log"].map(|name| rights(&story, name));
    assert_eq!(modes, [0o600, 0o700]);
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

    for (name, expected) in [
        ("logs/main.log", WhyNot::OnMain),
        // Git reads a sign at the start of a name as an order.
        (":a.log", WhyNot::OnMain),
        ("tip.log", WhyNot::InBranch),
        ("staged.log", WhyNot::InBranch),
        ("total.rs", WhyNot::Known),
    ] {
        let why = refusals(&story, &[name]).await;
        assert_eq!(why, [(name.into(), expected)]);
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
        [(FILE.into(), WhyNot::NotIgnoredHere)]
    );

    story.write(".gitignore", format!("{rules}*.key\n"));
    original(&story, "a.key", "key\n");
    assert_eq!(
        refusals(&story, &["a.key"]).await,
        [("a.key".into(), WhyNot::NotIgnoredOnMain)]
    );

    give(&story, &[FILE]).await.expect("give");
}

/// On main, without a fetch.
fn push_rules(story: &Story, rules: &str) {
    original(story, ".gitignore", rules);
    story.world.git_in("repo", &["add", ".gitignore"]);
    let commit = ["commit", "--quiet", "-m", "Other rules"];
    story.world.git_in("repo", &commit);
    let push = ["push", "--quiet", "origin", "main"];
    story.world.git_in("repo", &push);
}

#[tokio::test]
async fn copying_again_reads_the_newest_main_rules() {
    let story = story().await;
    let rules = "*.log\n.env*\n/local\n*.key\n";
    original(&story, "a.key", "key\n");
    assert_eq!(
        refusals(&story, &["a.key"]).await,
        [("a.key".into(), WhyNot::NotIgnored)]
    );
    assert_eq!(story.read("a.key"), None);

    story.write(".gitignore", rules);
    assert_eq!(
        refusals(&story, &["a.key"]).await,
        [("a.key".into(), WhyNot::NotIgnoredOnMain)]
    );
    assert_eq!(story.read("a.key"), None);

    push_rules(&story, rules);
    give(&story, &["a.key"]).await.expect("copy after retry");
    assert_eq!(story.read("a.key").as_deref(), Some("key\n"));
}

#[tokio::test]
async fn an_ignored_file_is_copied_when_the_remote_is_unreachable() {
    let story = story().await;
    fs::rename(story.world.path("remote"), story.world.path("offline")).expect("hide remote");

    give(&story, &[FILE])
        .await
        .expect("copy using cached rules");
    assert_eq!(story.read(FILE).as_deref(), Some(SECRET));
}

#[tokio::test]
async fn copying_again_stops_if_main_cannot_be_fetched() {
    let story = story().await;
    original(&story, "a.key", "key\n");
    assert_eq!(refusals(&story, &["a.key"]).await.len(), 1);
    fs::rename(story.world.path("remote"), story.world.path("offline")).expect("hide remote");

    let error = give(&story, &["a.key", FILE])
        .await
        .expect_err("fetch failed");
    assert!(
        error
            .to_string()
            .contains("Couldn't check the newest main branch")
    );
    assert_eq!(story.read("a.key"), None);
    assert_eq!(story.read(FILE), None);
}

/// The user can have changed main as well since they were asked, in any way.
#[tokio::test]
async fn after_a_missing_rule_only_the_newest_main_counts() {
    let story = story().await;
    let rules = story.read(".gitignore").expect("rules");
    story.write(".gitignore", "*.log\n");
    let here = [(FILE.into(), WhyNot::NotIgnoredHere)];
    assert_eq!(refusals(&story, &[FILE]).await, here);

    push_rules(&story, "*.log\n");
    story.write(".gitignore", &rules);
    let on_main = [(FILE.into(), WhyNot::NotIgnoredOnMain)];
    assert_eq!(refusals(&story, &[FILE]).await, on_main);

    push_rules(&story, &rules);
    give(&story, &[FILE]).await.expect("give");
    assert_eq!(story.read(FILE).as_deref(), Some(SECRET));
}

/// Nobody knows then what the user has to change, and still they go on.
#[tokio::test]
async fn a_look_at_main_that_failed_is_made_up_for() {
    let story = story().await;
    let rules = story.read(".gitignore").expect("rules");
    story.write(".gitignore", "*.log\n");
    let (remote, offline) = (story.world.path("remote"), story.world.path("offline"));
    fs::rename(&remote, &offline).expect("hide the remote");

    for rules in ["*.log\n", &rules] {
        story.write(".gitignore", rules);
        let failed = give(&story, &[FILE]).await.expect_err("no remote");
        assert!(matches!(failed, GitError::MainRules(_)), "{failed}");
        assert_eq!(story.read(FILE), None);
    }
}

/// The rule can be gone from there, too.
#[tokio::test]
async fn the_first_refusal_already_knows_the_newest_main() {
    let story = story().await;
    push_rules(&story, "*.log\n");
    story.write(".gitignore", "*.log\n");

    let both = [(FILE.into(), WhyNot::NotIgnored)];
    assert_eq!(refusals(&story, &[FILE]).await, both);
}

#[tokio::test]
async fn after_a_missing_rule_nothing_is_copied_without_the_newest_main() {
    let story = story().await;
    let rules = story.read(".gitignore").expect("rules");
    story.write(".gitignore", "*.log\n");
    assert_eq!(refusals(&story, &[FILE]).await.len(), 1);
    let (remote, offline) = (story.world.path("remote"), story.world.path("offline"));
    fs::rename(&remote, &offline).expect("hide the remote");

    story.write(".gitignore", rules);
    for _ in 0..2 {
        let failed = give(&story, &[FILE]).await.expect_err("no remote");
        assert!(matches!(failed, GitError::MainRules(_)), "{failed}");
        assert_eq!(story.read(FILE), None);
    }

    fs::rename(&offline, &remote).expect("show the remote");
    give(&story, &[FILE]).await.expect("give");
    // From then on, all is as before.
    fs::rename(&remote, &offline).expect("hide the remote");
    give(&story, &[FILE]).await.expect("give again");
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
async fn whatever_is_no_file_is_called_that() {
    let story = story().await;
    let repo = story.world.path("repo");
    symlink(".", repo.join("root.log")).expect("link");
    let _socket = UnixListener::bind(repo.join("socket.log")).expect("a socket");
    let names = ["root.log", "socket.log"];

    let why = refusals(&story, &names).await;

    assert_eq!(why, names.map(|name| (name.into(), WhyNot::NoFile)));
}

/// The work folder has a file with the same name.
#[tokio::test]
async fn an_error_says_in_which_folder_the_file_is() {
    let story = story().await;
    let repo = story.world.path("repo");
    let (file, copy) = (repo.join(FILE), story.world.path("copy"));
    fs::create_dir(&copy).expect("folder");
    for after in 0.. {
        original(&story, FILE, SECRET);
        let count = Rc::new(Cell::new(0));
        let (steps, place) = (Rc::clone(&count), file.clone());
        let swap = move || {
            if steps.get() == after {
                fs::remove_file(&place).expect("delete");
                symlink(&place, &place).expect("link");
            }
            steps.set(steps.get() + 1);
        };

        let given = watch(swap, copy_all(&repo, &[FILE.into()], &copy, Vec::new())).await;

        if count.get() <= after {
            assert!(after > 1, "before and after the look at the links");
            return;
        }
        let Err(GitError::File { path, .. }) = given else {
            panic!("nobody can read it: {}", given.is_ok());
        };
        assert_eq!(path, file, "{after}");
        fs::remove_file(&file).expect("delete");
    }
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
        [PathBuf::from(FILE)],
        "the other one never was a copy"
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
    let names = [FILE, "both.log", "tip.log"];
    original(&story, "both.log", "log\n");
    original(&story, "tip.log", "log\n");
    give(&story, &names).await.expect("give");
    story.git(&["add", "--force", FILE, "tip.log"]);
    story.git(&["commit", "--quiet", "-m", "by hand"]);
    story.git(&["add", "--force", "both.log"]);
    story.git(&["rm", "--quiet", "--cached", "tip.log"]);

    // Nobody but the branch has them, so somebody has to look at that.
    let given = give(&story, &[]).await.expect("give");
    assert_eq!(given.left, ["both.log", FILE, "tip.log"].map(PathBuf::from));

    let files = [FILE, "both.log", "tip.log"].map(|name| (name, "log\n"));
    story.main_moves(&files, &[]).await;
    assert_eq!(give(&story, &[]).await, Ok(Given::default()));
    assert!(names.iter().all(|name| story.read(name).is_some()));
}

/// Taking copies away needs less than giving them.
#[tokio::test]
async fn copies_go_without_a_main_branch() {
    let story = story().await;
    give(&story, &[FILE]).await.expect("give");
    let remove = ["update-ref", "-d", "refs/heads/main"];
    story.world.git_in("remote", &remove);
    let store = story.world.folders.store();
    store.fetch().await.expect("fetch");

    assert_eq!(give(&story, &[]).await, Ok(Given::default()));

    assert_eq!(story.read(FILE), None);
}

#[tokio::test]
async fn nothing_is_copied_while_somebody_works_on_the_story() {
    let story = story().await;
    let _lock = story.world.folders.lock(BRANCH).await.expect("lock");

    assert_eq!(give(&story, &[FILE]).await, Err(GitError::AlreadyWorking));

    assert_eq!(story.read(FILE), None);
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
        assert!(!text.contains("made up"), "{text}");
    }
    // More than digits, since any ID of Git can have those in it.
    let found = std::process::Command::new("grep")
        .args(["-rl", "made up 4711"])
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
    let names = ["notes.txt", "gone\u{1b}.log", "total.rs", "../x", "../x"];
    let refused = give(&story, &names).await;
    assert_eq!(
        refused.expect_err("refused").to_string(),
        "No file was copied this time. Outside of your folder of the repo, or in its Git folder: \
         ../x. Name only files inside of it. Missing in your folder of the repo: gone.log. Create \
         them there, or don't name them any more. Already in the repo: total.rs. The work folder \
         has them from there, so don't name them. Not ignored by Git, so they could get into a \
         commit: notes.txt. Add them to .gitignore on the main branch, push that, and add them \
         in the work folder too."
    );
}

/// The user has to hear that a copy can get into a push, or is on its way.
#[tokio::test]
async fn a_message_does_not_hide_that_a_copy_is_in_danger() {
    let story = story().await;
    give(&story, &[FILE]).await.expect("give");
    let text = async || {
        let refused = give(&story, &[FILE]).await;
        refused.expect_err("refused").to_string()
    };

    let rules = story.read(".gitignore").expect("rules");
    story.write(".gitignore", "*.log\n");
    assert_eq!(
        text().await,
        "No file was copied this time. Already in the work folder, but not ignored by Git, so a \
         commit could take them: config/.env.test. Add them to .gitignore in the work folder, or \
         delete them there."
    );

    story.write(".gitignore", rules);
    story.git(&["add", "--force", FILE]);
    let in_branch = "No file was copied this time. In a commit of the story's branch, or marked \
                     for the next one, but not on the main branch: config/.env.test. If they \
                     hold secrets, take them out there before anybody pushes. If they belong to \
                     the story, don't name them any more.";
    assert_eq!(text().await, in_branch);
    story.git(&["commit", "--quiet", "-m", "by an agent"]);
    assert_eq!(text().await, in_branch);

    story.git(&["reset", "--quiet", "HEAD~1"]);
    story.main_moves(&[(FILE, SECRET)], &[]).await;
    assert_eq!(
        text().await,
        "No file was copied this time. On the main branch, but not in this branch: \
         config/.env.test. The repo decides about them, so don't name them. If the branch is only \
         older, merge the main branch into it."
    );
}

/// They could make Git take the other copies.
#[tokio::test]
async fn files_with_rules_for_git_are_refused() {
    let story = story().await;
    let rules = "/config/*\n.git*\n.GIT*\n";
    story.main_moves(&[(".gitignore", rules)], &[FILE]).await;
    story.write(".gitignore", rules);
    story.git(&["commit", "--quiet", "--all", "-m", "rules"]);
    original(&story, FILE, SECRET);
    let names = [
        "config/.gitignore",
        "config/.gitattributes",
        ".gitmodules",
        "config/.GitIgnore",
    ];
    for name in names {
        original(&story, name, "!.env.test\n");
    }

    let why = refusals(&story, &[&names[..], &[FILE]].concat()).await;

    assert_eq!(why, names.map(|name| (name.into(), WhyNot::Rules)));
    assert_eq!((story.read(FILE), story.status()), (None, String::new()));
}

/// The sandbox shows an empty folder there, and other rules count.
#[tokio::test]
async fn a_file_in_a_submodule_is_refused() {
    let story = story().await;
    let id = story.world.commit_of("repo", "HEAD");
    let add = |folder: &Path, path: &str| {
        let entry = format!("160000,{id},{path}");
        let words = ["update-index", "--add", "--cacheinfo", &entry];
        story.world.git_in(folder, &words);
    };
    add(Path::new("repo"), "libs/main");
    story.push_main("a submodule").await;
    add(story.folder.path(), "libs/tip");
    story.git(&["commit", "--quiet", "-m", "another"]);
    story.git(&["update-index", "--force-remove", "libs/tip"]);
    add(story.folder.path(), "staged");

    for name in [
        "libs/main/a/.env.test",
        "libs/tip/.env.test",
        "staged/.env.test",
    ] {
        original(&story, name, SECRET);
        let why = refusals(&story, &[name]).await;
        assert_eq!(why, [(name.into(), WhyNot::Submodule)]);
        assert_eq!(story.read(name), None);
    }
    original(&story, "libs/.env.test", SECRET);
    give(&story, &["libs/.env.test"])
        .await
        .expect("beside them");
}

/// Also if the user has copied it by hand.
#[tokio::test]
async fn only_the_user_can_read_a_copy_that_was_there() {
    let story = story().await;
    original(&story, "run.log", "a script\n");
    let set = |path: PathBuf, mode| {
        fs::set_permissions(path, PermissionsExt::from_mode(mode)).expect("chmod");
    };
    set(story.world.path("repo/run.log"), 0o755);
    for mode in [0o644, 0o666] {
        for name in [FILE, "run.log"] {
            let text = fs::read(story.world.path("repo").join(name)).expect("read");
            story.write(name, text);
            set(story.path(name), mode);
        }

        let given = give(&story, &[FILE, "run.log"]).await.expect("give");

        assert_eq!(is_other(&given), [false, false]);
        assert_eq!(
            [FILE, "run.log"].map(|name| rights(&story, name)),
            [0o600, 0o700]
        );
    }
    story.write(FILE, "own\n");
    set(story.path(FILE), 0o644);
    give(&story, &[FILE]).await.expect("give");
    assert_eq!(rights(&story, FILE), 0o644, "that one isn't ours");
}

/// Its name says it, whatever the link is called.
#[tokio::test]
async fn a_link_does_not_hide_a_secret() {
    let story = story().await;
    let link = |name: &str| {
        let link = story.world.path("repo").join(name);
        symlink(story.world.path("repo").join(FILE), link).expect("link");
    };
    link("run.log");

    let given = give(&story, &["run.log"]).await.expect("give");

    assert!(given.files[0].may_be_secret);
}

/// Nobody else has it, although we have copied the same text once.
#[tokio::test]
async fn an_older_value_that_the_user_puts_back_stays() {
    let story = story().await;
    give(&story, &[FILE]).await.expect("give");
    original(&story, FILE, "VALUE=new\n");
    give(&story, &[FILE]).await.expect("give");
    story.write(FILE, SECRET);

    let given = give(&story, &[FILE]).await.expect("give");
    assert_eq!(is_other(&given), [true]);
    let given = give(&story, &[]).await.expect("give");
    assert_eq!(given.left, [PathBuf::from(FILE)]);
    assert_eq!(story.read(FILE).as_deref(), Some(SECRET));
}

#[tokio::test]
async fn a_file_that_never_was_a_copy_is_not_called_one() {
    let story = story().await;
    story.write(FILE, "own\n");
    give(&story, &[FILE]).await.expect("give");
    // As the original was then, though it was never copied.
    story.write(FILE, SECRET);
    original(&story, FILE, "VALUE=new\n");
    let given = give(&story, &[FILE]).await.expect("give");
    assert_eq!(is_other(&given), [true]);
    assert_eq!(give(&story, &[]).await, Ok(Given::default()));

    fs::remove_file(story.path(FILE)).expect("delete");
    for is_deleted_by_hand in [false, true] {
        give(&story, &[FILE]).await.expect("give");
        if is_deleted_by_hand {
            fs::remove_file(story.path(FILE)).expect("delete");
        }
        give(&story, &[]).await.expect("give");
        assert_eq!(story.read(FILE), None);
        story.write(FILE, "own\n");
        assert_eq!(give(&story, &[]).await, Ok(Given::default()));
        fs::remove_file(story.path(FILE)).expect("delete");
    }
}

/// While they are there, new and old files lie in folders that nobody else can enter.
#[tokio::test]
async fn the_folders_on_the_way_are_closed() {
    let story = story().await;
    give(&story, &[FILE]).await.expect("give");
    original(&story, FILE, "VALUE=new\n");
    let folders = ["new", "old"].map(|name| story.path(".git/cruisectl-given").join(name));
    let seen = Rc::new(Cell::new([false; 2]));
    let mark = Rc::clone(&seen);
    let look = move || {
        let is_there = folders.each_ref().map(|folder| {
            let mode = fs::metadata(folder).ok()?.permissions().mode();
            assert_eq!(mode & 0o077, 0, "{}", folder.display());
            Some(())
        });
        let [new, old] = mark.get();
        mark.set([new || is_there[0].is_some(), old || is_there[1].is_some()]);
    };

    watch(look, give(&story, &[FILE])).await.expect("give");

    assert_eq!(seen.get(), [true, true]);
}

/// Another program can swap a folder for a link while we read.
#[tokio::test]
async fn a_folder_that_becomes_a_link_leads_nowhere() {
    let story = story().await;
    let repo = story.world.path("repo");
    original(&story, "local/a", "inside\n");
    story.world.write("home/a", "outside\n");
    let copy = story.world.path("copy");
    for after in 0.. {
        fs::create_dir(&copy).expect("folder");
        let count = Rc::new(Cell::new(0));
        let (steps, place) = (Rc::clone(&count), repo.join("local"));
        let (aside, elsewhere) = (repo.join("aside"), story.world.path("home"));
        let swap = move || {
            if steps.get() == after {
                fs::rename(&place, &aside).expect("aside");
                symlink(&elsewhere, &place).expect("link");
            }
            steps.set(steps.get() + 1);
        };

        let given = watch(
            swap,
            copy_all(&repo, &["local/a".into()], &copy, Vec::new()),
        )
        .await;

        let text = fs::read_to_string(copy.join("local/a")).ok();
        if count.get() <= after {
            assert_eq!(text.as_deref(), Some("inside\n"));
            assert!(after > 1, "never in between");
            return;
        }
        assert_ne!(text.as_deref(), Some("outside\n"), "{after}");
        assert_eq!(given.is_ok(), text.is_some(), "{after}");
        fs::remove_file(repo.join("local")).expect("delete");
        fs::rename(repo.join("aside"), repo.join("local")).expect("back");
        fs::remove_dir_all(&copy).expect("delete");
    }
}

/// A copy for tests has what an agent has committed, so also its links.
#[tokio::test]
async fn a_copy_for_tests_gets_them_from_the_user() {
    let story = story().await;
    let from = story.world.path("repo");
    let (copy, elsewhere) = (story.world.path("copy"), story.world.path("home"));
    fs::create_dir(&copy).expect("folder");
    let folders = &story.world.folders;
    let give = async |name: &str| {
        let names = [name.to_string()];
        folders.give_copy(&story.folder, &copy, &from, &names).await
    };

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

    // The one of the commit counts then, also for what is in it.
    original(&story, "run.log", "log\n");
    fs::write(copy.join("run.log"), key_file("PRIVATE KEY")).expect("write");
    let given = give("run.log").await.expect("give");
    assert_eq!(is_other(&given), [true]);
    assert!(given.files[0].may_be_secret);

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

/// What the tests print can reach the agent, and nothing else would know the file then.
#[tokio::test]
async fn a_file_is_known_before_it_is_in_a_copy_for_tests() {
    let story = story().await;
    let from = story.world.path("repo");
    let copy = story.world.path("copy");
    fs::create_dir(&copy).expect("folder");
    let (file, list) = (copy.join(FILE), story.path(".git/cruisectl-given.json"));
    let look = move || {
        if file.exists() {
            let text = fs::read_to_string(&list).expect("a list");
            assert!(text.contains(FILE), "{text}");
        }
    };
    let folders = &story.world.folders;
    let names = [FILE.to_string()];

    let given = folders.give_copy(&story.folder, &copy, &from, &names);
    watch(look, given).await.expect("give");

    assert!(copy.join(FILE).exists());
    assert_eq!(story.read(FILE), None);
    assert_eq!(ours(&story), ["cruisectl-given.json"]);
    // It isn't in the work folder, so another file there is no copy of ours.
    story.write(FILE, SECRET);
    give(&story, &[]).await.expect("give");
    assert_eq!(story.read(FILE).as_deref(), Some(SECRET));
}
