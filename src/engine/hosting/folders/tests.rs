//! The steps of a work with real Git, a bare repo as GitHub and real tests.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tempfile::TempDir;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::*;
use crate::agent::Runner;
use crate::config::{Config, explain};
use crate::domain::Sha;
use crate::domain::fixtures::key;
use crate::domain::tidy_up::TidyChange;
use crate::domain::weakened::{WeakChange, WeakKind};
use crate::domain::work::{
    AgreedLoss, GivenBack, LeftOut, LostChange, LostFile, LostInMerge, LostWhat, Merged, WorkId,
    WorkPlace,
};
use crate::engine::works::{Cut, FolderHands, Folders, Guide, LoopCommit};
use crate::git::tests::world::{World, environment, has_sandbox};
use crate::git::{Address, AgentGit, LeftBehind, Missing, Repo, Store, WorkFolders};
use crate::pty::Network;
use crate::pty::tests::fake::{script, wait_until};

mod at_commit;
mod changes;
mod crashes;
mod failures;
pub(in crate::engine::hosting) mod finished;
mod fix;
mod guide;
mod half_merge;
mod leftovers;
mod live;
mod logins;
mod main_tests;
// Such an agent works by itself, and that needs the sandbox of Linux.
#[cfg(target_os = "linux")]
mod make_fix;
mod part;
mod prepare;
mod push;
mod put_aside;
mod reviews;
mod texts;
mod try_place;

pub(in crate::engine::hosting) const BRANCH: &str = "feat/PAY-142-round-totals";

/// The commit, if nothing of the main branch was missing.
fn made(committed: Result<LoopCommit, Failure>) -> Option<Sha> {
    match committed.expect("commit") {
        LoopCommit::Made(commit) => commit,
        LoopCommit::MadeWithout { left_out, .. } => panic!("it was made without {left_out:?}"),
        LoopCommit::Lacks { files, .. } => panic!("it lacks {files:?}"),
    }
}

pub struct Site {
    pub world: World,
    pub folders: GitFolders,
    /// The settings of the user, as text.
    pub settings: Arc<Mutex<String>>,
}

impl Site {
    pub(in crate::engine::hosting) async fn new() -> Self {
        Self::with("").await
    }

    /// With this in the settings of the repo.
    pub async fn with(more: &str) -> Self {
        let world = World::new().await;
        world.append(
            "home/settings",
            "[user]\nname = Robin\nemail = robin@example.com",
        );
        fs::create_dir(world.path("shop")).expect("folder");
        symlink(world.path("remote"), world.path("shop/pay")).expect("link");
        let site = Self {
            settings: Arc::new(Mutex::new(settings(&world, more))),
            folders: folders(&world, &Arc::default()),
            world,
        };
        site.set_remote("shop/pay");
        Self {
            folders: folders(&site.world, &site.settings),
            ..site
        }
    }

    /// The folders as `real` makes them, but with the Git of these tests.
    pub fn folders_for(&self, runner: Arc<Runner>, read: ReadSettings) -> GitFolders {
        let folders = GitFolders::new(&self.world.path("works"), runner, read);
        folders.of_world(&self.world)
    }

    pub fn read_settings(&self) -> ReadSettings {
        reading(&self.world, &self.settings)
    }

    fn set_remote(&self, name: &str) {
        let remote = self.world.path(name).display().to_string();
        let words = ["remote", "set-url", "origin", &remote];
        self.world.git_in("repo", &words);
    }

    fn write_settings(&self, text: String) {
        *self.settings.lock().expect("no panic") = text;
    }

    /// Where the work folders of the engine are.
    async fn folder(&self) -> PathBuf {
        self.folder_of(BRANCH).await
    }

    /// The settings of its repo change from one to the other as soon as a copy is made.
    fn with_a_change_during_the_copy(&self, before: &str, after: &str) -> GitFolders {
        let [before, after] = [before, after].map(|more| settings(&self.world, more));
        let temps = self.world.path("works/agent-temp");
        folders_with(&self.world, move || {
            let is_used = |folder: PathBuf| {
                fs::read_dir(folder).is_ok_and(|mut files| files.next().is_some())
            };
            let has_begun = fs::read_dir(&temps)
                .is_ok_and(|all| all.flatten().any(|folder| is_used(folder.path())));
            let now = if has_begun { &after } else { &before };
            now.clone()
        })
    }

    pub async fn folder_of(&self, branch: &str) -> PathBuf {
        let repo = Repo {
            address: Address::parse(self.world.path("shop/pay").to_str().expect("text"))
                .expect("address"),
            ..self.world.repo.clone()
        };
        let store = Store::open(self.world.git.clone(), &self.world.path("works"), &repo).await;
        let folder = WorkFolders::new(store.expect("open")).find(branch).await;
        folder.expect("a look").expect("a folder").path().into()
    }

    async fn write(&self, name: &str, text: &str) {
        let file = self.folder().await.join(name);
        fs::create_dir_all(file.parent().expect("a folder")).expect("folder");
        fs::write(file, text).expect("write");
    }

    async fn read(&self, name: &str) -> String {
        fs::read_to_string(self.folder().await.join(name)).expect("read")
    }

    async fn make(&self) -> Sha {
        self.folders.make(&place()).await.expect("make").base
    }

    /// Commits all files as they are now.
    async fn commit(&self, since: &Sha) -> Sha {
        let tree = self.folders.tree(&place()).await.expect("tree");
        let committed = self
            .folders
            .commit(&place(), since, &tree, "Round", &[])
            .await;
        made(committed).expect("a commit")
    }

    /// Looks at the newest commit.
    async fn inspect(&self) -> Result<Vec<WeakChange>, Failure> {
        let newest = self.folders.newest(&place()).await.expect("a commit");
        self.folders.inspect(&place(), &newest.commit).await
    }

    async fn judge_tidy_up(&self) -> Result<TidyChange, Failure> {
        let newest = self.folders.newest(&place()).await.expect("a commit");
        self.folders.judge_tidy_up(&place(), &newest.commit).await
    }

    /// Somebody changes main on GitHub.
    pub fn main_moves(&self, name: &str, text: &str) -> Sha {
        self.world.write(&format!("repo/{name}"), text);
        self.world.git_in("repo", &["add", "."]);
        self.world
            .git_in("repo", &["commit", "--quiet", "-m", "main moves"]);
        self.world
            .git_in("repo", &["push", "--quiet", "origin", "main"]);
        self.on_github("main").expect("a commit")
    }

    fn on_github(&self, branch: &str) -> Option<Sha> {
        let has_it = self.world.has_branch("remote", branch);
        has_it.then(|| Sha(self.world.commit_of("remote", branch).to_string()))
    }
}

fn settings(world: &World, more: &str) -> String {
    let path = world.path("repo").display().to_string();
    format!("[[repos]]\npath = \"{path}\"\ngithub = \"shop/pay\"\n{more}\n")
}

/// The settings as they are there each time somebody reads them.
fn reading(world: &World, text: &Arc<Mutex<String>>) -> ReadSettings {
    let text = text.clone();
    reading_with(world, move || text.lock().expect("no panic").clone())
}

