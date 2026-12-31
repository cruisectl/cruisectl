//! Git, GitHub, agents and tests, made up. The world keeps the truth and goes on
//! when an engine dies, and it panics at once about what must never happen.

use tempfile::TempDir;

use super::*;
use crate::ai::Program;
use crate::domain::Remark;
use crate::domain::tidy_up::TidyChange;
use crate::engine::works::TrialRequest;
use crate::ports::NamedTemplate;

/// How long each call takes.
pub const SHORT: Duration = Duration::from_secs(1);
/// How long an agent takes.
pub const LONG: Duration = Duration::from_secs(100);
/// The login that the works act for.
pub const ME: &str = "a1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub sha: Sha,
    pub parents: Vec<Sha>,
    pub files: String,
}

#[derive(Clone, Debug, Default)]
pub struct Folder {
    pub commits: Vec<Commit>,
    pub files: String,
    /// The files from before a merge that isn't finished. Until it is gone, nothing can be
    /// pushed.
    pub half_merge: Option<String>,
    /// How many use it now.
    users: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FakePr {
    pub id: PrId,
    /// The login that opened it.
    pub by: String,
    pub branch: String,
    pub title: String,
    pub body: String,
    pub state: State,
    pub part: Option<String>,
    /// The commits for which Copilot was asked.
    pub asked: Vec<Sha>,
    /// Whether a person has changed the description since it was opened.
    pub is_edited: bool,
}

/// A test that is gone, with this ID.
pub fn weak_change(id: &str) -> WeakChange {
    WeakChange::Check(Weakened {
        id: WeakId(id.into()),
        kind: WeakKind::TestGone,
        path: "tests/pay.rs".into(),
        line: Some(3),
        is_old_line: false,
        was: "fn it_pays()".into(),
        now: String::new(),
        words: "The test it_pays is gone.".into(),
    })
}

/// A check of titles, as its workflow is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TitleCheck {
    pub name: &'static str,
    /// What the title has to begin with.
    pub wants: &'static str,
    /// It also runs when somebody changes the title, not only after a push.
    pub is_for_edits: bool,
}

