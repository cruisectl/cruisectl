//! Which work folders go by themselves after a merge, and all that keeps one there.

use jiff::Timestamp;

use super::*;
use crate::domain::half_merge::{MergeAt, MergeEnd};
use crate::domain::put_aside::{AsideId, AsideKind};
use crate::engine::hosting::folders::MadeFolder;
use crate::engine::hosting::folders::finished::REST;
use crate::engine::hosting::{AsideFolders, FinishedFolders, HalfMerges};
use crate::git::stops::{run_until, watch};

const TOTAL: &str = "total.rs";

/// Nobody has touched anything for long enough.
fn later() -> Timestamp {
    Timestamp::now() + REST + Duration::from_secs(60)
}

fn paths_in(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).expect("a folder");
    entries
        .map(|entry| entry.expect("an entry").path())
        .collect()
}

/// A commit of the work is on GitHub, and merged there with a commit of its own.
pub(in crate::engine::hosting) async fn merged_in(site: &Site) -> Sha {
    let base = site.make().await;
    site.write("new.rs", "new\n").await;
    let head = site.commit(&base).await;
    let pushed = site.folders.push(&place(), &head).await;
    pushed.expect("push");
    site.main_moves("new.rs", "new\n");
    head
}

async fn merged() -> (Site, Sha) {
    let site = Site::new().await;
    let head = merged_in(&site).await;
    (site, head)
}

impl Site {
    fn made_folder(&self) -> MadeFolder {
        let works = self.world.path("works/work/shop/pay");
        let [path] = &paths_in(&works)[..] else {
            panic!("there should be one work folder");
        };
        MadeFolder {
            repo: "shop/pay".into(),
            branch: BRANCH.into(),
            path: path.canonicalize().expect("a path"),
        }
    }

    fn delete_on_github(&self) {
        self.world.git_in("remote", &["branch", "-D", BRANCH]);
    }

    async fn put_away_at(&self, merged: &Sha, now: Timestamp) -> Result<PathBuf, Failure> {
        self.folders
            .put_away(&self.made_folder(), merged, now)
            .await
    }

    async fn is_there(&self) -> bool {
        let path = self.folders.path(&place()).await;
        path.expect("a look").is_some()
    }

    pub(in crate::engine::hosting) fn trashed(&self) -> usize {
        let folder = self.world.path("works/trash/shop/pay");
        fs::read_dir(folder).map_or(0, Iterator::count)
    }

    /// Why it has to stay, although the merge was long ago.
    async fn stays(&self, merged: &Sha) -> String {
        let failure = self.put_away_at(merged, later()).await;
        let failure = failure.expect_err("it has to stay");
        assert!(self.is_there().await, "{failure:?}");
        assert_eq!(self.trashed(), 0, "{failure:?}");
        failure.why
    }

    fn user_does(&self, folder: &Path, words: &[&str]) {
        self.world.git_in(folder, words);
    }
}

#[tokio::test]
async fn a_folder_whose_work_was_merged_goes_to_the_trash() {
    for is_deleted in [false, true] {
        let (site, head) = merged().await;
        if is_deleted {
            site.delete_on_github();
        }
        assert_eq!(site.folders.made().await, Ok(vec![site.made_folder()]));

        let gone = site.put_away_at(&head, later()).await.expect("it goes");

        assert!(!site.is_there().await, "deleted: {is_deleted}");
        assert_eq!(site.folders.made().await, Ok(vec![]));
        let text = fs::read_to_string(gone.join("new.rs"));
        assert_eq!(text.expect("it is in the trash"), "new\n");
        assert_eq!(site.trashed(), 1);
    }
}