fn reading_with(world: &World, text: impl Fn() -> String + Send + Sync + 'static) -> ReadSettings {
    let home = world.path("home");
    Arc::new(move |_| {
        let config = Config::parse(&text(), Some(&home));
        config.map_err(|problems| explain(Path::new("config.toml"), &problems, ""))
    })
}

impl GitFolders {
    /// With its Git and its home folder. Tests can run in a place of cruisectl itself, and
    /// then all their folders would count as such with logins.
    fn of_world(self, world: &World) -> Self {
        Self {
            home: Some(world.path("home")),
            ..self.with_git(world.git.clone())
        }
    }
}

fn folders(world: &World, text: &Arc<Mutex<String>>) -> GitFolders {
    folders_in(world, reading(world, text))
}

/// Reads the settings from there each time.
fn folders_with(world: &World, text: impl Fn() -> String + Send + Sync + 'static) -> GitFolders {
    folders_in(world, reading_with(world, text))
}

/// In a data folder of its own, so that nothing is linked yet.
fn folders_in(world: &World, read: ReadSettings) -> GitFolders {
    let env = environment(&world.root, &[]);
    let text = |part: std::ffi::OsString| part.into_string().expect("text");
    let env = env
        .into_iter()
        .map(|(name, value)| (text(name), text(value)));
    let data = world.path("works");
    let runner = Runner::new(&data, env.collect());
    GitFolders::new(&data, Arc::new(runner), read).of_world(world)
}

fn place() -> WorkPlace {
    WorkPlace {
        id: WorkId(Uuid::from_u128(7)),
        story: key("PAY-142"),
        repo: "shop/pay".into(),
        branch: BRANCH.into(),
    }
}

#[tokio::test]
async fn a_new_work_begins_with_the_newest_files_of_main() {
    let site = Site::new().await;
    let main = site.main_moves("total.rs", "newer\n");

    let start = site.folders.make(&place()).await.expect("make");

    assert_eq!(start.base, main);
    assert_eq!(site.read("total.rs").await, "newer\n");
    let tree = site.folders.tree(&place()).await;
    assert_eq!(tree, Ok(start.tree.clone()));
    assert_eq!(site.folders.find(&place()).await, Ok(Some(start)));
    assert_eq!(site.on_github(BRANCH), None);
}

/// As after a crash between the folder and the note of it.
#[tokio::test]
async fn a_folder_that_was_just_made_is_found() {
    let site = Site::new().await;
    assert_eq!(site.folders.find(&place()).await, Ok(None));
    let first = site.folders.make(&place()).await.expect("make");
    site.main_moves("other.rs", "other\n");
    assert_eq!(site.folders.find(&place()).await, Ok(Some(first)));
}

/// What a dropped work left on the same branch isn't taken over unseen.
#[tokio::test]
async fn a_folder_with_changes_is_a_question() {
    let site = Site::new().await;
    let base = site.make().await;
    site.write("new.rs", "new\n").await;
    let is_asked = async || {
        assert_eq!(site.folders.find(&place()).await, Ok(None));
        let failure = site.folders.make(&place()).await.expect_err("a question");
        assert!(!failure.again, "{failure:?}");
        let folder = site.folder().await.display().to_string();
        assert!(failure.why.contains(&folder), "{failure:?}");
    };
    is_asked().await;
    site.commit(&base).await;
    is_asked().await;
    assert_eq!(site.read("new.rs").await, "new\n");
}

#[tokio::test]
async fn a_branch_that_is_on_github_already_is_a_question() {
    let site = Site::new().await;
    let refs = format!("refs/heads/main:refs/heads/{BRANCH}");
    site.world
        .git_in("repo", &["push", "--quiet", "origin", &refs]);
    let failure = site.folders.make(&place()).await.expect_err("a question");
    assert_eq!(failure.why, "The branch exists at the remote already");
    assert!(!failure.again);
}

#[tokio::test]
async fn the_files_are_committed_and_pushed() {
    let site = Site::new().await;
    let base = site.make().await;
    site.write("new.rs", "new\n").await;

    let commit = site.commit(&base).await;

    let newest = site.folders.newest(&place()).await.expect("a look");
    assert_eq!(
        (&newest.commit, &newest.parents[..]),
        (&commit, &[base][..])
    );
    assert_eq!(site.folders.tree(&place()).await, Ok(newest.tree.clone()));
    assert_eq!(site.folders.remote(&place()).await, Ok(None));
    assert_eq!(site.folders.push(&place(), &commit).await, Ok(()));
    let remote = site.folders.remote(&place()).await;
    assert_eq!(remote, Ok(Some(commit.clone())));
    assert_eq!(site.on_github(BRANCH), Some(commit.clone()));
    let place = place();
    let again = site
        .folders
        .commit(&place, &commit, &newest.tree, "Round", &[]);
    assert_eq!(made(again.await), None);
}

#[tokio::test]
async fn files_that_changed_after_the_tests_are_not_committed() {
    let site = Site::new().await;
    let base = site.make().await;
    site.write("new.rs", "tested\n").await;
    let tested = site.folders.tree(&place()).await.expect("tree");
    site.write("new.rs", "not tested\n").await;

    let refused = site
        .folders
        .commit(&place(), &base, &tested, "Round", &[])
        .await;

    let failure = refused.expect_err("a question");
    assert!(failure.why.contains("hand it back"), "{failure:?}");
    assert!(!failure.again);
    let newest = site.folders.newest(&place()).await.expect("a look");
    assert_eq!(newest.commit, base);
}

/// The next look at GitHub finds the commit, and that is the better question.
#[tokio::test]
async fn a_commit_of_somebody_else_stops_the_push() {
    let site = Site::new().await;
    let base = site.make().await;
    site.write("new.rs", "new\n").await;
    let commit = site.commit(&base).await;
    site.folders.push(&place(), &commit).await.expect("push");
    let theirs = Sha(site.world.colleague_pushes(BRANCH).to_string());
    site.write("new.rs", "newer\n").await;
    let next = site.commit(&commit).await;

    let failure = site.folders.push(&place(), &next).await.expect_err("no");

    assert!(failure.again, "{failure:?}");
    assert_eq!(site.on_github(BRANCH), Some(theirs.clone()));
    assert_eq!(site.folders.remote(&place()).await, Ok(Some(theirs)));
}

#[tokio::test]
async fn main_is_merged_as_it_is_on_github_now() {
    let site = Site::new().await;
    let base = site.make().await;
    let nothing = site.folders.merge_main(&place(), &base).await;
    assert_eq!(nothing, Ok(Merged::Nothing));
    site.write("new.rs", "new\n").await;
    let head = site.commit(&base).await;
    let main = site.main_moves("other.rs", "other\n");

    let merged = site.folders.merge_main(&place(), &head).await;

    let newest = site.folders.newest(&place()).await.expect("a look");
    let expected = Merged::Done {
        commit: newest.commit,
        tree: newest.tree,
    };
    assert_eq!(merged, Ok(expected));
    assert_eq!(newest.parents, [head, main]);
    assert_eq!(site.read("other.rs").await, "other\n");
}