/// What goes wrong, or is there from the beginning.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each one is a fact of its own"
)]
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// The program that the settings of a company stop.
    pub company_stops: Option<Program>,
    /// The first files that are pushed have a failed check.
    pub needs_fix: bool,
    /// Our own tests end because of that.
    pub tests_out_of_memory: Option<OutOfMemory>,
    /// Something that an agent started ended because of that.
    pub agents_out_of_memory: Option<OutOfMemory>,
    /// A run is cancelled at its first attempt.
    pub is_cancelled: bool,
    /// The main branch has something that conflicts.
    pub has_moved_main: bool,
    /// GitHub makes the next deed, but its answer gets lost.
    pub loses_answer: bool,
    /// The next text with new words around our part never arrives, and nobody hears that.
    pub loses_words: bool,
    /// Somebody replaces this in a description right before our next change of it.
    pub late_edit: Option<(&'static str, &'static str)>,
    /// The model that the settings name for agents.
    pub model: Option<String>,
    /// Agents go on until somebody stops them.
    pub is_endless: bool,
    /// Each agent tells something ten times in a second.
    pub is_chatty: bool,
    /// The main branch merges without a conflict.
    pub merges_cleanly: bool,
    /// The solution of a conflict has to have this.
    pub main_wants: Option<String>,
    pub is_lost_unread: bool,
    /// The conversation is gone when an agent wants to go on with it.
    pub loses_conversation: bool,
    /// The program of the next agent doesn't start, as with a wrong name of a model.
    pub has_no_start: bool,
    /// Nobody can tell whether a program of the last engine still runs.
    pub is_loud: bool,
    /// The agent changes nothing and is stopped by the limit of its provider.
    pub has_usage_limit: bool,
    /// GitHub doesn't answer, and surely gets nothing.
    pub is_offline: bool,
    /// The templates that GitHub offers for a repo without one of its own.
    pub owner_templates: Vec<NamedTemplate>,
    /// Copilot reviews by itself what is opened.
    pub has_review_rule: bool,
    /// GitHub doesn't show yet who was asked for a review.
    pub hides_reviewers: bool,
    /// What became of the reviews by Copilot, if they aren't just done.
    pub copilot: Option<CopilotReview>,
    /// How the next requests to Copilot end, the last one first. None of them arrives.
    pub bad_requests: Vec<PortError>,
    /// Our own code panics before a commit of this work, and when it reads its facts.
    pub mistake: Option<WorkId>,
    /// One more test that passes.
    pub test_name: Option<String>,
    /// A file that no work changes, with its text.
    pub old_file: Option<(&'static str, &'static str)>,
    /// How the tests are started, if not as usual.
    pub test_command: Option<String>,
    /// Our own code panics when it reads what an agent of this work said.
    pub misreads: Option<WorkId>,
    /// Our own code panics when it is asked for the program of an agent.
    pub has_no_program: bool,
    /// Somebody else is logged in to GitHub now.
    pub has_other_login: bool,
    /// GitHub doesn't tell what a pull request says about itself.
    pub hides_texts: bool,
    /// How the next looks at these texts end, the last one first.
    pub bad_texts: Vec<PortError>,
    /// After so many times, GitHub hides them.
    pub shows_texts: Option<usize>,
    /// GitHub names a pull request, but doesn't show it.
    pub hides_prs: bool,
    /// So many pushes are refused by a hook of the repo.
    pub refused_pushes: usize,
    /// So many checks find that the story isn't clear.
    pub unclear_checks: usize,
    /// So many builds fail before their agent runs.
    pub failed_jobs: usize,
    /// Git can't read the commits.
    pub has_no_commits: bool,
    /// Git can't tell the changes of a commit any more once there is a newer one.
    pub loses_changes: bool,
    /// Git hangs for a minute when somebody looks for one of these files in a commit.
    pub slow_files: Vec<String>,
    /// Nobody can look where the work folder is, and it takes so long to find that out.
    pub hides_folder_for: Option<Duration>,
    /// How long it takes to read the facts, if not a moment.
    pub facts_take: Option<Duration>,
    /// How long each push takes, if not a moment.
    pub push_takes: Option<Duration>,
    /// How long our tests run, if not a moment.
    pub test_run_takes: Option<Duration>,
    /// How long it takes to look for tests in a commit, if not a moment.
    pub tests_take: Option<Duration>,
    /// The next look for a deed gets this answer.
    pub bad_look: Option<PortError>,
    /// The next look at a pull request gets this answer.
    pub bad_read: Option<PortError>,
    /// The ID of a check that the agent weakened. See [`weak_change`].
    pub weakened: Option<String>,
    /// What becomes of the next looks at a tidy-up, the last one first. The others are small.
    pub tidied: Vec<TidyChange>,
    /// The files below `.github` that every pull request changes.
    pub changed_checks: Vec<String>,
    /// Somebody has given all pull requests another target.
    pub has_other_base: bool,
    /// The criteria of every story, for pages of proofs.
    pub criteria: Vec<String>,
    /// It takes a moment to find the message of a commit.
    pub has_slow_messages: bool,
    /// The message of all commits, if it isn't the usual one.
    pub message: Option<String>,
    /// Our tests fail until the files have this.
    pub tests_want: Option<String>,
    /// The server that tests can't reach, if it is another one than `example.com`.
    pub blocked: Option<String>,
    /// The settings name no tests.
    pub has_no_tests: bool,
    /// The lines about its tests that our own run writes, instead of a few names.
    pub test_lines: Option<Vec<String>>,
    /// What the setup of the folder comes to, if the settings name one.
    pub setup: Option<Result<Readied, Failure>>,
    /// The guide on the main branch.
    pub guide: Guide,
    /// The template of the main branch for pull requests.
    pub template: Option<String>,
    /// Everybody can read the repo.
    pub is_public: bool,
    /// GitHub doesn't say anything about the repo.
    pub hides_repo: bool,
    /// How each look at the repo ends, while the rest arrives.
    pub bad_repo: Option<PortError>,
    pub hides_places: bool,
    /// An agent that writes finds something else to change each time.
    pub agents_try_more: bool,
    /// Agents put their login into a file.
    pub agents_leak: bool,
    /// The login that agents of all works had.
    pub agents_login: Option<&'static str>,
    /// Nobody knows that login any more.
    pub hides_logins: bool,
    /// The settings don't know the repo any more.
    pub lacks_repo: bool,
    /// The first check hasn't ended yet.
    pub still_runs: bool,
    /// So many other checks have failed, each in a run of its own.
    pub others_fail: usize,
    /// GitHub doesn't say what time it is.
    pub has_no_time: bool,
    /// GitHub gives no answer about the repo.
    pub is_silent_about_repo: bool,
    /// Somebody else changes a description at the same moment as we do.
    pub has_busy_colleague: bool,
    /// People can change our part of a description.
    pub has_editors: bool,
    /// The titles of the pull requests that were merged last.
    pub titles: Vec<String>,
    pub title_check: Option<TitleCheck>,
    /// The user has sent the pull request to the team.
    pub is_sent: bool,
    /// What was said about the pull request.
    pub talk: Option<Talk>,
    pub people: Box<People>,
    /// What people have done since it was clean, for works whose facts are made up too.
    pub corrected: Corrected,
    /// The commits that GitHub lists. `None` if it doesn't.
    pub commits: Option<PrCommits>,
    /// Nobody can read or save what was said here about comments.
    pub hides_answers: bool,
    /// Why runs failed, by their ID. Nobody may read the others.
    pub failures: BTreeMap<u64, WhyFailed>,
    /// The whole logs of steps, by the ID of the job. Nobody may read the others.
    pub logs: BTreeMap<u64, Log>,
    /// How the next looks at a log end, the last one first.
    pub bad_logs: Vec<PortError>,
    /// How the next looks at one of these end, the last one first.
    pub bad_looks: Vec<PortError>,
    /// The failed check is a whole run, not one of its jobs.
    pub is_check_whole_run: bool,
    /// The check of another service.
    pub elsewhere: Option<Check>,
    /// The checks that a pull request shows, if they aren't those of the facts.
    pub checks: Option<Vec<Check>>,
    /// What stands in the file of the work, if it matters.
    pub code: Option<String>,
    /// How the app starts, if the settings name one.
    pub app: Option<AppPlan>,
    /// How long the setup and the start of the app take.
    pub app_takes: Duration,
    /// The files that somebody writes to while the app is tried.
    pub changed_in_app: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppPlan {
    Starts,
    /// It ends by itself.
    Ends,
    /// It runs, but it isn't ready.
    Hangs,
    /// Its setup fails.
    LacksSetup,
    /// The user has to hear of a secret first.
    HasSecret,
}

