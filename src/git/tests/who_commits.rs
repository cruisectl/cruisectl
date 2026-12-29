//! Commits carry the name and address that Git itself would use in the folder of the user's
//! repo, and nothing else of that repo counts.

use std::fs;

use super::story::Story;
use super::traps::{SETTINGS, Trapped};
use super::world::{World, has_sandbox};
use crate::git::{Commit, GitError, Refused};

const WORK: &str = "robin@work.example";

fn who(story: &Story, commit: &Commit) -> String {
    let words = [
        "show",
        "-s",
        "--format=%an <%ae>, %cn <%ce>",
        commit.as_str(),
    ];
    story.git(&words)
}

fn set(story: &Story, name: &str, value: &str) {
    story.world.git_in("repo", &["config", name, value]);
}

async fn commit(story: &Story, text: &str) -> String {
    story.write("new.rs", text);
    who(story, &story.commit(&story.head()).await)
}

#[tokio::test]
async fn a_commit_carries_the_address_that_the_repo_has_of_its_own() {
    let story = Story::new().await;
    set(&story, "user.email", WORK);

    let found = commit(&story, "one").await;

    assert_eq!(found, format!("Robin <{WORK}>, Robin <{WORK}>"));

    // What the user has set in the work folder is meant for that alone.
    story.git(&["config", "user.email", "robin@story.example"]);
    set(&story, "committer.name", "Robin at work");
    let found = commit(&story, "two").await;
    let address = "<robin@story.example>";
    assert_eq!(found, format!("Robin {address}, Robin at work {address}"));
}

#[tokio::test]
async fn files_that_settings_include_for_the_repo_count() {
    let story = Story::new().await;
    let world = &story.world;
    let included = world.path("home/work");
    world.write("home/work", &format!("[user]\nemail = {WORK}\n"));
    let include = format!("path = {}", included.display());
    let expected = format!("Robin <{WORK}>, Robin <{WORK}>");

    let general = fs::read_to_string(world.path("home/settings")).expect("read");
    let repo = world.path("repo").display().to_string();
    world.append(
        "home/settings",
        &format!("[includeIf \"gitdir:{repo}/\"]\n{include}"),
    );
    assert_eq!(commit(&story, "by the general settings").await, expected);

    world.write("home/settings", &general);
    assert_ne!(commit(&story, "without").await, expected);
    world.append("repo/.git/config", &format!("[include]\n{include}"));
    assert_eq!(commit(&story, "by the repo").await, expected);
}

/// Git has settings for one worktree alone, and conditions that hold only there.
#[tokio::test]
async fn a_worktree_of_the_user_can_have_an_address_of_its_own() {
    for way in ["settings", "condition"] {
        let mut world = World::new().await;
        world.git_in(
            "repo",
            &["worktree", "add", "--quiet", "../side", "-b", "side"],
        );
        if way == "settings" {
            world.git_in("repo", &["config", "extensions.worktreeConfig", "true"]);
            world.git_in("side", &["config", "--worktree", "user.email", WORK]);
        } else {
            world.write("home/work", &format!("[user]\nemail = {WORK}\n"));
            let include = world.path("home/work").display().to_string();
            let include = format!("[includeIf \"gitdir:**/worktrees/side\"]\npath = {include}");
            world.append("repo/.git/config", &include);
        }
        world.repo.path = world.path("side");
        world.link().await;
        let story = Story::in_world(world).await;

        let found = commit(&story, "new").await;

        assert_eq!(found, format!("Robin <{WORK}>, Robin <{WORK}>"), "{way}");
    }
}

#[track_caller]
fn assert_failed<T: std::fmt::Debug>(found: &Result<T, GitError>, what: &str) {
    assert!(
        matches!(found, Err(GitError::Failed(_))),
        "{what}: {found:?}"
    );
}

async fn assert_nothing_is_known(story: &Story, what: &str) {
    let repo = story.world.path("repo");
    assert_failed(&story.world.git.who_commits(&repo).await, what);
    assert_failed(&story.try_commit(&story.start).await, what);
}

/// Git takes such a repo as one without settings.
#[tokio::test]
async fn a_repo_without_a_settings_file_uses_the_general_names() {
    let story = Story::new().await;
    let world = &story.world;
    fs::remove_file(world.path("repo/.git/config")).expect("delete");

    let who = world.git.who_commits(&world.path("repo")).await;

    assert_eq!(who, Ok("Robin <robin@example.com>".into()));
}

/// The general address would become public, and nobody could take it back.
#[tokio::test]
async fn nothing_is_committed_if_the_settings_of_the_repo_can_not_be_read() {
    let story = Story::new().await;
    story.write("new.rs", "new\n");
    let config = story.world.path("repo/.git/config");
    let good = fs::read_to_string(&config).expect("read");

    fs::write(&config, format!("{good}[user\n")).expect("write");
    let broken = story.try_commit(&story.start).await;
    assert!(matches!(broken, Err(GitError::Failed(_))), "{broken:?}");

    // Git lists the general settings for these, as if the repo had none.
    let head = story.world.path("repo/.git/HEAD");
    let version = |number: &str| good.replace("version = 0", &format!("version = {number}"));
    let newer = format!("{}[extensions]\n\tnewThing = true\n", version("1"));
    for (what, head_is, config_is) in [
        ("an empty HEAD", "", &good),
        ("an extension", "ref: refs/heads/main\n", &newer),
        ("a newer version", "ref: refs/heads/main\n", &version("99")),
    ] {
        fs::write(&head, head_is).expect("write");
        fs::write(&config, config_is).expect("write");
        assert_nothing_is_known(&story, what).await;
    }
    fs::write(&config, &good).expect("write");
    fs::remove_dir_all(story.world.path("repo/.git/refs")).expect("delete");
    assert_nothing_is_known(&story, "no refs").await;

    fs::remove_dir_all(story.world.path("repo")).expect("delete");
    let gone = story.try_commit(&story.start).await;
    assert_eq!(gone, Err(GitError::NotARepo(story.world.path("repo"))));
    assert_eq!(story.head(), story.start);
}