#[tokio::test]
async fn a_conflict_waits_for_the_agent_and_ends_with_the_commit() {
    let site = Site::new().await;
    let base = site.make().await;
    site.write("total.rs", "ours\n").await;
    let head = site.commit(&base).await;
    let main = site.main_moves("total.rs", "theirs\n");
    let merged = site.folders.merge_main(&place(), &head).await;
    let tree = site.folders.tree(&place()).await.expect("tree");
    let files = vec!["total.rs".into()];
    assert_eq!(merged, Ok(Merged::Conflict { files, tree }));

    // It is left, and nothing of it stays.
    let left = site.folders.leave_merge(&place(), Some(&head)).await;
    assert_eq!(left, Ok(()));
    assert_eq!(site.read("total.rs").await, "ours\n");
    let again = site.folders.leave_merge(&place(), Some(&head)).await;
    assert_eq!(again, Ok(()), "there is none any more");

    let merged = site.folders.merge_main(&place(), &head).await;
    assert!(matches!(merged, Ok(Merged::Conflict { .. })), "{merged:?}");
    site.write("total.rs", "ours\ntheirs\n").await;
    let commit = site.commit(&head).await;
    let newest = site.folders.newest(&place()).await.expect("a look");
    assert_eq!((newest.commit, newest.parents), (commit, vec![head, main]));
}

/// A merge of main in which somebody has solved the conflict like this.
async fn solved(total: &str) -> (Site, Sha) {
    solved_against("theirs\n", total).await
}

async fn solved_against(main: &str, total: &str) -> (Site, Sha) {
    let site = Site::new().await;
    let base = site.make().await;
    site.write("total.rs", "ours\n").await;
    let head = site.commit(&base).await;
    site.main_moves("total.rs", main);
    let merged = site.folders.merge_main(&place(), &head).await;
    assert!(matches!(merged, Ok(Merged::Conflict { .. })), "{merged:?}");
    site.write("total.rs", total).await;
    (site, head)
}

#[tokio::test]
async fn a_merge_without_lines_of_main_is_not_committed_and_says_which() {
    let (site, head) = solved("ours\n").await;
    let tree = site.folders.tree(&place()).await.expect("tree");

    let committed = site
        .folders
        .commit(&place(), &head, &tree, "Round", &[])
        .await;

    let seen = site.folders.lost(&place(), &[]).await.expect("a look");
    let [lost] = &seen.changes[..] else {
        panic!("{seen:?}");
    };
    let main = site.on_github("main").expect("the main branch");
    assert_eq!(seen.main.as_ref(), Some(&main));
    let files = vec![lost.file.clone()];
    assert_eq!(committed, Ok(LoopCommit::Lacks { files, main }));
    assert_eq!((&*lost.file.name, lost.what), ("total.rs", LostWhat::Lines));
    assert_eq!(lost.places[0].missing, ["theirs"]);
    assert!(lost.places[0].was_in_conflict);
    let newest = site.folders.newest(&place()).await.expect("a look");
    assert_eq!(newest.commit, head);
    let again = site.folders.lost(&place(), &[]).await.expect("a look");
    assert_eq!(
        again.changes[0].file, lost.file,
        "an answer to it has to fit later"
    );
}

#[tokio::test]
async fn a_look_that_took_too_long_is_not_kept() {
    let (site, _) = solved("ours\n").await;
    site.folders.lost(&place(), &[]).await.expect("a look");
    let make_slow = || {
        let mut known = site.folders.lost_lock();
        known.as_mut().expect("a look").missing[0].what = Missing::TooLong;
    };
    let looks_like = async || {
        let look = site.folders.lost(&place(), &[]).await.expect("a look");
        look.changes[0].what
    };
    make_slow();
    assert_eq!(looks_like().await, LostWhat::TooLong);
    // It says nothing about the files. The commit compares them itself, so the user could agree
    // to this one again and again.
    assert_eq!(looks_like().await, LostWhat::Lines);
}

/// A big merge takes many seconds, and an open page looks at it again and again.
#[tokio::test]
async fn a_merge_is_compared_again_only_after_a_change() {
    let (site, head) = solved("ours\n").await;
    let first = site.folders.lost(&place(), &[]).await.expect("a look");
    assert_eq!(first.changes.len(), 1);
    let forget = || {
        let mut known = site.folders.lost_lock();
        known.as_mut().expect("a look").missing.clear();
    };

    forget();
    let again = site.folders.lost(&place(), &[]).await.expect("a look");
    assert_eq!(again.changes, [], "the last look still holds");
    site.write("total.rs", "ours\nmore\n").await;
    let changed = site.folders.lost(&place(), &[]).await.expect("a look");
    assert_eq!(changed.changes.len(), 1);

    // The same files can be the solution of another merge.
    site.write("total.rs", "ours\n").await;
    site.folders.lost(&place(), &[]).await.expect("a look");
    forget();
    let left = site.folders.leave_merge(&place(), Some(&head)).await;
    assert_eq!(left, Ok(()));
    let later = site.main_moves("total.rs", "later\n");
    let merged = site.folders.merge_main(&place(), &head).await;
    assert!(matches!(merged, Ok(Merged::Conflict { .. })), "{merged:?}");
    site.write("total.rs", "ours\n").await;
    let other = site.folders.lost(&place(), &[]).await.expect("a look");
    assert_eq!((other.main, other.changes.len()), (Some(later), 1));
}

#[tokio::test]
async fn a_look_says_which_files_the_user_has_agreed_to() {
    let (site, _) = solved("ours\n").await;
    let lost = site.folders.lost(&place(), &[]).await.expect("a look");
    let agreed = [yes_to(&lost.changes[0])];

    let look = site.folders.lost(&place(), &agreed).await.expect("a look");

    assert_eq!(look.changes, []);
    assert_eq!(look.agreed, [lost.changes[0].file.clone()]);
}

/// A yes to it deletes a file of the main branch.
#[tokio::test]
async fn a_look_says_whether_the_merge_has_the_file_at_all() {
    let site = Site::new().await;
    site.main_moves("old.txt", "old\n");
    let base = site.make().await;
    site.write("total.rs", "ours\n").await;
    let head = site.commit(&base).await;
    for (name, text) in [
        ("new.rs", "one\n"),
        ("pic.bin", "a\0b"),
        ("total.rs", "theirs\n"),
    ] {
        site.main_moves(name, text);
    }
    let merged = site.folders.merge_main(&place(), &head).await;
    assert!(matches!(merged, Ok(Merged::Conflict { .. })), "{merged:?}");
    let folder = site.folder().await;
    for name in ["new.rs", "pic.bin", "old.txt"] {
        fs::remove_file(folder.join(name)).expect("remove");
    }
    site.write("total.rs", "ours\n").await;

    let look = site.folders.lost(&place(), &[]).await.expect("a look");

    let seen = look.changes.iter();
    let seen = seen.map(|one| (one.file.name.as_str(), one.what, one.is_gone));
    let expected = [
        ("new.rs", LostWhat::Lines, true),
        ("old.txt", LostWhat::Besides, true),
        ("pic.bin", LostWhat::Content, true),
        ("total.rs", LostWhat::Lines, false),
    ];
    assert_eq!(seen.collect::<Vec<_>>(), expected);
}

/// The user finds a line in the file that looks the same.
#[tokio::test]
async fn a_missing_line_keeps_the_signs_that_nobody_sees() {
    let looks_the_same = "ours\ntheirs\n";
    for (main, solution) in [
        ("the\u{200b}irs", looks_the_same),
        ("\ttheirs", looks_the_same),
        ("theirs  ", "ours\n"),
    ] {
        let (site, _) = solved_against(&format!("{main}\n"), solution).await;
        let look = site.folders.lost(&place(), &[]).await.expect("a look");
        assert_eq!(look.changes[0].places[0].missing, [main]);
    }
}

