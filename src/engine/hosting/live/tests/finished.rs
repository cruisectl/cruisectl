//! Finished work folders go by themselves, beside agents that may work on the same branch.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};
use tokio::sync::Notify;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use super::stage::*;
use crate::domain::fixtures::{key, pr};
use crate::domain::{AgentAnswer, Pr, PrState, SessionState, Sha};
use crate::engine::hosting::folders::{MadeFolder, REST};
use crate::engine::hosting::{FinishedFolders, FinishedLooks, Host};
use crate::engine::hub::Hub;
use crate::engine::works::{Clock, Failure, RealClock};
use crate::ports::GitHubData;
use crate::protocol::ActionOutcome;
use crate::store::{Program, SavedSession};

const BRANCH: &str = "feat/PAY-155";
const OTHER: &str = "feat/PAY-156";
/// Far more than anything here takes.
const PATIENCE: Duration = Duration::from_secs(60);

/// Has a folder for each of these branches until it goes.
struct TwoFolders {
    there: Mutex<Vec<&'static str>>,
    went: Mutex<Vec<(MadeFolder, Sha)>>,
    /// This one always has to stay.
    stays: Option<&'static str>,
    /// Waits for `go_on` before each one goes.
    is_slow: bool,
    looks: AtomicUsize,
    has_begun: Notify,
    go_on: Notify,
}

impl Default for TwoFolders {
    fn default() -> Self {
        Self {
            there: Mutex::new(vec![BRANCH, OTHER]),
            went: Mutex::default(),
            stays: None,
            is_slow: false,
            looks: AtomicUsize::new(0),
            has_begun: Notify::new(),
            go_on: Notify::new(),
        }
    }
}

fn folder(branch: &str) -> MadeFolder {
    MadeFolder {
        repo: REPO.into(),
        branch: branch.into(),
        path: Path::new("/work").join(branch),
    }
}

#[async_trait]
impl FinishedFolders for TwoFolders {
    async fn made(&self) -> Result<Vec<MadeFolder>, Failure> {
        self.looks.fetch_add(1, Ordering::Relaxed);
        let there = self.there.lock().expect("no panic");
        Ok(there.iter().map(|branch| folder(branch)).collect())
    }

    async fn put_away(
        &self,
        of: &MadeFolder,
        merged: &Sha,
        _: Timestamp,
    ) -> Result<PathBuf, Failure> {
        self.has_begun.notify_one();
        if self.is_slow {
            self.go_on.notified().await;
        }
        if self.stays == Some(&*of.branch) {
            return Err(failure("The work folder has changes"));
        }
        self.there
            .lock()
            .expect("no panic")
            .retain(|it| *it != of.branch);
        let mut went = self.went.lock().expect("no panic");
        went.push((of.clone(), merged.clone()));
        Ok("/trash".into())
    }
}

impl TwoFolders {
    fn went(&self) -> Vec<String> {
        let went = self.went.lock().expect("no panic");
        went.iter()
            .map(|(folder, _)| folder.branch.clone())
            .collect()
    }
}

fn merged(number: u32, branch: &str) -> Pr {
    let long_ago = Timestamp::now() - REST - REST;
    let mut merged = Pr {
        branch: branch.into(),
        state: PrState::Merged(long_ago),
        ..pr(number)
    };
    // As GitHub writes it.
    merged.id.repo = REPO.to_uppercase();
    merged
}

async fn with(folders: TwoFolders) -> (Stage, Arc<TwoFolders>) {
    let stage = Stage::without_agents().await;
    let folders = begin(&stage, folders);
    (stage, folders)
}

/// Both folders are of merged pull requests.
fn begin(stage: &Stage, folders: TwoFolders) -> Arc<TwoFolders> {
    let folders = Arc::new(folders);
    let looks = FinishedLooks::new(folders.clone(), Arc::new(RealClock));
    let host = stage.host().with_live(stage.live());
    stage.engine.set_host(host.with_finished(looks));
    knows(stage, vec![merged(1, BRANCH), merged(2, OTHER)]);
    folders
}

/// These are all pull requests that the engine knows.
fn knows(stage: &Stage, prs: Vec<Pr>) {
    let now = stage.snapshot();
    let data = GitHubData {
        me: now.github_me.clone(),
        repos: now.repos.clone(),
        prs,
        runs: Vec::new(),
    };
    stage.engine.change(|state| {
        let me = state.github.me_now.take();
        state.github = Hub::of_saved(data);
        state.github.me_now = me;
    });
}