/// GitHub has brought in main there, for example, and nobody has loaded that.
#[tokio::test]
async fn a_folder_goes_too_if_the_pull_request_had_more_in_the_end() {
    let (site, _) = merged().await;
    site.user_does(&site.world.path("repo"), &["fetch", "--quiet", "origin"]);
    let from = format!("origin/{BRANCH}");
    let repo = site.world.path("repo");
    site.user_does(&repo, &["checkout", "--quiet", "-b", "more", &from]);
    site.world.write("repo/more.rs", "more\n");
    site.user_does(&repo, &["add", "."]);
    site.user_does(&repo, &["commit", "--quiet", "-m", "more"]);
    let to = format!("more:refs/heads/{BRANCH}");
    site.user_does(&repo, &["push", "--quiet", "origin", &to]);
    let head = site.on_github(BRANCH).expect("a commit");

    site.put_away_at(&head, later()).await.expect("it goes");

    assert!(!site.is_there().await);
}

#[tokio::test]
async fn a_folder_that_somebody_has_touched_lately_stays() {
    let (site, head) = merged().await;
    let early = Timestamp::now() + REST - Duration::from_secs(60 * 60);
    let failure = site.put_away_at(&head, early).await.expect_err("too early");
    assert!(failure.why.contains("lately"), "{failure:?}");
    assert!(site.is_there().await);
}

/// Nothing came into the folder itself.
#[tokio::test]
async fn a_folder_in_which_somebody_has_only_looked_around_lately_stays() {
    for case in ["checkout", "fetch", "the same text"] {
        let (site, head) = merged().await;
        let folder = site.folder().await;
        sleep(Duration::from_millis(50)).await;
        let lately = Timestamp::now();
        match case {
            "checkout" => {
                site.user_does(&folder, &["checkout", "--quiet", "--detach"]);
                site.user_does(&folder, &["checkout", "--quiet", BRANCH]);
            }
            "fetch" => site.user_does(&folder, &["fetch", "--quiet"]),
            _ => site.write("new.rs", "new\n").await,
        }
        let failure = site.put_away_at(&head, lately + REST).await;
        let failure = failure.expect_err("it has to stay");
        assert!(failure.why.contains("lately"), "{case}: {failure:?}");
        assert!(site.is_there().await);
    }
}

/// The look for each day must not count as use.
#[tokio::test]
async fn a_folder_that_had_to_stay_goes_once_nothing_keeps_it() {
    let (site, head) = merged().await;
    sleep(Duration::from_millis(50)).await;
    let first = Timestamp::now();
    let unknown = Sha("1".repeat(40));
    site.stays(&unknown).await;
    let gone = site.put_away_at(&head, first + REST).await;
    gone.expect("nobody has used it since");
}

/// The user wants it, or they wouldn't have put it back.
#[tokio::test]
async fn a_folder_that_was_put_back_stays_for_another_week() {
    let (site, head) = merged().await;
    let gone = site.put_away_at(&head, later()).await.expect("it goes");
    // The file system counts in steps of some milliseconds.
    sleep(Duration::from_millis(50)).await;
    let back = Timestamp::now();
    let id = AsideId {
        repo: "shop/pay".into(),
        kind: AsideKind::WorkFolder,
        folder: gone
            .file_name()
            .expect("a name")
            .to_str()
            .expect("text")
            .into(),
    };
    site.folders.put_back(&id).await.expect("back");

    let failure = site.put_away_at(&head, back + REST).await;

    assert!(failure.is_err(), "{failure:?}");
    assert!(site.is_there().await);
    site.put_away_at(&head, later())
        .await
        .expect("nobody needed it");
}