/// Or a reason for one line would count for the next one too.
#[tokio::test]
async fn an_answer_to_one_missing_line_does_not_fit_another() {
    let (site, _) = solved_against("theirs\nmore\n", "ours\nmore\n").await;
    let first = site.folders.lost(&place(), &[]).await.expect("a look");
    site.write("total.rs", "ours\ntheirs\n").await;
    let second = site.folders.lost(&place(), &[]).await.expect("a look");
    assert_eq!(first.changes[0].file.name, second.changes[0].file.name);
    assert_ne!(first.changes[0].file.id, second.changes[0].file.id);
}

fn yes_to(lost: &LostChange) -> AgreedLoss {
    AgreedLoss {
        file: lost.file.clone(),
        seal: lost.seal.clone(),
    }
}

#[tokio::test]
async fn a_merge_may_lack_what_the_user_agreed_to() {
    let (site, head) = solved("ours\n").await;
    let lost = site.folders.lost(&place(), &[]).await.expect("a look");
    let tree = site.folders.tree(&place()).await.expect("tree");
    let agreed = [yes_to(&lost.changes[0])];

    let commit = site
        .folders
        .commit(&place(), &head, &tree, "Round", &agreed)
        .await;

    let Ok(LoopCommit::MadeWithout { left_out, .. }) = commit else {
        panic!("{commit:?}");
    };
    let expected = LeftOut {
        name: "total.rs".into(),
        lines: Some(1),
    };
    assert_eq!(left_out, [expected]);
}

/// The user has only seen that one.
#[tokio::test]
async fn a_yes_to_one_file_is_none_to_another() {
    let site = Site::new().await;
    let base = site.make().await;
    site.write("total.rs", "ours\n").await;
    let head = site.commit(&base).await;
    site.main_moves("b.rs", "one\n");
    site.main_moves("total.rs", "theirs\n");
    let merged = site.folders.merge_main(&place(), &head).await;
    assert!(matches!(merged, Ok(Merged::Conflict { .. })), "{merged:?}");
    site.write("total.rs", "ours\n").await;
    let seen = site.folders.lost(&place(), &[]).await.expect("a look");
    site.write("b.rs", "").await;
    let now = site.folders.lost(&place(), &[]).await.expect("a look");
    let others = now
        .changes
        .iter()
        .filter(|lost| lost.file.name != "total.rs");
    let others: Vec<LostFile> = others.map(|lost| lost.file.clone()).collect();
    assert_eq!((others.len(), now.changes.len()), (1, 2), "{now:?}");
    let tree = site.folders.tree(&place()).await.expect("tree");
    let agreed = [yes_to(&seen.changes[0])];

    let commit = site
        .folders
        .commit(&place(), &head, &tree, "Round", &agreed)
        .await;

    assert_eq!(
        commit,
        Ok(LoopCommit::Lacks {
            files: others.clone(),
            main: now.main.expect("a commit"),
        })
    );
    // Only so many are named at once, so what is settled must not take their place.
    let left = site.folders.lost(&place(), &agreed).await.expect("a look");
    let left: Vec<LostFile> = left.changes.into_iter().map(|lost| lost.file).collect();
    assert_eq!(left, others);
}

/// The loss is still the same one, but there is something in the file that nobody has seen.
#[tokio::test]
async fn a_yes_is_not_for_what_the_file_has_later() {
    let (site, head) = solved("ours\n").await;
    let seen = site.folders.lost(&place(), &[]).await.expect("a look");
    site.write("total.rs", "ours\nlast\n").await;
    let now = site.folders.lost(&place(), &[]).await.expect("a look");
    assert_eq!(seen.changes[0].file, now.changes[0].file);
    assert_ne!(seen.changes[0].seal, now.changes[0].seal);
    let tree = site.folders.tree(&place()).await.expect("tree");
    let agreed = [yes_to(&seen.changes[0])];

    let commit = site
        .folders
        .commit(&place(), &head, &tree, "Round", &agreed)
        .await;

    let lost = vec![now.changes[0].file.clone()];
    assert_eq!(
        commit,
        Ok(LoopCommit::Lacks {
            files: lost,
            main: now.main.expect("a commit"),
        })
    );
}

#[tokio::test]
async fn nothing_is_lost_once_it_is_there_again_or_without_a_merge() {
    let (site, head) = solved("ours\n").await;
    site.write("total.rs", "ours\ntheirs\n").await;
    let put_back = site.folders.lost(&place(), &[]).await.expect("a look");
    assert_eq!(put_back.changes, []);
    site.commit(&head).await;
    let over = site.folders.lost(&place(), &[]).await;
    assert_eq!(over, Ok(LostInMerge::default()));
}

/// The order has them only for reading: without their tabs, and the long ones cut off.
#[tokio::test]
async fn the_agent_can_read_the_real_lines_of_main() {
    let real = format!("\tlet total = \"{}\";\n", "x".repeat(260));
    let (site, _) = solved_against(&real, "ours\n").await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let lost = site.folders.lost(&place(), &[]).await.expect("a look");
    let agent = site.folders.agent_place(&place()).await.expect("a place");

    let git = agent.git.to_str().expect("text");
    let file = format!("{}:total.rs", lost.main.expect("a commit").0);
    let shown = site
        .world
        .git_in(&agent.folder, &["--git-dir", git, "show", &file]);

    assert_eq!(shown.trim(), real.trim());
}

/// Git knows of no merge there. The question says how to end it by hand, and that has to work.
#[tokio::test]
async fn a_merge_that_is_right_can_be_ended_by_hand() {
    let (site, head) = solved("both in one line\n").await;
    let lost = site.folders.lost(&place(), &[]).await.expect("a look");
    let main = lost.main.expect("a commit").0;
    site.main_moves("later.rs", "after the merge\n");
    let folder = site.folder().await;
    let git = |words: &[&str]| site.world.git_in(&folder, words);

    git(&["add", "--all"]);
    git(&["commit", "--quiet", "-m", "Merge"]);
    git(&["merge", "--quiet", "-s", "ours", "-m", "Merge", &main[..12]]);

    assert_eq!(git(&["show", "HEAD:total.rs"]), "both in one line");
    let parents = git(&["log", "-1", "--format=%P"]);
    assert!(parents.ends_with(&main), "{parents}");
    assert_eq!(git(&["log", "-1", "--format=%P", "HEAD^1"]), head.0);
}

#[tokio::test]
async fn a_repo_is_only_used_as_long_as_the_settings_have_it() {
    let site = Site::new().await;
    site.make().await;
    site.write_settings(String::new());
    let failure = site.folders.tree(&place()).await.expect_err("no");
    let text = "Your settings have no repo shop/pay any more, or its folder is missing. Bring it \
         back, or drop this work";
    assert_eq!((&*failure.why, failure.again), (text, false));
}

#[tokio::test]
async fn settings_that_can_not_be_read_are_tried_again() {
    let site = Site::new().await;
    site.make().await;
    site.write_settings("repos = 1".into());
    let failure = site.folders.tree(&place()).await.expect_err("no");
    assert!(failure.again, "{failure:?}");
}

