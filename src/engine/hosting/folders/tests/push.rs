//! A push of the branch of a session, seen by the user before.

use std::os::unix::fs::PermissionsExt;
use std::slice;

use super::live::{both_work, git_of};
use super::*;
use crate::agent::made_up::noted;
use crate::domain::ToPush;
use crate::engine::hosting::folders::push::{may_have_arrived, refused};
use crate::engine::hosting::folders::quiet::with_way_out;
use crate::engine::hosting::folders::{LiveFolders, LiveStart, NotPushed, PushStep};

const VALUE: &str = "made-up-value-0123456789";
/// The conversation of an agent that worked on the branch before.
const EARLIER: &str = "00000000-0000-0000-0000-000000000009";

impl Site {
    async fn look_at_push(&self) -> Result<ToPush, Failure> {
        self.look_after(&[]).await
    }

    /// While nobody knows what became of the pushes of these commits.
    async fn look_after(&self, unclear: &[Sha]) -> Result<ToPush, Failure> {
        let say = Arc::new(|_| {});
        self.folders.to_push(&place(), unclear, say).await
    }

    /// The connection is lost before GitHub has anything, and then it is back.
    async fn push_in_vain(&self, commit: &Sha) {
        lose_the_answer(self, "pre-receive");
        let pushed = self.folders.push_seen(&place(), commit, &[]).await;
        assert!(matches!(pushed, Err(NotPushed::Unclear(_))), "{pushed:?}");
        let remote = self.world.path("remote");
        fs::rename(self.world.path("away"), &remote).expect("rename");
        fs::remove_file(remote.join("hooks/pre-receive")).expect("remove");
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

/// Of a push that surely sent nothing.
fn why_not(pushed: Result<(), NotPushed>) -> String {
    match pushed {
        Err(NotPushed::Refused(failure)) => failure.why,
        other => panic!("{other:?}"),
    }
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

    let seen = site
        .folders
        .to_push(&place(), &[], say)
        .await
        .expect("a look");

    let expected = ToPush {
        repo: "shop/pay".into(),
        branch: BRANCH.into(),
        commit: head.clone(),
        titles: vec!["feat: add the other".into(), "feat: add it".into()],
        commits: 2,
        files: 2,
        weakened: vec![],
        folder: site.folder().await.display().to_string(),
        is_again: false,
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

    assert_eq!(site.folders.push_seen(&place(), &head, &[]).await, Ok(()));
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
    let expected = with_way_out("One of the programs of the agent still runs");
    assert_eq!(why, expected);
}

/// A session has nothing that could go on afterwards.
#[test]
fn why_github_refuses_is_said_without_words_for_a_work() {
    let note = "refusing to allow a token to change a workflow";
    let why = refused(GitError::Rejected(note.into()), BRANCH).why;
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

    let why = why_not(site.folders.push_seen(&place(), &seen, &[]).await);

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
    assert_eq!(site.folders.push_seen(&place(), &first, &[]).await, Ok(()));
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
            why_not(site.folders.push_seen(&place(), &head, &[]).await),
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

    for why in [
        why(site.look_at_push().await),
        why_not(site.folders.push_seen(&place(), &head, &[]).await),
    ] {
        assert!(why.contains("can't read which logins"), "{why}");
    }
    assert_eq!(site.on_github(BRANCH), None);
}

/// An agent that tried the app for another work has made it. Whoever works on this branch can
/// have got a copy.
#[tokio::test]
async fn no_picture_of_any_trial_is_pushed() {
    let site = Site::new().await;
    site.make().await;
    site.write("docs/shop.png", "a picture").await;
    let guilty = site.commit_by_hand("docs: show it").await;
    site.write("docs/shop.png", "another picture").await;
    let head = site.commit_by_hand("docs: show less").await;
    let trials = site.world.path("works/trials");
    let own = place().id.0.to_string();
    for (work, picture) in [(own.as_str(), "b picture"), (EARLIER, "a picture")] {
        fs::create_dir_all(trials.join(work)).expect("folder");
        fs::write(trials.join(work).join("1.png"), picture).expect("write");
    }

    for why in [
        why(site.look_at_push().await),
        why_not(site.folders.push_seen(&place(), &head, &[]).await),
    ] {
        let expected = format!(
            "A picture that only this computer may have, from a trial of the app, is in the commit \
             {}, so cruisectl doesn't push the branch. Take it out of all its commits first",
            &guilty.0[..8]
        );
        assert_eq!(why, expected);
    }
    assert_eq!(site.on_github(BRANCH), None);
}

/// Nobody may take silence for a no.
#[tokio::test]
async fn nothing_is_pushed_if_nobody_can_look_at_the_pictures() {
    let site = Site::new().await;
    site.make().await;
    site.write("new.rs", "harmless").await;
    let head = site.commit_by_hand("feat: add it").await;
    // What a file manager leaves there, for example.
    let stray = site.world.path("works/trials/.directory");
    fs::create_dir_all(stray.parent().expect("a folder")).expect("folder");
    fs::write(&stray, "").expect("write");

    for why in [
        why(site.look_at_push().await),
        why_not(site.folders.push_seen(&place(), &head, &[]).await),
    ] {
        let expected = format!(
            "Nobody can tell whether a picture of a trial of the app is in the commits, since \
             cruisectl can't read {} (not a directory). If you can't put that right, look through \
             the commits yourself, and push them with Git",
            stray.display()
        );
        assert_eq!(why, expected);
    }
    assert_eq!(site.on_github(BRANCH), None);
}

#[tokio::test]
#[cfg_attr(target_os = "macos", ignore = "the setup needs the sandbox of Linux")]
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
    assert!(site.folders.push_seen(&of_main, &head, &[]).await.is_err());
    let look = site.folders.to_push(&of_main, &[], Arc::new(|_| {})).await;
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

/// As if the connection was lost at this moment: the remote is gone from then on.
fn lose_the_answer(site: &Site, moment: &str) {
    let [remote, away] = ["remote", "away"].map(|name| site.world.path(name));
    let hook = remote.join("hooks").join(moment);
    fs::create_dir_all(hook.parent().expect("a folder")).expect("create");
    let script = format!(
        "#!/bin/sh\nmv '{}' '{}'\nkill -9 $PPID\n",
        remote.display(),
        away.display()
    );
    fs::write(&hook, script).expect("write");
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("chmod");
}

#[tokio::test]
async fn a_push_whose_answer_is_lost_is_neither_done_nor_refused() {
    let site = Site::new().await;
    site.make().await;
    site.write("new.rs", "new\n").await;
    let head = site.commit_by_hand("feat: add it").await;
    site.look_at_push().await.expect("a look");
    lose_the_answer(&site, "post-receive");

    let pushed = site.folders.push_seen(&place(), &head, &[]).await;

    assert!(matches!(pushed, Err(NotPushed::Unclear(_))), "{pushed:?}");
    assert_eq!(site.folders.has_got(&place(), &head).await, Ok(false));

    fs::rename(site.world.path("away"), site.world.path("remote")).expect("rename");
    assert_eq!(site.on_github(BRANCH), Some(head.clone()));
    let why = why(site.look_at_push().await);
    assert!(why.contains("there is nothing to push"), "{why}");
    assert_eq!(site.folders.has_got(&place(), &head).await, Ok(true));
}

/// That is the usual way to lose an answer, and nobody has deleted anything.
#[tokio::test]
async fn what_never_arrived_can_be_pushed_again() {
    let site = Site::new().await;
    site.make().await;
    site.write("new.rs", "new\n").await;
    let first = site.commit_by_hand("feat: add it").await;
    site.push_in_vain(&first).await;
    assert_eq!(site.on_github(BRANCH), None);
    site.write("more.rs", "more\n").await;
    let head = site.commit_by_hand("feat: more of it").await;

    let look = site.look_after(slice::from_ref(&first)).await;

    let look = look.expect("it may be pushed");
    assert!(look.is_again, "the page has to say it");
    assert_eq!((&look.commit, look.commits), (&head, 2));
    assert_eq!(site.folders.has_got(&place(), &first).await, Ok(false));
    let pushed = site.folders.push_seen(&place(), &head, &[first]).await;
    assert_eq!(pushed, Ok(()));
    assert_eq!(site.on_github(BRANCH), Some(head));
}

/// The remote can have had them and deleted them at once.
#[tokio::test]
async fn commits_of_no_open_push_are_only_pushed_by_hand() {
    let site = Site::new().await;
    site.make().await;
    let main = site.on_github("main").expect("a commit");
    site.write("new.rs", "new\n").await;
    let first = site.commit_by_hand("feat: add it").await;
    site.write("more.rs", "more\n").await;
    let head = site.commit_by_hand("feat: more of it").await;
    site.push_in_vain(&head).await;

    for unclear in [&[][..], &[main], &[first]] {
        let look = why(site.look_after(unclear).await);
        let by_hand = "Push it yourself if you want that";
        assert!(look.ends_with(by_hand), "{look}");
        let pushed = site.folders.push_seen(&place(), &head, unclear).await;
        assert_eq!(why_not(pushed), look);
    }

    assert_eq!(site.on_github(BRANCH), None);
    let target = format!("HEAD:refs/heads/{BRANCH}");
    let remote = site.world.path("remote");
    let words = ["push", "--quiet", &*remote.to_string_lossy(), &target];
    site.world.git_in(&site.folder().await, &words);
    let look = why(site.look_after(slice::from_ref(&head)).await);
    assert!(look.contains("there is nothing to push"), "{look}");
    assert_eq!(site.folders.has_got(&place(), &head).await, Ok(true));
}

/// Then somebody has surely deleted them, such as after a merge with a squash.
#[tokio::test]
async fn commits_that_were_seen_at_github_are_not_brought_back_after_a_lost_answer() {
    let site = Site::new().await;
    site.make().await;
    site.write("new.rs", "new\n").await;
    let first = site.commit_by_hand("feat: add it").await;
    let pushed = site.folders.push_seen(&place(), &first, &[]).await;
    assert_eq!(pushed, Ok(()));
    site.write("more.rs", "more\n").await;
    let head = site.commit_by_hand("feat: more of it").await;
    site.push_in_vain(&head).await;
    let look = site.look_after(slice::from_ref(&head)).await;
    assert!(look.expect("only the new one is unclear").is_again);
    let branch = format!("refs/heads/{BRANCH}");
    let remote = site.world.path("remote");
    site.world.git_in(&remote, &["update-ref", "-d", &branch]);

    let look = why(site.look_after(slice::from_ref(&head)).await);

    assert!(look.starts_with("2 commits come from"), "{look}");
    let unclear = [head.clone()];
    let pushed = site.folders.push_seen(&place(), &head, &unclear).await;
    assert_eq!(why_not(pushed), look);
    assert_eq!(site.on_github(BRANCH), None);
}

/// The remote was asked too early.
#[test]
fn a_push_that_was_stopped_may_still_arrive() {
    let cut = GitError::PushCut(BRANCH.into());
    assert!(may_have_arrived(&cut, false));
    let why = refused(cut, BRANCH).why;
    assert!(why.ends_with("so it was stopped"), "{why}");
    assert!(!may_have_arrived(&GitError::TimedOut, false));
    assert!(may_have_arrived(&GitError::TimedOut, true));
    let no = GitError::Rejected("protected branch".into());
    assert!(!may_have_arrived(&no, true), "GitHub has answered");
}

/// Then the branch has commits on top of them.
#[tokio::test]
async fn github_also_has_what_lies_below_its_newest_commit() {
    let site = Site::new().await;
    site.make().await;
    site.write("new.rs", "new\n").await;
    let first = site.commit_by_hand("feat: add it").await;
    site.write("more.rs", "more\n").await;
    let second = site.commit_by_hand("feat: more of it").await;
    assert_eq!(site.folders.has_got(&place(), &first).await, Ok(false));

    assert_eq!(site.folders.push_seen(&place(), &second, &[]).await, Ok(()));

    assert_eq!(site.folders.has_got(&place(), &first).await, Ok(true));
    site.write("last.rs", "last\n").await;
    let third = site.commit_by_hand("feat: the last").await;
    assert_eq!(site.folders.has_got(&place(), &third).await, Ok(false));
}

/// Otherwise the user would read all of it, write a reason and only then hear of it.
#[tokio::test]
async fn a_look_refuses_all_that_the_push_would_refuse() {
    let site = Site::new().await;
    site.make().await;
    let half = "a\n<<<<<<< one\nb\n=======\nc\n>>>>>>> two\n";
    site.write("new.rs", half).await;
    let head = site.commit_by_hand("feat: add it").await;
    let look = why(site.look_at_push().await);
    assert!(look.contains("marks of a conflict in new.rs"), "{look}");
    assert_eq!(
        why_not(site.folders.push_seen(&place(), &head, &[]).await),
        look
    );

    // Its pull request was merged with a squash, and the agent went on.
    let site = Site::new().await;
    site.make().await;
    site.write("new.rs", "new\n").await;
    let first = site.commit_by_hand("feat: add it").await;
    assert_eq!(site.folders.push_seen(&place(), &first, &[]).await, Ok(()));
    site.main_moves("new.rs", "new\n");
    let branch = format!("refs/heads/{BRANCH}");
    let remote = site.world.path("remote");
    site.world.git_in(&remote, &["update-ref", "-d", &branch]);
    site.write("more.rs", "more\n").await;
    let head = site.commit_by_hand("feat: more of it").await;
    let look = why(site.look_at_push().await);
    assert!(look.contains("may have deleted"), "{look}");
    assert!(!look.contains("go on"), "{look}");
    assert_eq!(
        why_not(site.folders.push_seen(&place(), &head, &[]).await),
        look
    );
}

/// A session has none that could be dropped.
#[tokio::test]
async fn nothing_is_said_about_a_work() {
    let site = Site::new().await;
    site.make().await;
    let head = site.on_github("main").expect("a commit");
    let elsewhere = WorkPlace {
        repo: "shop/none".into(),
        ..place()
    };
    let look = site
        .folders
        .to_push(&elsewhere, &[], Arc::new(|_| {}))
        .await;
    let push = site.folders.push_seen(&elsewhere, &head, &[]).await;
    for why in [why(look), why_not(push)] {
        assert!(why.ends_with("Bring it back"), "{why}");
    }
}

/// Desktops put files there. An old conversation of another story counts all the same: the
/// commits could have its login.
#[tokio::test]
async fn an_old_conversation_is_named_with_what_helps_and_other_files_do_not_matter() {
    let site = Site::new().await;
    site.make().await;
    site.write("new.rs", "new\n").await;
    site.commit_by_hand("feat: add it").await;
    let works = site.world.path("works").join("agent-homes/claude/works");
    fs::create_dir_all(&works).expect("create");
    fs::write(works.join(".directory"), "x").expect("write");
    site.look_at_push().await.expect("a look");
    let old = works.join(EARLIER);
    fs::create_dir_all(old.join("a-conversation")).expect("create");

    let why = why(site.look_at_push().await);

    let advice = format!("delete the folder {}, then push again", old.display());
    assert!(why.contains(&advice), "{why}");
    assert!(!why.contains("had-logins"), "{why}");
    fs::remove_dir_all(&old).expect("remove");
    site.look_at_push().await.expect("a look");
}