fn host(stage: &Stage) -> Arc<Host> {
    stage.engine.host().expect("a host")
}

impl Stage {
    async fn clean_up(&self) {
        self.clean_up_at(Timestamp::now()).await;
    }

    async fn clean_up_at(&self, now: Timestamp) {
        self.engine.put_finished_away(&host(self), now).await;
    }
}

#[tokio::test]
async fn the_folders_of_merged_pull_requests_go_after_the_start() {
    let (mut stage, folders) = with(TwoFolders::default()).await;
    let open = Pr {
        state: PrState::Open,
        ..merged(2, OTHER)
    };
    knows(&stage, vec![merged(1, BRANCH), open]);

    stage.run().await;

    let has_gone = async {
        while folders.went().is_empty() {
            tokio::task::yield_now().await;
        }
    };
    let has_gone = timeout(PATIENCE, has_gone).await;
    has_gone.expect("one should go");
    stage.clean_up().await;
    let head = merged(1, BRANCH).head;
    let went = folders.went.lock().expect("no panic").clone();
    assert_eq!(went, [(folder(BRANCH), head)]);
    stage.stop().await;
}

#[tokio::test]
async fn a_folder_that_has_to_stay_holds_up_no_other() {
    let (stage, folders) = with(TwoFolders {
        stays: Some(BRANCH),
        ..TwoFolders::default()
    })
    .await;
    stage.clean_up().await;
    assert_eq!(folders.went(), [OTHER]);
}

#[tokio::test]
async fn no_folder_goes_while_an_agent_in_a_terminal_works_there() {
    let (stage, folders) = with(TwoFolders::default()).await;
    let session = stage.start().await;

    stage.clean_up().await;

    assert_eq!(folders.went(), [OTHER]);
    stage.engine.terminals().stop(session).expect("runs");
    stage.until_put_away(session).await;
    // Its session is in no folder of these two. The note comes a moment before the end.
    let late = Timestamp::now() + REST + REST;
    let has_gone = async {
        while folders.went().len() < 2 {
            stage.clean_up_at(late).await;
            tokio::task::yield_now().await;
        }
    };
    let has_gone = timeout(PATIENCE, has_gone).await;
    has_gone.expect("it should go after the agent");
}

#[tokio::test]
async fn no_folder_goes_while_an_agent_works_there_by_itself() {
    let (mut stage, folders) = with(TwoFolders::default()).await;
    knows(&stage, vec![]);
    stage.run().await;
    let outcome = stage.hand_over(BRANCH).await;
    assert!(matches!(outcome, ActionOutcome::Done(_)), "{outcome:?}");
    knows(&stage, vec![merged(1, BRANCH), merged(2, OTHER)]);

    stage.clean_up().await;

    assert_eq!(folders.went(), [OTHER]);
    stage.stop().await;
}

/// The user can still ask it something about the merged code.
#[tokio::test]
async fn no_folder_goes_in_which_a_session_was_lately() {
    let mut stage = Stage::without_agents().await;
    stage.stop().await;
    let now = Timestamp::now();
    let session = |branch: &str, program, since| SavedSession {
        id: Uuid::new_v4(),
        account: None,
        program,
        folder: folder(branch).path.join("src"),
        conversation: None,
        state: SessionState::Finished,
        since,
        notes: Vec::new(),
        open_push: None,
    };
    let agent = Program::Agent {
        agent: "claude".into(),
        story: key(STORY),
        repo: REPO.into(),
    };
    let hour = SignedDuration::from_hours(1);
    for program in [agent, Program::Shell] {
        stage.save(&[
            session(BRANCH, program.clone(), now - REST + hour),
            session(OTHER, program, now - REST - hour),
        ]);
        stage.next_without_agents().await;
        let folders = begin(&stage, TwoFolders::default());

        stage.clean_up_at(now).await;

        assert_eq!(folders.went(), [OTHER]);
        stage.stop().await;
    }
}

/// Only its place is still known, so it may not be over.
#[tokio::test]
async fn no_folder_goes_of_a_work_that_is_skipped() {
    let (mut stage, _) = with(TwoFolders::default()).await;
    knows(&stage, vec![]);
    stage.run().await;
    let outcome = stage.hand_over(BRANCH).await;
    assert!(matches!(outcome, ActionOutcome::Done(_)), "{outcome:?}");
    stage.stop().await;
    let database = rusqlite::Connection::open(stage.dir.path().join("data.db"));
    let database = database.expect("a database");
    let changed = database.execute("UPDATE works SET id = 'x'", []);
    assert_eq!(changed.expect("a change"), 1);
    stage.next_without_agents().await;
    let folders = begin(&stage, TwoFolders::default());

    stage.clean_up().await;

    assert_eq!(folders.went(), [OTHER]);
}