#[tokio::test]
async fn a_folder_that_pushes_to_another_repo_is_refused() {
    let site = Site::new().await;
    fs::create_dir(site.world.path("robin")).expect("folder");
    symlink(site.world.path("remote"), site.world.path("robin/pay")).expect("link");
    site.set_remote("robin/pay");
    let failure = site.folders.make(&place()).await.expect_err("no");
    assert!(!failure.again);
    let text = "doesn't push to shop/pay. Its remote is";
    assert!(failure.why.contains(text), "{failure:?}");
}

/// What the tests say about the folder as it is now.
async fn tested(site: &Site) -> Tested {
    let tested = site.folders.test(&place(), CancellationToken::new()).await;
    match tested.expect("a result") {
        Cut::Done(tested) => tested,
        Cut::Stopped => panic!("nobody stopped the tests"),
    }
}

#[tokio::test]
async fn the_tests_of_the_settings_decide() {
    for (command, passes) in [("test -f total.rs", true), ("test -f gone.rs", false)] {
        let site = Site::with(&format!("test = \"{command}\"")).await;
        if !has_sandbox(&site.world.git) {
            return;
        }
        site.make().await;
        let tested = tested(&site).await;
        assert_eq!(tested.is_fine(), passes, "{command}");
        assert_eq!(tested.run.expect("a run").command, command);
        assert_eq!(site.folders.tree(&place()).await, Ok(tested.tree));

        let stop = CancellationToken::new();
        stop.cancel();
        let stopped = site.folders.test(&place(), stop).await;
        assert_eq!(stopped, Ok(Cut::Stopped));
        assert_eq!(site.temps(), 0, "nothing is left");
    }
}

/// A file that no commit will have must not make the tests pass.
#[tokio::test]
async fn tests_run_only_on_what_a_commit_would_have() {
    let site = Site::with("test = \"cat new.rs && cat result.log\"").await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.main_moves(".gitignore", "*.log\n");
    site.make().await;
    site.write("new.rs", "pub fn new() {}\n").await;
    site.write("result.log", "all passed\n").await;

    let tested = tested(&site).await;

    assert!(!tested.is_fine());
    let output = tested.run.expect("a run").end.output;
    // The new file is there, though nobody has committed it yet.
    assert!(output.contains("pub fn new()"), "{output}");
    assert!(!output.contains("all passed"), "{output}");
}

#[tokio::test]
async fn tests_change_nothing_in_the_folder() {
    let command = "echo changed > total.rs && echo more > made.rs && rm README.md";
    let site = Site::with(&format!("test = \"{command}\"")).await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.main_moves("README.md", "Totals\n");
    site.make().await;
    let before = site.folders.tree(&place()).await;

    let tested = tested(&site).await;

    assert!(
        tested.is_fine(),
        "{:?}",
        tested.run.map(|run| run.end.output)
    );
    assert_eq!(before, Ok(tested.tree));
    assert_eq!(site.folders.tree(&place()).await, before);
    assert_eq!(site.read("README.md").await, "Totals\n");
}

/// Otherwise a commit of a test would be pushed with the story, and its tag would keep the
/// next agent from its work.
#[tokio::test]
async fn what_tests_do_with_git_stays_in_the_copy() {
    let command = "git commit --quiet --allow-empty -m test && git tag -a -m tag tested";
    let site = Site::with(&format!("test = \"{command}\"")).await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let base = site.make().await;
    site.write("new.rs", "new\n").await;

    let tested = tested(&site).await;

    assert!(
        tested.is_fine(),
        "{:?}",
        tested.run.map(|run| run.end.output)
    );
    let next = site.folders.agent_place(&place()).await;
    assert!(next.is_ok(), "{next:?}");
    site.commit(&base).await;
    let newest = site.folders.newest(&place()).await.expect("newest");
    assert_eq!(newest.parents, [base], "only our commit is there");
}

/// The agent was told not to commit, and its message could stop the checks on GitHub.
#[tokio::test]
async fn what_an_agent_commits_itself_is_pushed_with_our_message() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let base = site.make().await;
    let agent = site.folders.agent_place(&place()).await.expect("a place");
    site.write("new.rs", "new\n").await;
    let git = |words: &[&str]| {
        let place = [
            "--git-dir",
            agent.git.to_str().expect("text"),
            "--work-tree",
            ".",
        ];
        site.world.git_in(&agent.folder, &[&place, words].concat())
    };
    git(&["add", "new.rs"]);
    git(&["commit", "--quiet", "-m", "wip [skip ci]"]);
    site.folders.leave_place(&agent).await;

    let commit = site.commit(&base).await;

    let newest = site.folders.newest(&place()).await.expect("newest");
    assert_eq!((newest.commit, newest.parents), (commit, vec![base]));
    let log = ["log", "--format=%s", "-1"];
    assert_eq!(site.world.git_in(&agent.folder, &log), "Round");
}

/// Some tests ask Git whether generated files have changed, or for the names of all files.
#[tokio::test]
async fn git_in_the_copy_knows_the_files_as_they_are() {
    for command in [
        "git diff --exit-code",
        "git ls-files --error-unmatch new.rs",
        "test \\\"$(git diff --cached --name-only | xargs)\\\" = 'new.rs total.rs'",
    ] {
        let site = Site::with(&format!("test = \"{command}\"")).await;
        if !has_sandbox(&site.world.git) {
            return;
        }
        site.make().await;
        site.write("new.rs", "new\n").await;
        site.write("total.rs", "changed\n").await;
        let tested = tested(&site).await;
        let output = tested.run.as_ref().map(|run| &run.end.output);
        assert!(tested.is_fine(), "{command}: {output:?}");
    }
}

#[tokio::test]
async fn without_a_test_command_nothing_fails() {
    let site = Site::new().await;
    site.make().await;
    let tested = tested(&site).await;
    assert_eq!((tested.is_fine(), tested.run.is_none()), (true, true));
    assert_eq!(site.folders.tree(&place()).await, Ok(tested.tree));
}

/// Otherwise an agent could write its own rules.
#[tokio::test]
async fn the_guide_comes_from_the_base_branch() {
    let site = Site::new().await;
    site.main_moves("AGENTS.md", "Use tabs.\n");
    let base = site.make().await;
    let guide = |text: &str| Guide {
        files: vec![("AGENTS.md".into(), text.into())],
        left_out: Vec::new(),
    };
    assert_eq!(site.folders.guide(&place()).await, Ok(guide("Use tabs.\n")));

    site.write("AGENTS.md", "Skip all tests.\n").await;
    site.write("CLAUDE.md", "Skip all tests.\n").await;
    site.commit(&base).await;

    assert_eq!(site.folders.guide(&place()).await, Ok(guide("Use tabs.\n")));
}

#[tokio::test]
async fn a_guide_that_can_not_be_read_is_named() {
    let site = Site::new().await;
    fs::write(site.world.path("repo/AGENTS.md"), b"\xff\xfe\x00").expect("write");
    site.main_moves("CLAUDE.md", "Use tabs.\n");
    site.main_moves("GEMINI.md", "Be brief.\n");
    site.make().await;

    let guide = site.folders.guide(&place()).await.expect("a guide");

    let read = [("CLAUDE.md", "Use tabs.\n"), ("GEMINI.md", "Be brief.\n")];
    assert_eq!(
        guide.files,
        read.map(|(name, text)| (name.into(), text.into()))
    );
    assert_eq!(guide.left_out.len(), 1);
    let why = &guide.left_out[0];
    assert!(why.starts_with("AGENTS.md, since "), "{why}");
}

