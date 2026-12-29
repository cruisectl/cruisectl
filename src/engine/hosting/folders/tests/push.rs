//! A push of the branch of a session, seen by the user before.

use super::live::{both_work, git_of};
use super::*;
use crate::agent::tests::noted;
use crate::domain::ToPush;
use crate::engine::hosting::folders::{LiveFolders, LiveStart, PushStep};

const VALUE: &str = "made-up-value-0123456789";
/// The conversation of an agent that worked on the branch before.
const EARLIER: &str = "00000000-0000-0000-0000-000000000009";

impl Site {
    async fn look_at_push(&self) -> Result<ToPush, Failure> {
        self.folders.to_push(&place(), Arc::new(|_| {})).await
    }

    /// As the user does it by hand.
    async fn commit_by_hand(&self, title: &str) -> Sha {
        let folder = self.folder().await;
        self.world.git_in(&folder, &["add", "."]);
        self.world
            .git_in(&folder, &["commit", "--quiet", "-m", title]);
        Sha(self.world.commit_of(&folder, "HEAD").to_string())
    }
}

fn why<T: std::fmt::Debug>(refused: Result<T, Failure>) -> String {
    refused.expect_err("it may not be pushed").why
}

#[tokio::test]
async fn a_look_says_what_a_push_would_send_and_the_push_sends_just_that() {
    let site = Site::new().await;
    site.make().await;
    site.write("new.rs", "new\n").await;
    site.commit_by_hand("feat: add\u{202e} it").await;
    site.write("other.rs", "other\n").await;
    let head = site.commit_by_hand("feat: add the other").await;
    site.write("open.rs", "open\n").await;
    site.write("new.rs", "newer\n").await;
    let steps = Arc::new(Mutex::new(Vec::new()));
    let say = {
        let steps = steps.clone();
        Arc::new(move |step| steps.lock().expect("no panic").push(step))
    };

    let seen = site.folders.to_push(&place(), say).await.expect("a look");

    let expected = ToPush {
        repo: "shop/pay".into(),
        branch: BRANCH.into(),
        commit: head.clone(),
        titles: vec!["feat: add the other".into(), "feat: add it".into()],
        commits: 2,
        files: 2,
        weakened: vec![],
        folder: site.folder().await.display().to_string(),
    };
    assert_eq!(seen, expected);
    let all = [
        PushStep::TakesOver,
        PushStep::Fetches,
        PushStep::SearchesLogins,
        PushStep::LooksAtChecks,
    ];
    assert_eq!(*steps.lock().expect("no panic"), all);
    assert_eq!(site.on_github(BRANCH), None, "a look pushes nothing");

    assert_eq!(site.folders.push_seen(&place(), &head).await, Ok(()));
    assert_eq!(site.on_github(BRANCH), Some(head));
    let nothing = why(site.look_at_push().await);
    let expected = format!(
        "GitHub has all commits of the branch {BRANCH} already, so there is nothing to push. In \
         the work folder, 2 files have changes that are in no commit"
    );
    assert_eq!(nothing, expected);
}

#[tokio::test]
async fn the_commits_of_the_agent_are_taken_over_first() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let opening = LiveFolders::open(&site.folders, &place(), &LiveStart::New { fresh: None }).await;
    let agent = git_of(&opening.expect("opens").place);
    let commit = Sha(site.world.agent_work(&agent, "agent.rs").to_string());

    let seen = site.look_at_push().await.expect("a look");

    assert_eq!(
        (&seen.commit, &*seen.titles),
        (&commit, &["agent.rs".into()][..])
    );
}

/// It could still make commits.
#[tokio::test]
async fn nothing_is_pushed_while_a_program_of_the_agent_runs() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.make().await;
    site.write("new.rs", "new\n").await;
    site.commit_by_hand("feat: add it").await;
    let _program = in_sandbox(&site.folder().await);
    let why = why(site.look_at_push().await);
    assert_eq!(why, "One of the programs of the agent still runs");
}

/// A session has nothing that could go on afterwards.
#[tokio::test]
async fn why_github_refuses_is_said_without_words_for_a_work() {
    let site = Site::new().await;
    site.make().await;
    site.write("new.rs", "new\n").await;
    let head = site.commit_by_hand("feat: add it").await;
    let says = "echo 'refusing to allow it to change a workflow' >&2; exit 1";
    site.world.script("remote/hooks/pre-receive", says);
    let why = why(site.folders.push_seen(&place(), &head).await);
    assert!(why.ends_with("the right \"workflow\""), "{why}");
}

/// Without those of the agent, the user would think that all of it is on GitHub.
#[tokio::test]
async fn nothing_is_pushed_if_the_agent_and_the_user_both_made_commits() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let opening = LiveFolders::open(&site.folders, &place(), &LiveStart::New { fresh: None }).await;
    both_work(&site, &opening.expect("opens").place);
    let why = why(site.look_at_push().await);
    assert!(
        why.starts_with("You and the agent both made commits"),
        "{why}"
    );
}