/// Says what a test wants.
struct Wall(Mutex<Timestamp>);

impl Clock for Wall {
    fn now(&self) -> Timestamp {
        *self.0.lock().expect("no panic")
    }
}

/// The computer can sleep between two looks at the clock.
#[tokio::test]
async fn it_looks_again_each_day() {
    let mut stage = Stage::without_agents().await;
    let folders = Arc::new(TwoFolders::default());
    let clock = Arc::new(Wall(Mutex::new(Timestamp::now())));
    let mut looks = FinishedLooks::new(folders.clone(), clock.clone());
    looks.pause = Duration::from_millis(1);
    let host = stage.host().with_live(stage.live());
    stage.engine.set_host(host.with_finished(looks));
    stage.run().await;
    for day in 1..=3 {
        wait_for(|| folders.looks.load(Ordering::Relaxed) >= day).await;
        sleep(Duration::from_millis(50)).await;
        assert_eq!(
            folders.looks.load(Ordering::Relaxed),
            day,
            "only once a day"
        );
        let mut now = clock.0.lock().expect("no panic");
        *now += SignedDuration::from_hours(24);
    }
    stage.stop().await;
}

/// What an agent has left when the engine ended can be only in its own Git folder.
#[tokio::test]
async fn it_looks_only_after_what_agents_have_left_is_taken_over() {
    let mut stage = Stage::without_agents().await;
    stage.stop().await;
    stage.save(&[SavedSession {
        id: Uuid::new_v4(),
        account: stage.account(),
        program: Program::Agent {
            agent: "claude".into(),
            story: key(STORY),
            repo: REPO.into(),
        },
        folder: stage.fake.folder.clone(),
        conversation: None,
        state: SessionState::Working,
        since: Timestamp::now(),
        notes: Vec::new(),
        open_push: None,
    }]);
    stage.next_without_agents().await;
    stage.fake.now().before = Ok(Some(BRANCH.into()));
    stage.fake.now().is_slow = true;
    let folders = begin(&stage, TwoFolders::default());
    let looks = || folders.looks.load(Ordering::Relaxed);
    stage.run().await;
    let asked = format!("branch of {REPO}");
    wait_for(|| stage.fake.did().contains(&asked)).await;
    sleep(Duration::from_millis(50)).await;
    assert_eq!(looks(), 0);

    stage.fake.go_on.notify_one();

    wait_for(|| looks() > 0).await;
    stage.stop().await;
}

async fn wait_for(is_so: impl Fn() -> bool) {
    let waits = async {
        while !is_so() {
            sleep(Duration::from_millis(1)).await;
        }
    };
    timeout(PATIENCE, waits).await.expect("in time");
}

/// Works that nobody can read could be at it.
#[tokio::test]
async fn no_folder_goes_while_nobody_knows_who_works_there() {
    let (stage, folders) = with(TwoFolders::default()).await;
    let database = rusqlite::Connection::open(stage.dir.path().join("data.db"));
    let database = database.expect("a database");
    database
        .execute_batch("ALTER TABLE works RENAME TO away")
        .expect("rename");

    stage.clean_up().await;

    assert_eq!(folders.went(), [""; 0]);
}

#[tokio::test]
async fn no_agent_starts_while_a_folder_goes() {
    let (stage, folders) = with(TwoFolders {
        is_slow: true,
        ..TwoFolders::default()
    })
    .await;
    let seen = stage.seen().await;
    let meanwhile = async {
        folders.has_begun.notified().await;
        let answer = stage.begin_with(seen).await;
        folders.go_on.notify_one();
        folders.has_begun.notified().await;
        folders.go_on.notify_one();
        answer
    };

    let ((), answer) = tokio::join!(stage.clean_up(), meanwhile);

    let AgentAnswer::Failed(why) = answer else {
        panic!("no agent may start: {answer:?}");
    };
    // Nobody has asked for it.
    let busy = "Its work folder is being cleaned up";
    assert!(why.starts_with(busy), "{why}");
    assert!(why.ends_with("Try again in a moment."), "{why}");
    assert_eq!(folders.went(), [BRANCH, OTHER]);
}