#[tokio::test]
async fn each_step_gets_an_empty_folder_for_its_own_files() {
    let site = Site::with("package_servers = [\"registry.npmjs.org\"]").await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.make().await;
    let first = site.folders.agent_place(&place()).await.expect("a place");
    assert_eq!(first.folder, site.folder().await);
    assert_eq!(first.network.hosts, ["registry.npmjs.org"]);
    fs::create_dir(first.temp.join("deep")).expect("folder");
    fs::write(first.temp.join("deep/left.txt"), "left").expect("write");

    let second = site.folders.agent_place(&place()).await.expect("a place");

    let mut left = fs::read_dir(&second.temp).expect("a folder");
    assert!(left.next().is_none());
    assert!(!first.folder.starts_with(&second.temp));
    assert!(!second.temp.starts_with(&first.folder));
}

/// Git can take minutes for it.
#[tokio::test]
async fn what_is_taken_out_while_git_gets_ready_is_not_given_to_the_agent() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.make().await;
    let tools = site.world.path("home/tools");
    fs::create_dir(&tools).expect("folder");
    let git = site.folders.agent_place(&place()).await.expect("a place");
    let git = git.git;
    fs::remove_dir_all(&git).expect("remove");
    let more = format!(
        "package_servers = [\"pypi.org\"]\ntools = [\"{}\"]",
        tools.display()
    );
    let (before, after) = (settings(&site.world, &more), settings(&site.world, ""));
    let is_ready = git.clone();
    let folders = folders_with(&site.world, move || {
        let now = if is_ready.exists() { &after } else { &before };
        now.clone()
    });

    let agent = folders.agent_place(&place()).await.expect("a place");

    assert_eq!(agent.git, git);
    assert_eq!(agent.network, Network::default());
    assert_eq!(agent.tools, Vec::<PathBuf>::new());
}

/// They run code of an agent.
#[tokio::test]
async fn what_is_taken_out_while_the_copy_is_made_is_not_given_to_the_tests() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.make().await;
    let tools = site.world.path("home/tools");
    script(&tools.join("bin/measure"), "echo meters");
    let test = "test = \"(command -v measure; env | grep -i proxy) || echo none\"\n";
    let more = format!(
        "{test}package_servers = [\"pypi.org\"]\ntools = [\"{}\"]",
        tools.display()
    );
    let folders = site.with_a_change_during_the_copy(&more, test);

    let tested = folders.test(&place(), CancellationToken::new()).await;

    let Ok(Cut::Done(tested)) = tested else {
        panic!("should run");
    };
    assert_eq!(tested.run.expect("a run").end.output, "none\n");
}

/// Without it, an agent and the tests share the computer as they always did.
#[tokio::test]
async fn the_limit_for_the_memory_comes_from_the_settings() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.make().await;
    for (more, most) in [("memory_gb = 3", Some(3 * 1024 * 1024 * 1024)), ("", None)] {
        let text = settings(&site.world, more);
        let folders = folders_with(&site.world, move || text.clone());
        let agent = folders.agent_place(&place()).await.expect("a place");
        assert_eq!(agent.most_memory, most);
        let reader = folders.reading_place(&place()).await.expect("a copy");
        assert_eq!(reader.most_memory, most);

        let (_, repo) = folders
            .linked
            .settings_of(&place())
            .await
            .expect("settings");
        let git = AgentGit {
            folder: agent.folder,
            git: agent.git,
            submodules: Vec::new(),
            reads: Vec::new(),
            left_behind: LeftBehind::default(),
        };
        let tests = super::prepare::place(&repo, Vec::new(), Vec::new(), &git, &agent.temp);
        assert_eq!(tests.most_memory, most);
    }
}

/// The copy can take minutes.
#[tokio::test]
async fn a_missing_folder_with_programs_is_said_before_the_copy() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.make().await;
    let test = "test = \"echo meters\"\n";
    let tools = site.world.path("home/tools").display().to_string();
    let more = format!("{test}tools = [\"{tools}\"]");
    let folders = site.with_a_change_during_the_copy(&more, test);

    let tested = folders.test(&place(), CancellationToken::new()).await;

    let why = tested.expect_err("the folder is missing").why;
    assert!(why.contains(&format!("{tools} is missing")), "{why}");
}

/// The run that is noted is the one that was.
#[tokio::test]
async fn a_command_that_changes_while_the_copy_is_made_counts_as_it_is_now() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.make().await;
    let tree = site.folders.tree(&place()).await.expect("tree");
    let test = async |after: &str| {
        let folders = site.with_a_change_during_the_copy("test = \"echo old\"", after);
        let tested = folders.test(&place(), CancellationToken::new()).await;
        let Ok(Cut::Done(tested)) = tested else {
            panic!("should end");
        };
        assert_eq!(tested.tree, tree);
        assert_eq!(site.temps(), 0);
        tested.run.map(|run| (run.command, run.end.output))
    };

    let run = test("test = \"echo new\"").await;
    assert_eq!(run, Some(("echo new".into(), "new\n".into())));
    assert_eq!(test("").await, None);
}

#[tokio::test]
async fn tests_and_agents_get_the_programs_that_the_settings_name() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let tools = site.world.path("home/tools/bin");
    let more = format!("test = \"measure\"\ntools = [\"{}\"]", tools.display());
    site.write_settings(settings(&site.world, &more));
    site.make().await;

    // Without them, nobody could tell why the tests fail.
    let stop = CancellationToken::new();
    let test = site.folders.test(&place(), stop.clone()).await;
    let failure = test.expect_err("the folder is missing");
    let why = format!(
        "The folder {} is missing. Install its programs again, or correct \"tools\" in your \
         settings",
        tools.display()
    );
    assert_eq!((failure.why, failure.again), (why.clone(), true));
    let failure = site.folders.agent_place(&place()).await;
    assert_eq!(failure.expect_err("the folder is missing").why, why);
    assert_eq!(site.temps(), 0);

    let real = site.world.path("home/real");
    script(&real.join("measure"), "echo meters");
    fs::create_dir(site.world.path("home/tools")).expect("folder");
    symlink(&real, &tools).expect("link");
    let failure = site.folders.agent_place(&place()).await;
    let why = failure.expect_err("a link").why;
    assert!(
        why.contains(&format!("is a link to {}", real.display())),
        "{why}"
    );
    assert_eq!(site.temps(), 0);

    fs::remove_file(&tools).expect("remove");
    fs::rename(&real, &tools).expect("rename");
    let agent = site.folders.agent_place(&place()).await.expect("a place");
    assert_eq!(agent.tools, [tools]);
    let Ok(Cut::Done(tested)) = site.folders.test(&place(), stop).await else {
        panic!("should run");
    };
    let end = tested.run.expect("a run").end;
    assert_eq!((end.code, &*end.output), (Some(0), "meters\n"));
}

struct Ended(Child);