/// What a file of the user says that only the app may know.
pub const APP_WORD: &str = "Horse-battery-7";

#[derive(Clone, Debug, Default)]
pub struct People {
    /// The login that the works act for, if it isn't [`ME`].
    pub me: Option<String>,
    /// Who can't write to the repo, by their IDs. All others can.
    pub strangers: Vec<String>,
    /// Of whom GitHub doesn't tell that.
    pub unknown: Vec<String>,
    /// How the next questions about that end, the last one first.
    pub bad_rights: Vec<PortError>,
    /// Somebody writes this below the first comment just before the next look at them.
    pub late: Option<Remark>,
    /// The talk lacks its threads for now, although the pull request has them.
    pub hides_talk: bool,
}

type AtPlace = Box<dyn FnMut(&str) + Send>;

#[derive(Default)]
pub struct Truth {
    pub plan: Plan,
    pub folders: HashMap<String, Folder>,
    pub remote: BTreeMap<String, Commit>,
    pub prs: Vec<FakePr>,
    pub attempts: BTreeMap<u64, u32>,
    /// How often an app was to start.
    pub app_starts: usize,
    /// What each of these was to know.
    pub trials: Vec<TrialRequest>,
    /// On the disk, since the step puts the script for the app there.
    pub app_folders: Vec<TempDir>,
    /// How often a setup began.
    pub setups: usize,
    /// How often the user knew that a setup had undone something.
    pub told_of_lost: usize,
    /// What the last setup was told.
    pub known_secrets: Vec<String>,
    /// What this computer knows of the comments.
    pub answers: HashMap<RemarkId, OwnAnswer>,
    /// How often somebody has looked at the size of a tidy-up.
    pub judged_tidy_ups: usize,
    /// Each change of them that the works have made, in its order.
    pub answered: Vec<(RemarkId, Option<OwnAnswer>)>,
    /// The comments that the works have read, in their order.
    pub heard: Vec<(u64, PrId, Talk)>,
    /// How often somebody has logged in to GitHub. It happens during each look at a talk.
    pub logins: u64,
    /// The title that each run of the check for titles has seen.
    pub seen_titles: BTreeMap<u64, String>,
    /// What was read of GitHub because it is too long for the facts.
    pub looked: Vec<Subject>,
    /// Whose rights were asked for, by their IDs.
    pub rights: Vec<String>,
    /// What was sent to GitHub, in its order.
    pub deeds: Vec<String>,
    /// Our requests to Copilot: the pull request, the login and the time.
    pub requests: Vec<(PrId, String, Timestamp)>,
    /// How thoroughly Copilot was to read, for each request.
    pub efforts: Vec<Effort>,
    /// What each conversation has cost.
    pub prices: HashMap<Uuid, u64>,
    /// The user has a rebase under way in each folder.
    pub is_rebasing: bool,
    /// The user has a terminal open in each folder.
    pub has_visitor: bool,
    /// The steps that agents did.
    pub runs: Vec<(WorkId, String)>,
    /// The places that agents got and that nobody has given back.
    pub places: usize,
    /// Happens while an agent gets the folder with this name ready.
    pub at_place: Option<AtPlace>,
    /// How often old things were cleaned up.
    pub cleaned: usize,
    pub agents: usize,
    pub most_agents: usize,
    pub looks: usize,
    /// How often somebody looked for tests in the files of a commit.
    pub test_looks: usize,
    /// The files of a commit that somebody wanted to read together.
    pub asked_texts: Vec<Vec<String>>,
    /// How often somebody asked which commit came first.
    pub history_looks: usize,
    pub most_looks: usize,
    /// How often somebody asked for the commits of a pull request.
    pub commit_looks: usize,
}