/// Files that it has undone, or one that was cut off and that nobody has looked at since.
#[tokio::test]
async fn a_folder_in_which_a_setup_has_undone_something_unheard_stays() {
    let begun = r#"[{"command":"true","given":{}},{"total.rs":null}]"#;
    for (begun, lost) in [("null", r#"["total.rs"]"#), (begun, "[]")] {
        let (site, head) = merged().await;
        let note =
            format!(r#"{{"version":1,"done":null,"begun":{begun},"changed":{{}},"lost":{lost}}}"#);
        site.write(".git/cruisectl-setup.json", &note).await;
        let why = site.stays(&head).await;
        assert!(why.contains("setup"), "{why}");
    }
}

#[tokio::test]
async fn a_folder_with_files_that_are_not_committed_stays() {
    for (file, text) in [(TOTAL, "hours of work\n"), ("notes.md", "mine\n")] {
        let (site, head) = merged().await;
        site.write(file, text).await;
        let why = site.stays(&head).await;
        assert!(why.contains("not committed"), "{why}");
        assert_eq!(site.read(file).await, text);
    }
}

/// They can be all that the user has of them.
#[tokio::test]
async fn a_folder_with_files_that_git_ignores_stays() {
    let site = Site::new().await;
    site.main_moves(".gitignore", "*.local\n");
    let head = merged_in(&site).await;
    site.write("keys.local", "mine\n").await;

    let why = site.stays(&head).await;

    assert!(why.contains("files that Git ignores"), "{why}");
}

/// A setup can make them again, and the user has the originals.
#[tokio::test]
async fn what_only_a_setup_has_made_keeps_no_folder_there() {
    let more = "setup = \"mkdir -p deps && touch deps/made\"\ncopy_files = [\".env.test\"]";
    let Some(site) = prepare::site(more).await else {
        return;
    };
    prepare::worked(&site).await;
    let head = merged_in_place(&site).await;
    let env = site.world.path("repo/.env.test");
    site.write(".env.test", "of the agent\n").await;
    site.stays(&head).await;
    site.write(".env.test", "of the user\n").await;
    fs::rename(&env, site.world.path("away")).expect("move");
    let why = site.stays(&head).await;
    assert!(why.contains("files that Git ignores"), "{why}");
    fs::rename(site.world.path("away"), &env).expect("move");

    site.put_away_at(&head, later()).await.expect("it goes");

    assert!(!site.is_there().await);
}

/// Such as a file with the versions of packages. The user was asked about it, and has kept it.
#[tokio::test]
async fn a_folder_goes_after_a_change_of_the_setup_was_merged() {
    let more = "setup = \"echo more >> total.rs\"";
    let Some(site) = prepare::site(more).await else {
        return;
    };
    let asked = prepare::ready(&site).await.how;
    let asked = asked.expect_err("a question");
    assert!(asked.why.contains(TOTAL), "{asked:?}");
    let head = merged_in_place(&site).await;

    site.put_away_at(&head, later()).await.expect("it goes");

    assert!(!site.is_there().await);
}

/// It is only there, for example a local database. In the trash, it would be deleted later.
#[tokio::test]
async fn a_folder_with_files_of_the_user_beside_those_of_the_setup_stays() {
    let more = "setup = \"mkdir -p deps && touch deps/made\"";
    let Some(site) = prepare::site(more).await else {
        return;
    };
    prepare::worked(&site).await;
    let head = merged_in_place(&site).await;
    sleep(Duration::from_millis(50)).await;
    site.write("deps/mine.db", "hours of data\n").await;

    let why = site.stays(&head).await;

    assert!(why.contains("files that Git ignores"), "{why}");
    assert_eq!(site.read("deps/mine.db").await, "hours of data\n");
}

/// The folder is there already.
async fn merged_in_place(site: &Site) -> Sha {
    let base = site.folders.newest(&place()).await.expect("a look").commit;
    site.write("new.rs", "new\n").await;
    let head = site.commit(&base).await;
    site.folders.push(&place(), &head).await.expect("push");
    head
}

#[tokio::test]
async fn a_folder_with_commits_that_are_not_in_the_pull_request_stays() {
    for is_pushed in [false, true] {
        let (site, head) = merged().await;
        site.write("more.rs", "more\n").await;
        let more = site.commit(&head).await;
        if is_pushed {
            site.folders.push(&place(), &more).await.expect("push");
        }
        let why = site.stays(&head).await;
        assert!(why.contains("commits"), "pushed: {is_pushed}, {why}");
    }
}

#[tokio::test]
async fn a_folder_with_work_on_another_branch_or_in_a_stash_stays() {
    for case in ["branch", "checked out", "stash"] {
        let (site, head) = merged().await;
        let folder = site.folder().await;
        let git = |words: &[&str]| site.user_does(&folder, words);
        match case {
            "stash" => {
                site.write(TOTAL, "hours of work\n").await;
                git(&["stash", "--quiet"]);
            }
            _ => {
                git(&["checkout", "--quiet", "-b", "mine"]);
                site.write("mine.rs", "mine\n").await;
                git(&["add", "."]);
                git(&["commit", "--quiet", "-m", "mine"]);
                if case == "branch" {
                    git(&["checkout", "--quiet", BRANCH]);
                }
            }
        }
        site.stays(&head).await;
    }
}

/// It has nothing of its own, but the user left it like this.
#[tokio::test]
async fn a_folder_in_which_another_branch_is_checked_out_stays() {
    let (site, head) = merged().await;
    let folder = site.folder().await;
    site.user_does(&folder, &["checkout", "--quiet", "-b", "same"]);
    let why = site.stays(&head).await;
    assert!(why.contains("branch"), "{why}");
}

#[tokio::test]
async fn a_folder_in_which_a_merge_waits_or_has_left_work_stays() {
    let (site, head) = merged().await;
    // It is in the pull request too, so that only the merge keeps the folder there.
    site.write(TOTAL, "ours\n").await;
    let head = site.commit(&head).await;
    site.folders.push(&place(), &head).await.expect("push");
    site.main_moves(TOTAL, "theirs\n");
    let conflict = site.folders.merge_main(&place(), &head).await;
    assert!(matches!(conflict, Ok(Merged::Conflict { .. })));
    site.stays(&head).await;

    site.write(TOTAL, "hours of work\n").await;
    let at = MergeAt {
        repo: "shop/pay".into(),
        branch: BRANCH.into(),
    };
    site.folders
        .end(&at, &MergeEnd::Undo)
        .await
        .expect("undone");
    let tree = site.folders.newest(&place()).await.expect("a look").tree;
    assert_eq!(site.folders.tree(&place()).await, Ok(tree));

    let why = site.stays(&head).await;
    assert!(why.contains("no branch has any more"), "{why}");
}

/// They are only in its own Git folder until somebody takes them over.
#[tokio::test]
async fn a_folder_with_commits_of_an_agent_in_a_terminal_stays() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let head = merged_in(&site).await;
    let agent = live::git_of(&site.open().await.place);
    site.world.agent_work(&agent, "agent.rs");
    fs::remove_file(site.folder().await.join("agent.rs")).expect("delete");

    let why = site.stays(&head).await;

    assert!(why.contains("not at the remote"), "{why}");
}

/// Nobody ever takes those over, so they don't belong to the work. But they aren't lost.
#[tokio::test]
async fn commits_of_an_agent_that_works_by_itself_are_put_aside_first() {
    let (site, head) = merged().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let place = site.folders.agent_place(&place()).await.expect("a place");
    let commit = site.world.agent_work(&live::git_of(&place), "agent.rs");
    fs::remove_file(site.folder().await.join("agent.rs")).expect("delete");

    site.put_away_at(&head, later()).await.expect("it goes");

    let list = site.folders.put_aside().await.expect("a list").entries;
    let agent = list.iter().find(|one| one.id.kind == AsideKind::AgentGit);
    let (first, rest) = commit.as_str().split_at(2);
    let objects = Path::new(&agent.expect("its own").path).join("objects");
    assert!(objects.join(first).join(rest).exists());
}

/// It would go along to the trash, and the user would work on there.
#[tokio::test]
async fn a_folder_with_an_open_terminal_stays() {
    let (site, head) = merged().await;
    let mut shell = Command::new("sleep");
    let shell = shell.arg("100").current_dir(site.folder().await).spawn();
    let shell = Ended(shell.expect("sleep"));

    let why = site.stays(&head).await;

    assert!(why.contains("terminal"), "{why}");
    drop(shell);
    site.put_away_at(&head, later()).await.expect("it goes");
}

/// The remote can take long to answer.
#[tokio::test]
async fn a_folder_with_a_terminal_that_opens_meanwhile_stays() {
    let mut steps = 0;
    for before_the_end in [None, Some(3), Some(8), Some(15)] {
        let (site, head) = merged().await;
        let folder = site.folder().await;
        let seen = Arc::new(Mutex::new((0_usize, None)));
        let opens_at = before_the_end.map(|before| steps - before);
        let (shared, place) = (seen.clone(), folder.clone());
        let each = move || {
            let mut seen = shared.lock().expect("no panic");
            if Some(seen.0) == opens_at {
                let mut shell = Command::new("sleep");
                let shell = shell.arg("100").current_dir(&place).spawn();
                seen.1 = Some(Ended(shell.expect("sleep")));
            }
            seen.0 += 1;
        };

        let gone = watch(each, site.put_away_at(&head, later())).await;

        if opens_at.is_none() {
            gone.expect("it goes");
            steps = seen.lock().expect("no panic").0;
            continue;
        }
        let failure = gone.expect_err("it has to stay");
        assert!(failure.why.contains("terminal"), "{failure:?}");
        assert_eq!(site.read("new.rs").await, "new\n");
        assert_eq!(site.trashed(), 0);
    }
}

#[tokio::test]
async fn a_folder_in_which_a_program_of_an_agent_still_runs_stays() {
    let (site, head) = merged().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let _program = in_sandbox(&site.folder().await);
    let why = site.stays(&head).await;
    assert!(why.contains("still runs"), "{why}");
}

/// Nobody can say then what the remote has.
#[tokio::test]
async fn without_the_remote_every_folder_stays() {
    let (site, head) = merged().await;
    fs::rename(site.world.path("remote"), site.world.path("away")).expect("move");
    site.stays(&head).await;
}

#[tokio::test]
async fn a_merge_that_nobody_knows_here_moves_nothing() {
    let (site, _) = merged().await;
    site.stays(&Sha("1".repeat(40))).await;
    site.stays(&Sha("main".into())).await;
}

/// The computer can stop at any moment.
#[tokio::test]
async fn a_stop_in_the_middle_leaves_the_folder_whole() {
    let (site, head) = merged().await;
    let folder = site.made_folder();
    let mut step = 0;
    loop {
        let away = Box::pin(site.folders.put_away(&folder, &head, later()));
        if run_until(step, away).await.is_some() {
            break;
        }
        let [here] = &site.folders.made().await.expect("a look")[..] else {
            assert_eq!(site.trashed(), 1, "step {step}");
            break;
        };
        assert_eq!((here, site.trashed()), (&folder, 0), "step {step}");
        assert_eq!(site.read("new.rs").await, "new\n");
        step += 1;
    }
    assert!(step > 0);
}

#[tokio::test]
async fn without_works_there_is_no_folder_and_nothing_is_made() {
    let site = Site::new().await;
    assert_eq!(site.folders.made().await, Ok(vec![]));
    assert!(!site.world.path("works").exists());
}

/// Its name can stand there twice, and another repo can be on a disk that is away.
#[tokio::test]
async fn each_folder_is_named_once_and_one_bad_repo_hides_no_other() {
    let (site, _) = merged().await;
    let path = site.world.path("repo").display().to_string();
    let bad = site.world.path("home").display().to_string();
    let second = site.world.path("second").display().to_string();
    let remote = site.world.path("shop/pay").display().to_string();
    site.user_does(&site.world.root, &["clone", "--quiet", &remote, &second]);
    site.write_settings(format!(
        "[[repos]]\npath = \"{bad}\"\ngithub = \"shop/bad\"\n\
         [[repos]]\npath = \"{path}\"\ngithub = \"shop/pay\"\n\
         [[repos]]\npath = \"{second}\"\ngithub = \"shop/pay\"\n"
    ));
    assert_eq!(site.folders.made().await, Ok(vec![site.made_folder()]));
}