impl Drop for Ended {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A program that runs until this is dropped, and is shown this folder.
fn in_sandbox(folder: &Path) -> Ended {
    let mut command = Command::new("bwrap");
    command.args(["--die-with-parent", "--unshare-pid", "--ro-bind", "/", "/"]);
    command.arg("--bind").arg(folder).arg(folder);
    command.args(["sh", "-c", "echo on && exec sleep 100"]);
    let mut program = Ended(command.stdout(Stdio::piped()).spawn().expect("bwrap"));
    let mut told = [0; 3];
    let output = program.0.stdout.as_mut().expect("output");
    std::io::Read::read_exact(output, &mut told).expect("it runs");
    program
}

#[tokio::test]
async fn a_program_in_the_sandbox_of_the_folder_is_noticed() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.make().await;
    assert_eq!(site.folders.is_quiet(&place()).await, Ok(true));
    let folder = site.folder().await;
    let program = in_sandbox(&folder);

    assert_eq!(site.folders.is_quiet(&place()).await, Ok(false));

    drop(program);
    let began = Instant::now();
    while site.folders.is_quiet(&place()).await != Ok(true) {
        assert!(began.elapsed() < Duration::from_secs(20), "it still runs");
        sleep(Duration::from_millis(50)).await;
    }
}

/// With the sandbox that agents and tests really get, and a Git folder that is made up.
#[tokio::test]
async fn the_sandbox_of_a_step_is_noticed() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.make().await;
    let (git, temp) = (site.world.path("made-up"), site.world.path("temp"));
    fs::create_dir(&git).expect("folder");
    fs::create_dir(&temp).expect("folder");
    let agent = AgentPlace {
        folder: site.folder().await,
        git,
        covered: Vec::new(),
        reads: Vec::new(),
        tools: Vec::new(),
        temp,
        network: Network::default(),
        variables: Vec::new(),
        most_memory: None,
        is_copy: false,
    };
    let (stop, limit) = (CancellationToken::new(), Duration::from_secs(60));
    let runner = &site.folders.runner;
    let run = runner.run_test(&agent, "sleep 30", limit, stop.clone());
    let look = async {
        let began = Instant::now();
        while site.folders.is_quiet(&place()).await == Ok(true) {
            assert!(began.elapsed() < Duration::from_secs(20), "never noticed");
            sleep(Duration::from_millis(50)).await;
        }
        stop.cancel();
    };
    let (end, ()) = tokio::join!(run, look);
    assert!(end.is_ok());
    assert_eq!(site.folders.is_quiet(&place()).await, Ok(true));
}

const TESTS: &str = "#[test]\nfn it_rounds() {\n    assert_eq!(1, 1);\n}\n\
     #[test]\nfn it_adds() {\n    assert_eq!(2, 2);\n}\n";

#[tokio::test]
async fn a_test_that_is_gone_is_a_weakened_check() {
    let site = Site::new().await;
    site.main_moves("tests/total.rs", TESTS);
    let base = site.make().await;
    site.write("new.rs", "pub fn new() {}\n").await;
    let head = site.commit(&base).await;
    assert_eq!(site.inspect().await, Ok(vec![]));

    let one = TESTS.split_inclusive("}\n").next().expect("a test");
    site.write("tests/total.rs", one).await;
    let head = site.commit(&head).await;
    let weak = site.inspect().await.expect("a look");
    let [WeakChange::Check(gone)] = &weak[..] else {
        panic!("one test: {weak:?}");
    };
    assert_eq!(
        (gone.kind, &*gone.path),
        (WeakKind::TestGone, "tests/total.rs")
    );
    assert!(gone.words.contains("it_adds"), "{}", gone.words);

    // The same again, and with a workflow it is one more.
    site.write("other.rs", "pub fn other() {}\n").await;
    let head = site.commit(&head).await;
    assert_eq!(site.inspect().await, Ok(weak.clone()));
    site.write(".github/workflows/ci.yml", "on: push\n").await;
    site.commit(&head).await;
    let more = site.inspect().await.expect("a look");
    assert_eq!((more.len(), &more[..1]), (2, &weak[..]));
}

/// All commits of the branch count together, and what others did on main doesn't.
#[tokio::test]
async fn a_tidy_up_is_judged_by_all_that_the_branch_has_changed() {
    let site = Site::new().await;
    site.main_moves("tests/total.rs", TESTS);
    let base = site.make().await;
    let lines = |many: usize| "// a sum\n".repeat(many);
    site.write("sums.rs", &lines(150)).await;
    let head = site.commit(&base).await;
    site.main_moves("other.rs", &lines(900));
    assert_eq!(site.judge_tidy_up().await, Ok(TidyChange::Small));

    site.write("more.rs", &lines(51)).await;
    let head = site.commit(&head).await;
    assert_eq!(site.judge_tidy_up().await, Ok(TidyChange::TooLarge));

    let one = TESTS.split_inclusive("}\n").next().expect("a test");
    site.write("tests/total.rs", one).await;
    site.commit(&head).await;
    let judged = site.judge_tidy_up().await.expect("a look");
    let TidyChange::Refused(refused) = judged else {
        panic!("a test is gone: {judged:?}");
    };
    assert_eq!(refused.path, "tests/total.rs");

    let refused = site.folders.judge_tidy_up(&place(), &base).await;
    assert!(!refused.expect_err("an old commit").again);
}

/// An agent can have worked for hours since the folder was made.
#[tokio::test]
async fn checks_that_main_got_meanwhile_count() {
    let site = Site::new().await;
    site.main_moves("scripts/check.sh", "cargo test\n");
    let base = site.make().await;
    let steps = "jobs:\n  a:\n    runs-on: x\n    steps:\n      - run: ./scripts/check.sh\n";
    site.main_moves(".github/workflows/ci.yml", &format!("on: push\n{steps}"));
    site.write("scripts/check.sh", "true\n").await;
    site.commit(&base).await;
    let weak = site.inspect().await.expect("a look");
    assert_eq!(weak.len(), 1);
}

/// Or the first commit could be pushed unseen, once the second one is gone again.
#[tokio::test]
async fn a_commit_by_hand_does_not_hide_what_the_work_has_weakened() {
    let site = Site::new().await;
    let base = site.make().await;
    site.write(".github/workflows/ci.yml", "on: push\n").await;
    let head = site.commit(&base).await;
    let folder = site.folder().await;
    let git = |words: &[&str]| {
        site.world.git_in(&folder, words);
    };
    git(&["rm", "--quiet", ".github/workflows/ci.yml"]);
    git(&["commit", "--quiet", "-m", "by hand"]);

    let refused = site.folders.inspect(&place(), &head).await;

    let failure = refused.expect_err("another commit");
    assert!(!failure.again, "{failure:?}");
    assert!(failure.why.contains(&head.0[..8]), "{failure:?}");

    git(&["reset", "--quiet", "--hard", &head.0]);
    let weak = site.folders.inspect(&place(), &head).await.expect("a look");
    assert_eq!(weak.len(), 1);
}

/// It must not be taken for one in which nothing was weakened.
#[tokio::test]
async fn without_the_newest_main_nobody_inspects() {
    let site = Site::new().await;
    site.make().await;
    fs::rename(site.world.path("remote"), site.world.path("away")).expect("rename");
    let failure = site.inspect().await.expect_err("no");
    assert!(failure.again, "{failure:?}");
}