#[tokio::test]
async fn an_empty_address_is_none() {
    let story = Story::new().await;
    set(&story, "user.email", "");
    story.write("new.rs", "new\n");

    let nobody = story.try_commit(&story.start).await;

    assert_eq!(nobody, Err(GitError::Refused(Refused::NoName)));
}

#[tokio::test]
async fn an_agent_that_commits_itself_uses_the_same_names() {
    let story = Story::new().await;
    if !has_sandbox(&story.world.git) {
        return;
    }
    set(&story, "user.email", WORK);
    set(&story, "author.name", "Robin \"at\" work");
    set(&story, "user.signingKey", "secret");

    let agent = story.world.prepare(&story.folder).await;

    let file = agent.git.join("config").display().to_string();
    let ask = |name: &str| {
        let words = ["config", "--file", &file, name];
        let answer = story.world.try_git("", &words);
        String::from_utf8_lossy(&answer.stdout).trim().to_string()
    };
    assert_eq!(ask("user.name"), "Robin");
    assert_eq!(ask("user.email"), WORK);
    assert_eq!(ask("author.name"), "Robin \"at\" work");
    assert_eq!(ask("committer.name"), "");
    assert_eq!(ask("user.signingkey"), "");
    assert_eq!(ask("user.useconfigonly"), "true");
}

/// With the real Git of an agent, which sees no settings of the user.
#[tokio::test]
async fn an_agent_commits_with_these_names_or_not_at_all() {
    let only_author = format!("[user]\nname = Robin\n[author]\nemail = {WORK}");
    let both = format!("[user]\nname = Robin\nemail = {WORK}");
    for (settings, has_names) in [
        (&*both, true),
        ("", false),
        ("[user]\nname = Robin\nemail =", false),
        (&*only_author, false),
    ] {
        let story = Story::new().await;
        if !has_sandbox(&story.world.git) {
            return;
        }
        story.world.write("home/settings", settings);
        let agent = story.world.prepare(&story.folder).await;
        let script = "unset GIT_AUTHOR_NAME GIT_AUTHOR_EMAIL GIT_COMMITTER_NAME \
                      GIT_COMMITTER_EMAIL EMAIL; export GIT_CONFIG_GLOBAL=/dev/null; \
                      { git commit --allow-empty -qm new && git show -s --format='%ae %ce'; }";
        let out = story.world.path("out");

        let script = format!("{script} >'{}' 2>&1", out.display());
        let has_committed = story.world.agent_runs(&agent, &script);

        let text = fs::read_to_string(&out).expect("read");
        assert_eq!(has_committed, has_names, "{settings}: {text}");
        let expected = if has_names {
            format!("{WORK} {WORK}")
        } else {
            "auto-detection is disabled".into()
        };
        assert!(text.contains(&expected), "{settings}: {text}");
    }
}

/// The user agrees to what is in the form, so it has to be what everybody will see.
#[tokio::test]
async fn the_form_shows_names_as_git_writes_them() {
    for (name, email, expected) in [
        ("Robin <x@y>", WORK, "Robin x@y <robin@work.example>"),
        (
            "Robin",
            "<robin@work.example>",
            "Robin <robin@work.example>",
        ),
        ("Rob\nin", WORK, "Robin <robin@work.example>"),
        ("Robin 1 +0000", WORK, "Robin 1 +0000 <robin@work.example>"),
    ] {
        let story = Story::new().await;
        set(&story, "user.name", name);
        set(&story, "user.email", email);

        let shown = story.world.folders.who_commits(&story.folder).await;

        assert_eq!(shown, Ok(expected.into()), "{name:?} {email:?}");
        let found = commit(&story, "new").await;
        assert_eq!(found, format!("{expected}, {expected}"));
    }
    let story = Story::new().await;
    set(&story, "user.name", ",");
    let refused = story.world.folders.who_commits(&story.folder).await;
    assert_failed(&refused, "a comma");
}

/// The files of a repo can come from somebody else, and with a copy of a folder its settings do.
#[tokio::test]
async fn looking_for_the_names_runs_nothing() {
    let trapped = Trapped::new().await;
    let world = &trapped.world;
    world.append(
        "home/settings",
        &format!("[user]\nname = Robin\nemail = {WORK}"),
    );
    let good = fs::read_to_string(world.path("repo/.git/config")).expect("read");
    for setting in SETTINGS {
        let text = format!("{good}\n{}\n", trapped.filled(setting));
        world.write("repo/.git/config", &text);

        let who = world.git.who_commits(&world.path("repo")).await;

        if setting.contains("{broken}") {
            assert!(
                matches!(who, Err(GitError::Failed(_))),
                "{setting}: {who:?}"
            );
        } else {
            assert_eq!(who, Ok(format!("Robin <{WORK}>")), "{setting}");
        }
        trapped.assert_untouched(setting);
    }
}

#[tokio::test]
async fn the_user_hears_of_both_if_somebody_else_commits() {
    let story = Story::new().await;
    let folders = &story.world.folders;
    let who = folders.who_commits(&story.folder).await;
    assert_eq!(who, Ok("Robin <robin@example.com>".into()));

    set(&story, "author.email", WORK);

    let who = folders.who_commits(&story.folder).await;
    let both = format!("Robin <{WORK}>, committed by Robin <robin@example.com>");
    assert_eq!(who, Ok(both));
}