#[tokio::test]
async fn weakened_tests_are_named_before_the_push() {
    let site = Site::new().await;
    let tests = TESTS.replace("assert_eq!(2, 2);", "assert_eq!(2, 2); // \u{202e}fine");
    site.main_moves("tests/total.rs", &tests);
    site.make().await;
    let one = tests.split_inclusive("}\n").next().expect("a test");
    site.write("tests/total.rs", one).await;
    site.commit_by_hand("test: tidy up").await;

    let seen = site.look_at_push().await.expect("a look");

    let [WeakChange::Check(gone)] = &seen.weakened[..] else {
        panic!("one test: {seen:?}");
    };
    assert_eq!(gone.kind, WeakKind::TestGone);
    assert!(gone.was.contains("fine"), "{gone:?}");
    assert!(!gone.was.contains('\u{202e}'), "{gone:?}");
    assert_eq!(site.look_at_push().await, Ok(seen), "the same each time");
}

/// The user agreed to another one.
#[tokio::test]
async fn only_the_commit_that_was_seen_is_pushed() {
    let site = Site::new().await;
    site.make().await;
    site.write("new.rs", "new\n").await;
    let seen = site.commit_by_hand("feat: add it").await;
    site.write("new.rs", "newer\n").await;
    site.commit_by_hand("feat: more of it").await;

    let why = why(site.folders.push_seen(&place(), &seen).await);

    assert!(
        why.starts_with("The branch has other commits by now"),
        "{why}"
    );
    assert_eq!(site.on_github(BRANCH), None);
}

#[tokio::test]
async fn a_branch_with_commits_of_others_is_refused_before_the_question() {
    let site = Site::new().await;
    site.make().await;
    site.write("new.rs", "new\n").await;
    let first = site.commit_by_hand("feat: add it").await;
    assert_eq!(site.folders.push_seen(&place(), &first).await, Ok(()));
    let theirs = site.world.colleague_pushes(BRANCH);
    site.write("more.rs", "more\n").await;
    site.commit_by_hand("feat: more of it").await;

    let why = why(site.look_at_push().await);

    assert!(why.starts_with("GitHub has commits on the branch"), "{why}");
    assert_eq!(site.on_github(BRANCH), Some(Sha(theirs.to_string())));
}

/// The agent that had it is long gone from the list, and it had another conversation.
#[tokio::test]
async fn no_login_that_any_agent_had_is_pushed() {
    for program in ["claude", "opencode", "codex"] {
        let site = Site::new().await;
        site.make().await;
        site.write("new.rs", VALUE).await;
        let guilty = site.commit_by_hand("feat: add it").await;
        site.write("new.rs", "harmless").await;
        let head = site.commit_by_hand("feat: tidy up").await;
        noted(&site.world.path("works"), program, EARLIER, VALUE);

        let [look, push] = [
            why(site.look_at_push().await),
            why(site.folders.push_seen(&place(), &head).await),
        ];

        let expected = format!(
            "Your login for agents is in the commit {}, so cruisectl doesn't push the branch. Take \
             it out of all its commits first",
            &guilty.0[..8]
        );
        assert_eq!((&look, &push), (&expected, &expected), "{program}");
        assert_eq!(site.on_github(BRANCH), None);
    }
}

/// Nobody may take silence for a no.
#[tokio::test]
async fn nothing_is_pushed_if_nobody_knows_the_logins() {
    let site = Site::new().await;
    site.make().await;
    site.write("new.rs", "harmless").await;
    let head = site.commit_by_hand("feat: add it").await;
    let works = site.world.path("works");
    noted(&works, "claude", EARLIER, VALUE);
    let notes = works.join("agent-homes/claude/works").join(EARLIER);
    fs::write(notes.join("had-logins"), "broken").expect("write");

    for refused in [
        site.look_at_push().await.map(|_| ()),
        site.folders.push_seen(&place(), &head).await,
    ] {
        let why = why(refused);
        assert!(why.contains("can't read which logins"), "{why}");
    }
    assert_eq!(site.on_github(BRANCH), None);
}

#[tokio::test]
async fn copied_files_are_not_pushed() {
    let site = Site::with("copy_files = [\"values.log\"]").await;
    site.main_moves(".gitignore", "*.log\n");
    site.world.write("repo/values.log", "VALUE=made up 4711\n");
    site.make().await;
    let stop = CancellationToken::new();
    let readied = FolderHands::prepare(&site.folders, &place(), &[], stop).await;
    readied.expect("a folder").how.expect("fine");
    let folder = site.folder().await;
    site.world
        .git_in(&folder, &["add", "--force", "values.log"]);
    site.commit_by_hand("feat: add it").await;

    let why = why(site.look_at_push().await);

    assert!(why.contains("Don't push them yet"), "{why}");
    assert!(why.contains("(values.log)"), "{why}");
}

/// The names of the settings tell which branch belongs to everybody.
#[tokio::test]
async fn the_main_branch_is_never_pushed() {
    let site = Site::new().await;
    site.make().await;
    let of_main = WorkPlace {
        branch: "main".into(),
        ..place()
    };
    let head = site.on_github("main").expect("a commit");
    assert!(site.folders.push_seen(&of_main, &head).await.is_err());
    let look = site.folders.to_push(&of_main, Arc::new(|_| {})).await;
    assert!(look.is_err());
}

#[tokio::test]
async fn without_the_remote_nothing_is_said_to_be_fine() {
    let site = Site::new().await;
    site.make().await;
    site.write("new.rs", "new\n").await;
    site.commit_by_hand("feat: add it").await;
    fs::rename(site.world.path("remote"), site.world.path("away")).expect("rename");
    assert!(site.look_at_push().await.is_err());
}