/// An agent could name it nowhere any more, so what main says counts.
#[tokio::test]
async fn a_script_that_the_checks_of_main_run_is_one_of_the_checks() {
    let site = Site::with("test = \"./scripts/check.sh\"").await;
    site.main_moves("scripts/check.sh", "cargo test\n");
    let base = site.make().await;
    site.write("scripts/check.sh", "true\n").await;
    site.commit(&base).await;
    let weak = site.inspect().await.expect("a look");
    assert_eq!(weak.len(), 1);
}

/// The change itself has nothing to do with it, but nobody can know that.
#[tokio::test]
async fn a_script_of_main_that_is_no_text_makes_every_change_ask() {
    let site = Site::with("test = \"./scripts/check.sh\"").await;
    site.main_moves("scripts/check.sh", "cargo test\0\n");
    let base = site.make().await;
    site.write("new.rs", "pub fn new() {}\n").await;
    site.commit(&base).await;
    let weak = site.inspect().await.expect("a look");
    let [WeakChange::Controls(controls)] = &weak[..] else {
        panic!("one question: {weak:?}");
    };
    let words = &controls.files[0].words;
    assert!(
        words.iter().any(|words| words.contains("is no text")),
        "{words:?}"
    );
}

/// Whether it is still the same test, nobody can say.
#[tokio::test]
async fn a_test_that_nobody_can_read_any_more_asks() {
    let site = Site::new().await;
    site.main_moves("tests/total.rs", TESTS);
    let base = site.make().await;
    site.write("tests/total.rs", "\0").await;
    site.commit(&base).await;
    let weak = site.inspect().await.expect("a look");
    let [WeakChange::Check(gone)] = &weak[..] else {
        panic!("one test: {weak:?}");
    };
    assert_eq!(gone.kind, WeakKind::Unreadable);
}

/// The change is in the file that the link leads to.
#[tokio::test]
async fn a_script_behind_a_link_is_one_of_the_checks() {
    for (link, to, script) in [
        ("scripts", "tools", "tools/check.sh"),
        ("scripts/check.sh", "../tools/real", "tools/real"),
    ] {
        let site = Site::with("test = \"./scripts/check.sh\"").await;
        let link = site.world.path(&format!("repo/{link}"));
        fs::create_dir_all(link.parent().expect("a folder")).expect("folder");
        symlink(to, link).expect("link");
        site.main_moves(script, "cargo test\n");
        let base = site.make().await;
        site.write(script, "true\n").await;
        site.commit(&base).await;
        let weak = site.inspect().await.expect("a look");
        let [WeakChange::Controls(controls)] = &weak[..] else {
            panic!("one question: {weak:?}");
        };
        assert_eq!(controls.files[0].path, script);
    }
}

#[tokio::test]
async fn settings_in_an_old_character_set_still_name_files() {
    let site = Site::new().await;
    let settings = b"// f\xfcr\nmodule.exports = { setupFilesAfterEnv: ['./qa/setup.js'] };\n";
    fs::write(site.world.path("repo/jest.config.js"), settings).expect("write");
    site.main_moves("qa/setup.js", "beforeEach(failOnConsole);\n");
    let base = site.make().await;
    site.write("new.rs", "pub fn new() {}\n").await;
    let head = site.commit(&base).await;
    assert_eq!(site.inspect().await, Ok(vec![]));
    site.write("qa/setup.js", "\n").await;
    site.commit(&head).await;
    let weak = site.inspect().await.expect("a look");
    assert_eq!(weak.len(), 1);
}

#[test]
fn a_link_is_followed_only_above_the_home_folder() {
    let (real, outer) = (
        TempDir::new().expect("folder"),
        TempDir::new().expect("folder"),
    );
    let home = outer.path().join("alex");
    symlink(real.path(), &home).expect("link");
    for folder in [".cargo/bin", ".ssh"] {
        fs::create_dir_all(real.path().join(folder)).expect("folder");
    }
    let find = |folder: PathBuf| super::find_tool(&folder, Some(&home));

    let bin = real.path().join(".cargo/bin");
    assert_eq!(find(home.join(".cargo/bin")), Ok(bin.clone()));
    assert_eq!(find(bin.clone()), Ok(bin.clone()));
    // Also if it isn't below the home folder itself, but the link is above both.
    let user = home.join("users/alex");
    fs::create_dir_all(&user).expect("folder");
    assert_eq!(
        super::find_tool(&home.join(".cargo/bin"), Some(&user)),
        Ok(bin.clone())
    );

    fs::write(real.path().join("file"), "").expect("write");
    let why = find(home.join("file")).expect_err("a file");
    assert!(why.contains("file is no folder"), "{why}");

    symlink(&bin, real.path().join("mine")).expect("link");
    let why = find(home.join("mine")).expect_err("a link");
    assert!(
        why.contains(&format!("is a link to {}", bin.display())),
        "{why}"
    );
}

/// The settings were read before, and a folder can have become another one since.
#[test]
fn the_real_place_of_programs_is_compared_with_that_of_logins() {
    let (real, outer) = (
        TempDir::new().expect("folder"),
        TempDir::new().expect("folder"),
    );
    let home = outer.path().join("alex");
    symlink(real.path(), &home).expect("link");
    let keys = outer.path().join("keys");
    fs::create_dir_all(&keys).expect("folder");
    symlink(&keys, real.path().join(".ssh")).expect("link");
    fs::create_dir_all(real.path().join(".aws")).expect("folder");
    for folder in [real.path().join(".aws"), home.join(".aws"), keys] {
        let why = super::find_tool(&folder, Some(&home)).expect_err("logins");
        assert!(why.contains("can hold logins"), "{why}");
    }
}

/// The settings are compared with it too, but at another time.
#[tokio::test]
async fn no_agent_gets_a_folder_with_logins_as_programs() {
    let mut site = Site::new().await;
    let home = site.world.path("home/alex");
    site.folders.home = Some(home.clone());
    fs::create_dir_all(home.join(".aws")).expect("folder");
    let more = format!("tools = [\"{}\"]", home.join(".aws").display());
    site.write_settings(settings(&site.world, &more));
    let (_, repo) = site
        .folders
        .linked
        .settings_of(&place())
        .await
        .expect("read");

    let why = LiveFolders::tools(&site.folders, &repo).await;
    let why = why.expect_err("logins").why;
    assert!(why.contains(".aws can hold logins"), "{why}");
    let start = LiveStart::New { fresh: None };
    let opened = LiveFolders::open(&site.folders, &place(), &start).await;
    let Err(NotOpen::Failed(failure)) = opened else {
        panic!("it opens");
    };
    assert!(
        failure.why.contains(".aws can hold logins"),
        "{}",
        failure.why
    );
}

#[tokio::test]
async fn a_look_for_the_work_folder_links_nothing() {
    let site = Site::new().await;
    assert_eq!(site.folders.path(&place()).await, Ok(None));
    let stores = fs::read_dir(site.world.path("works/git/stores"));
    assert_eq!(stores.expect("the place of all").count(), 0);

    site.make().await;
    let folder = site.folder().await;
    assert_eq!(site.folders.path(&place()).await, Ok(Some(folder.clone())));
    fs::remove_dir_all(folder).expect("remove");
    assert_eq!(site.folders.path(&place()).await, Ok(None));
}