pub struct World {
    truth: Mutex<Truth>,
    began: Instant,
    /// How much the clock went on alone, in seconds.
    slept: AtomicI64,
    /// How many points were passed, and at which one everything stands still.
    points: Mutex<(usize, Option<usize>)>,
    pub died: Notify,
    /// The data folder.
    pub data: TempDir,
}

/// Counts somebody as long as it lives, also if the engine dies meanwhile.
pub struct Counted<'a>(&'a World, fn(&mut Truth) -> &mut usize);

impl Drop for Counted<'_> {
    fn drop(&mut self) {
        *(self.1)(&mut self.0.truth()) -= 1;
    }
}

impl World {
    pub fn new(plan: Plan) -> Self {
        let truth = Truth {
            plan,
            attempts: BTreeMap::from([(7, 1)]),
            ..Truth::default()
        };
        Self {
            truth: Mutex::new(truth),
            began: Instant::now(),
            slept: AtomicI64::new(0),
            points: Mutex::new((0, None)),
            died: Notify::new(),
            data: tempfile::tempdir().expect("a folder"),
        }
    }

    pub fn truth(&self) -> MutexGuard<'_, Truth> {
        self.truth.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn time(&self) -> Timestamp {
        let passed = SignedDuration::try_from(self.began.elapsed()).expect("a short time");
        let slept = SignedDuration::from_secs(self.slept.load(Ordering::Relaxed));
        fixtures::at(1_000_000) + passed + slept
    }

    /// The clock goes on, but nothing else does, as while the computer sleeps.
    pub fn sleeps(&self, seconds: i64) {
        self.slept.fetch_add(seconds, Ordering::Relaxed);
    }

    pub fn count_agent(&self) -> Counted<'_> {
        let mut truth = self.truth();
        truth.agents += 1;
        truth.most_agents = truth.most_agents.max(truth.agents);
        Counted(self, |truth| &mut truth.agents)
    }

    pub fn count_look(&self) -> Counted<'_> {
        let mut truth = self.truth();
        truth.looks += 1;
        truth.most_looks = truth.most_looks.max(truth.looks);
        Counted(self, |truth| &mut truth.looks)
    }

    /// Lets the engine stand still for good at this point, as if it was killed.
    pub fn die_at(&self, point: Option<usize>) {
        self.points.lock().expect("points").1 = point;
    }

    pub fn points(&self) -> usize {
        self.points.lock().expect("points").0
    }

    /// A place where the engine can die.
    pub async fn point(&self) {
        let is_last = {
            let mut points = self.points.lock().expect("points");
            points.0 += 1;
            points.1 == Some(points.0)
        };
        if is_last {
            self.died.notify_one();
            std::future::pending::<()>().await;
        }
    }

    /// Uses a folder for a moment, and nobody else may do that then.
    pub async fn in_folder<T>(&self, work: &WorkPlace, act: impl FnOnce(&mut Truth) -> T) -> T {
        self.point().await;
        let user = self.enter(&work.branch);
        sleep(SHORT).await;
        let result = act(&mut self.truth());
        drop(user);
        self.point().await;
        result
    }

    pub fn enter(&self, branch: &str) -> InFolder<'_> {
        let mut truth = self.truth();
        let folder = truth.folders.entry(branch.into()).or_default();
        folder.users += 1;
        assert_eq!(folder.users, 1, "two of them are in the folder {branch}");
        InFolder(self, branch.into())
    }
}

/// Somebody who uses a folder.
pub struct InFolder<'a>(&'a World, String);

impl Drop for InFolder<'_> {
    fn drop(&mut self) {
        let mut truth = self.0.truth();
        let folder = truth.folders.get_mut(&self.1);
        folder.expect("a folder").users -= 1;
    }
}

impl Clock for World {
    fn now(&self) -> Timestamp {
        self.time()
    }
}
