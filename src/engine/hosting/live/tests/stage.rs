//! What the tests share: an engine with the stories of the demo, folders and logins that
//! do as they are told, and a note of all that was done.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use tempfile::TempDir;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::agent::live::{LiveAgents, LiveJob, LiveLogin, NotOpened, Opened};
use crate::agent::{AgentPlace, Logins};
use crate::ai::Program;
use crate::ai::local::{LocalError, LocalModel};
use crate::config::edit::{allow_agent, save_setup};
use crate::config::{Config, Prepare, RepoConfig};
use crate::domain::Reviewer;
use crate::domain::fixtures::key;
use crate::domain::repo_check::BranchRules;
use crate::domain::work::{HandOver, WorkPlace, WorkRequest};
use crate::domain::{
    AgentAnswer, AgentOffer, AgentRequest, AgentStart, Content, JiraAccount, OpenWork, Pr, PrId,
    Preparing, RepoRoot, Session, Sha, Snapshot, Subject, ToPush,
};
use crate::engine::Engine;
use crate::engine::hosting::folders::{
    AgreedSetup, LiveFolders, LiveStart, Look, NotOpen, NotPushed, NotReady, OpenFolder, Opening,
    PushStep, SayPushStep, tools_of,
};
use crate::engine::hosting::live::unguarded::Guard;
use crate::engine::hosting::live::{Live, NewSetup, SaveSetup, SaveYes, Yes};
use crate::engine::hosting::{AgentLogins, Host};
use crate::engine::works::tests::stage::outside;
use crate::engine::works::tests::world::{Plan, World};
use crate::engine::works::{Cut, Failure, Prepared, Readied};
use crate::git::Had;
use crate::ports::{
    AboutRepo, Ask, Fetched, GitHub, GitHubAsk, GitHubFetched, Jira, PortError, Ports, PrTexts,
    RankMove, Refusal, SprintMove, StatusMove, StoryMoved, Unplanned,
};
use crate::protocol::ActionOutcome;
use crate::pty::{self, Launch, Limits, Network};
use crate::store::{SavedSession, Store};
use crate::terminal::{Colors, Size};

// For the story that others are linked to.
use crate::domain::{Linked, StoryDetails, StoryKey};

/// Far more than anything here takes.
const PATIENCE: Duration = Duration::from_secs(60);
pub const SIZE: Size = Size {
    columns: 80,
    rows: 24,
};
pub const STORY: &str = "PAY-155";
pub const REPO: &str = "shop/billing-api";
/// Waits for a line, as an agent that waits for the user.
pub const WAITS: &str = "read -r line";

/// What the folders and the logins do, and what was asked of them.
pub struct Fake {
    pub folder: PathBuf,
    pub now: Mutex<Now>,
    did: Mutex<Vec<String>>,
    /// What the user has agreed to, the last time.
    pub agreed: Mutex<Option<AgreedSetup>>,
    jobs: Mutex<Vec<LiveJob>>,
    /// The repos whose files GitHub was asked for.
    pub asked: Mutex<Vec<String>>,
    /// How often somebody looked which programs are installed.
    pub program_looks: AtomicUsize,
    /// The branches whose rules it was asked for.
    pub asked_rules: Mutex<Vec<String>>,
    /// The repos about which it was asked whether everybody can see them.
    pub asked_about: Mutex<Vec<String>>,
    /// Lets one work that is being put away go on, if it has to wait.
    pub go_on: Notify,
    /// The login isn't good any more.
    pub bad_login: Notify,
}

pub struct Now {
    pub script: String,
    /// The branch of the folder that an agent had before.
    pub before: Result<Option<String>, Failure>,
    pub who_commits: Result<String, Failure>,
    pub since_main: Result<Option<String>, Failure>,
    pub notes: Vec<String>,
    pub opens: Result<(), NotOpen>,
    /// What the agent gets there: servers with packages, and folders with programs.
    pub servers: Vec<String>,
    pub tools: Vec<PathBuf>,
    /// What comes of the setup. It takes as long as the engine lets it if there is nothing.
    pub prepared: Option<Result<Prepared, Failure>>,
    /// Which changes are gone, until the user has been told.
    pub lost: Option<String>,
    pub about_files: Vec<String>,
    pub not_ready: Option<NotReady>,
    pub had: Result<Had, Failure>,
    pub login_opens: Result<(), NotOpened>,
    pub looks: Result<Look, Failure>,
    /// What isn't saved while an agent works.
    pub open_work: Result<OpenWork, Failure>,
    pub open_work_hangs: bool,
    pub takes_over: Result<Option<String>, Failure>,
    /// What a push would send.
    pub to_push: Result<ToPush, Failure>,
    /// It never ends if there is nothing, as if the engine ends while GitHub gets the commits.
    pub pushes: Option<Result<(), NotPushed>>,
    /// Whether GitHub has what a push sent whose answer is missing.
    pub has_got: Result<bool, Failure>,
    pub about_login: Option<String>,
    /// What Ollama says about them. It never answers about others.
    pub models: HashMap<String, Result<LocalModel, LocalError>>,
    /// What GitHub says about the root of a repo. Without it, it never answers.
    pub root: Option<Result<RepoRoot, PortError>>,
    /// The same about the rules of its main branch.
    pub rules: Result<BranchRules, PortError>,
    pub lacks_login: Option<Program>,
    /// Nobody can say it if there is nothing.
    pub installed: Option<Vec<Program>>,
    pub is_slow: bool,
    /// The same for the making of the folder.
    pub opens_slowly: bool,
    pub program: PathBuf,
    /// The settings can't be written, or the engine ends right after it.
    pub save_fails: Option<SaveFails>,
    /// A story of another project that each story is linked to, with its title.
    pub link: Option<(&'static str, &'static str)>,
    /// Is done while the login is opened, or before a yes is written into the settings.
    pub meanwhile: Option<Box<dyn FnOnce() + Send>>,
}

impl Now {
    /// The script that plays the agent.
    fn launch(&self, folder: &Path) -> Launch {
        Launch {
            program: self.program.clone(),
            args: vec!["-c".into(), self.script.clone().into()],
            folder: folder.into(),
            env: vec![("PATH".into(), "/usr/bin:/bin".into())],
            more: Vec::new(),
            size: pty::Size {
                rows: 1,
                columns: 1,
            },
            limits: Limits::CleanUpOnly {
                in_work_folder: false,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveFails {
    Before,
    After,
}

pub fn commit() -> Sha {
    Sha("1".repeat(40))
}

pub fn failure(why: &str) -> Failure {
    Failure {
        why: why.into(),
        again: false,
    }
}

impl Fake {
    fn new(folder: PathBuf) -> Self {
        let now = Now {
            script: WAITS.into(),
            before: Ok(None),
            who_commits: Ok("<alex@example.com>".into()),
            since_main: Ok(None),
            notes: Vec::new(),
            opens: Ok(()),
            servers: Vec::new(),
            tools: Vec::new(),
            prepared: Some(Ok(Prepared::Nothing)),
            lost: None,
            about_files: Vec::new(),
            not_ready: None,
            had: Ok(Had::All),
            login_opens: Ok(()),
            looks: Ok(Look {
                commit: Some(commit()),
                remarks: Vec::new(),
            }),
            open_work: Ok(OpenWork::default()),
            open_work_hangs: false,
            takes_over: Ok(None),
            to_push: Err(failure("Nobody has said")),
            pushes: Some(Ok(())),
            has_got: Ok(false),
            about_login: None,
            models: HashMap::new(),
            root: Some(Ok(RepoRoot::default())),
            rules: Err(PortError::Refused("Nobody has asked for them.".into())),
            lacks_login: None,
            installed: Some(vec![Program::Claude, Program::OpenCode]),
            is_slow: false,
            opens_slowly: false,
            program: "/bin/sh".into(),
            save_fails: None,
            link: None,
            meanwhile: None,
        };
        Self {
            folder,
            now: Mutex::new(now),
            did: Mutex::default(),
            agreed: Mutex::default(),
            jobs: Mutex::default(),
            asked: Mutex::default(),
            asked_rules: Mutex::default(),
            asked_about: Mutex::default(),
            program_looks: AtomicUsize::default(),
            go_on: Notify::new(),
            bad_login: Notify::new(),
        }
    }

    pub fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().expect("no panic")
    }

    fn note(&self, what: impl Into<String>) {
        self.did.lock().expect("no panic").push(what.into());
    }

    /// Without the looks, which come again and again.
    pub fn did(&self) -> Vec<String> {
        let did = self.did.lock().expect("no panic");
        did.iter().filter(|what| *what != "look").cloned().collect()
    }

    pub fn looks(&self) -> usize {
        let did = self.did.lock().expect("no panic");
        did.iter().filter(|what| *what == "look").count()
    }

    /// The only agent that was prepared since the last call.
    pub fn job(&self) -> LiveJob {
        let mut jobs = self.jobs.lock().expect("no panic");
        assert_eq!(jobs.len(), 1);
        jobs.remove(0)
    }

    pub fn has_job(&self) -> bool {
        !self.jobs.lock().expect("no panic").is_empty()
    }
}

fn on(work: &WorkPlace) -> String {
    format!("{} {}", work.repo, work.branch)
}

#[async_trait]
impl LiveFolders for Fake {
    async fn branch_at(&self, repo: &str, path: &Path) -> Result<Option<String>, Failure> {
        self.note(format!("branch of {repo}"));
        assert_eq!(path, self.folder);
        self.now().before.clone()
    }

    async fn who_commits(&self, repo: &str, branch: &str) -> Result<String, Failure> {
        let now = self.now();
        let who = now.who_commits.clone();
        who.map(|address| format!("{repo} {branch} {address}"))
    }

    async fn since_main(&self, _: &str, _: &str) -> Result<Option<String>, Failure> {
        self.now().since_main.clone()
    }

    async fn open(&self, work: &WorkPlace, start: &LiveStart) -> Result<Opening, NotOpen> {
        let how = match start {
            LiveStart::New { fresh: None } => String::new(),
            LiveStart::New { fresh: Some(why) } => format!(" afresh: {why}"),
            LiveStart::GoesOn => " again".into(),
        };
        self.note(format!("open {}{how}", on(work)));
        let is_slow = self.now().opens_slowly;
        if is_slow {
            self.go_on.notified().await;
        }
        let now = self.now();
        now.opens.clone()?;
        Ok(Opening {
            place: AgentPlace {
                folder: self.folder.clone(),
                git: "/git".into(),
                covered: Vec::new(),
                reads: Vec::new(),
                tools: now.tools.clone(),
                temp: "/temp".into(),
                variables: Vec::new(),
                most_memory: None,
                is_copy: false,
                network: Network {
                    hosts: now.servers.clone(),
                    ..Network::default()
                },
            },
            commit: commit(),
            notes: now.notes.clone(),
        })
    }

    async fn open_unguarded(&self, work: &WorkPlace) -> Result<OpenFolder, Failure> {
        self.note(format!("open {} without a sandbox", on(work)));
        let now = self.now();
        match now.opens.clone() {
            Err(NotOpen::Failed(failure)) => return Err(failure),
            opens => opens.expect("no question about a Git folder"),
        }
        Ok(OpenFolder {
            folder: self.folder.clone(),
            temp: "/temp".into(),
            notes: now.notes.clone(),
        })
    }

    async fn prepare(
        &self,
        work: &WorkPlace,
        agreed: &AgreedSetup,
        stop: CancellationToken,
    ) -> Result<Readied, NotReady> {
        *self.agreed.lock().expect("no panic") = Some(agreed.clone());
        let prepared = self.now().prepared.clone();
        if prepared != Some(Ok(Prepared::Nothing)) {
            self.note(format!("prepare {}", on(work)));
        }
        if let Some(not_ready) = self.now().not_ready.clone() {
            return Err(not_ready);
        }
        let how = if let Some(prepared) = prepared {
            prepared.map(Cut::Done)
        } else {
            stop.cancelled().await;
            Ok(Cut::Stopped)
        };
        let now = self.now();
        Ok(Readied {
            how,
            lost: now.lost.clone(),
            notes: now.about_files.clone(),
            new_secrets: Vec::new(),
        })
    }

    async fn had(&self, _: &WorkPlace, _: &Prepare) -> Result<Had, Failure> {
        self.now().had.clone()
    }

    async fn told_of_lost(&self, _: &WorkPlace) -> Result<(), Failure> {
        self.note("told");
        self.now().lost = None;
        Ok(())
    }

    async fn tools(&self, repo: &RepoConfig) -> Result<Vec<PathBuf>, Failure> {
        tools_of(repo, None).await
    }

    async fn look(&self, _: &WorkPlace) -> Result<Look, Failure> {
        self.note("look");
        self.now().looks.clone()
    }

    async fn open_work(&self, work: &WorkPlace) -> Result<OpenWork, Failure> {
        self.note(format!("open work {}", on(work)));
        let hangs = self.now().open_work_hangs;
        if hangs {
            std::future::pending::<()>().await;
        }
        self.now().open_work.clone()
    }

    async fn take_over(&self, work: &WorkPlace) -> Result<Option<String>, Failure> {
        let is_slow = self.now().is_slow;
        if is_slow {
            self.go_on.notified().await;
        }
        self.note(format!("take over {}", on(work)));
        self.now().takes_over.clone()
    }

    async fn to_push(
        &self,
        work: &WorkPlace,
        unclear: &[Sha],
        say: SayPushStep,
    ) -> Result<ToPush, Failure> {
        self.note(format!("look at push {}{}", on(work), after(unclear)));
        say(PushStep::Fetches);
        let is_slow = self.now().is_slow;
        if is_slow {
            self.go_on.notified().await;
        }
        self.now().to_push.clone()
    }

    async fn push_seen(
        &self,
        work: &WorkPlace,
        commit: &Sha,
        unclear: &[Sha],
    ) -> Result<(), NotPushed> {
        self.note(format!("push {} {}{}", on(work), commit.0, after(unclear)));
        let pushed = self.now().pushes.clone();
        match pushed {
            Some(pushed) => pushed,
            None => std::future::pending().await,
        }
    }

    async fn has_got(&self, work: &WorkPlace, commit: &Sha) -> Result<bool, Failure> {
        self.note(format!("has got {} {}", on(work), commit.0));
        self.now().has_got.clone()
    }

    async fn leave(&self, place: &AgentPlace) {
        assert_eq!(place.temp, Path::new("/temp"));
        self.note("leave");
    }

    async fn leave_unguarded(&self, place: &OpenFolder) {
        assert_eq!(place.temp, Path::new("/temp"));
        self.note("leave");
    }
}

/// The pushes whose answers were lost.
fn after(unclear: &[Sha]) -> String {
    unclear
        .iter()
        .map(|commit| format!(" after {}", commit.0))
        .collect()
}

#[async_trait]
impl LiveAgents for Arc<Fake> {
    async fn open(&self, place: &AgentPlace, job: LiveJob) -> Result<Opened, NotOpened> {
        self.note("login");
        self.jobs.lock().expect("no panic").push(job);
        let mut now = self.now();
        if let Some(meanwhile) = now.meanwhile.take() {
            meanwhile();
        }
        now.login_opens.clone()?;
        Ok(Opened {
            launch: now.launch(&place.folder),
            login: Box::new(FakeLogin(self.clone())),
        })
    }

    async fn open_unguarded(
        &self,
        folder: &Path,
        temp: &Path,
        job: &LiveJob,
    ) -> Result<Launch, String> {
        assert_eq!(temp, Path::new("/temp"));
        self.note(format!("start {}", job.choice.program.name()));
        let mut now = self.now();
        if let Some(meanwhile) = now.meanwhile.take() {
            meanwhile();
        }
        Ok(now.launch(folder))
    }

    async fn look_for_model(&self, name: &str) -> Result<LocalModel, LocalError> {
        let found = self.now().models.get(name).cloned();
        match found {
            Some(found) => found,
            None => std::future::pending().await,
        }
    }

    fn needs(&self, program: Program, _: Option<&str>) -> Option<String> {
        let lacks = self.now().lacks_login == Some(program);
        lacks.then(|| format!("{} needs a key.", program.name()))
    }

    fn installed(&self) -> Vec<Program> {
        self.program_looks.fetch_add(1, Ordering::Relaxed);
        let installed = self.now().installed.clone();
        installed.unwrap_or_else(|| {
            // Far longer than anybody waits for it.
            std::thread::sleep(Duration::from_secs(10));
            Vec::new()
        })
    }
}

struct FakeLogin(Arc<Fake>);

#[async_trait]
impl LiveLogin for FakeLogin {
    async fn watch(&mut self, over: &CancellationToken) -> Option<String> {
        let bad = over.run_until_cancelled(self.0.bad_login.notified()).await;
        bad.map(|()| "The login belongs to somebody else.".into())
    }

    async fn finish(self: Box<Self>) -> Option<String> {
        self.0.note("login back");
        self.0.now().about_login.clone()
    }
}

struct NoLogins;

#[async_trait]
impl AgentLogins for NoLogins {
    async fn settle(&self) -> Logins {
        Logins {
            about: None,
            is_open: true,
        }
    }
}

pub fn of_repo(rest: &str) -> String {
    format!("[[repos]]\npath = \"~/billing\"\ngithub = \"{REPO}\"\nagents = [\"claude\"]\n{rest}")
}

/// The demo, which has no files, and what the test says about those of a repo.
struct WithFiles {
    demo: Arc<dyn GitHub>,
    fake: Arc<Fake>,
}

#[async_trait]
impl GitHub for WithFiles {
    async fn fetch(&self, ask: &GitHubAsk) -> Result<GitHubFetched, PortError> {
        self.demo.fetch(ask).await
    }

    async fn pr(&self, id: &PrId) -> Result<Option<Pr>, PortError> {
        self.demo.pr(id).await
    }

    async fn look(&self, at: &Subject) -> Result<Content, PortError> {
        self.demo.look(at).await
    }

    async fn pr_texts(&self, pr: &PrId) -> Result<PrTexts, PortError> {
        self.demo.pr_texts(pr).await
    }

    async fn about_repo(&self, repo: &str) -> Result<AboutRepo, PortError> {
        let asked = &self.fake.asked_about;
        asked.lock().expect("no panic").push(repo.into());
        self.demo.about_repo(repo).await
    }

    async fn repo_root(&self, repo: &str) -> Result<RepoRoot, PortError> {
        self.fake.asked.lock().expect("no panic").push(repo.into());
        let root = self.fake.now().root.clone();
        match root {
            Some(root) => root,
            None => std::future::pending().await,
        }
    }

    async fn branch_rules(&self, _: &str, branch: &str) -> Result<BranchRules, PortError> {
        let asked = &self.fake.asked_rules;
        asked.lock().expect("no panic").push(branch.into());
        let rules = self.fake.now().rules.clone();
        rules.map(|rules| BranchRules {
            branch: branch.into(),
            ..rules
        })
    }
}

/// The demo, whose stories are all of one project, and a link of the test.
struct WithLink {
    demo: Arc<dyn Jira>,
    fake: Arc<Fake>,
}

#[async_trait]
impl Jira for WithLink {
    async fn fetch(&self, ask: &Ask) -> Result<Fetched, PortError> {
        self.demo.fetch(ask).await
    }

    async fn details(&self, key: &StoryKey, known: Option<u64>) -> Result<StoryDetails, PortError> {
        let mut story = self.demo.details(key, known).await?;
        story
            .links
            .extend(self.fake.now().link.map(|(key, title)| Linked {
                relation: "blocks".into(),
                key: StoryKey(key.into()),
                title: title.into(),
                status: "Done".into(),
            }));
        Ok(story)
    }

    async fn move_story(&self, change: &StatusMove) -> Result<StoryMoved, PortError> {
        self.demo.move_story(change).await
    }

    async fn rank(&self, change: &RankMove) -> Result<(), PortError> {
        self.demo.rank(change).await
    }

    async fn set_sprint(&self, change: &SprintMove) -> Result<Vec<Refusal>, Unplanned> {
        self.demo.set_sprint(change).await
    }
}

/// An engine with agents in terminals. Works by themselves are made up too.
pub struct Stage {
    pub engine: Engine,
    pub fake: Arc<Fake>,
    pub settings: Arc<Mutex<String>>,
    works: Option<JoinHandle<()>>,
    world: Arc<World>,
    pub dir: TempDir,
}

impl Stage {
    pub async fn new() -> Self {
        let stage = Self::without_agents().await;
        stage.begin();
        stage
    }

    /// Nobody has set up what agents need, as in the demo.
    pub async fn without_agents() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        for name in ["billing", "api", "folder"] {
            std::fs::create_dir(dir.path().join(name)).expect("folder");
        }
        let folder = dir.path().canonicalize().expect("a path").join("folder");
        let mut plan = Plan {
            is_endless: true,
            ..Plan::default()
        };
        plan.people.me = Some("github-alex".into());
        let fake = Arc::new(Fake::new(folder));
        let stage = Self {
            engine: engine(&dir, &fake),
            fake,
            settings: Arc::new(Mutex::new(of_repo(""))),
            works: None,
            world: Arc::new(World::new(plan)),
            dir,
        };
        stage.engine.sync().await;
        stage
    }

    fn begin(&self) {
        let live = self.live();
        self.begin_with_live(live);
    }

    pub fn live(&self) -> Live {
        let agents = Arc::new(self.fake.clone());
        let mut live = Live::new(self.fake.clone(), agents, self.dir.path());
        live.pause = Duration::from_millis(10);
        // Whatever this computer has: the folders and the logins are made up.
        live.guard = Guard::Sandbox;
        live
    }

    /// Where our sandbox doesn't work.
    pub async fn unguarded() -> Self {
        let stage = Self::without_agents().await;
        stage.begin_unguarded();
        stage
    }

    pub fn begin_unguarded(&self) {
        let live = self.live();
        self.begin_with_live(Live {
            guard: Guard::User,
            ..live
        });
    }

    pub fn begin_with_live(&self, live: Live) {
        self.engine.set_host(self.host().with_live(live));
    }

    pub fn host(&self) -> Host {
        let (settings, home) = (self.settings.clone(), self.dir.path().to_path_buf());
        let read = move |_| {
            let text = settings.lock().expect("no panic").clone();
            let config = Config::parse(&text, Some(&home));
            config.map_err(|problems| problems[0].to_string())
        };
        let outside = outside(&self.world, Arc::new(self.engine.book()));
        let host = Host::new(outside, Arc::new(NoLogins), Arc::new(read));
        host.saving_setups(self.saver())
            .saving_yes(self.yes_saver())
    }

    /// The same for a yes to an agent.
    fn yes_saver(&self) -> SaveYes {
        let (settings, home) = (self.settings.clone(), self.dir.path().to_path_buf());
        let fake = self.fake.clone();
        Arc::new(move |yes: &Yes, is_still: &dyn Fn(&Config) -> bool| {
            let meanwhile = fake.now().meanwhile.take();
            if let Some(meanwhile) = meanwhile {
                meanwhile();
            }
            let fails = fake.now().save_fails;
            if fails == Some(SaveFails::Before) {
                return Err("The disk is full.\nWrite it yourself.\u{202e}".into());
            }
            let mut text = settings.lock().expect("no panic");
            let file = home.join("config.toml");
            std::fs::write(&file, &*text).expect("write");
            let folders = yes.folders_from(Some(&home));
            let allowed = allow_agent(&file, Some(&home), &folders, &yes.agent, is_still);
            *text = std::fs::read_to_string(&file).expect("read");
            if fails == Some(SaveFails::After) {
                // Somebody makes a mistake in them right after it.
                text.push_str("wrong");
            }
            allowed.map_err(|error| error.to_string())
        })
    }

    /// Changes the settings as the real one does.
    fn saver(&self) -> SaveSetup {
        let (settings, home) = (self.settings.clone(), self.dir.path().to_path_buf());
        let fake = self.fake.clone();
        Arc::new(move |new: &NewSetup| {
            let fails = fake.now().save_fails;
            if fails == Some(SaveFails::Before) {
                return Err("The disk is full.".into());
            }
            let mut text = settings.lock().expect("no panic");
            let file = home.join("config.toml");
            std::fs::write(&file, &*text).expect("write");
            let seen = new.instead_of.as_deref();
            let saved = save_setup(&file, Some(&home), &new.folder, seen, &new.command);
            *text = std::fs::read_to_string(&file).expect("read");
            if fails == Some(SaveFails::After) {
                return Err("Nobody knows.".into());
            }
            saved.map_err(|error| error.to_string())
        })
    }

    /// The settings and the folders give an agent all that they can. Returns the lines that
    /// do it.
    pub fn give_all(&self) -> [&'static str; 3] {
        let lines = [
            "continue_after_limit = true\n",
            "package_servers = [\"registry.npmjs.org\"]\n",
            "tools = [\"~/tools\"]\n",
        ];
        let [on_top, of_the_repo @ ..] = lines;
        *self.settings.lock().expect("no panic") =
            format!("{on_top}{}", of_repo(&of_the_repo.concat()));
        let tools = self.dir.path().join("tools");
        std::fs::create_dir(&tools).expect("folder");
        let mut now = self.fake.now();
        now.servers = vec!["registry.npmjs.org".into()];
        now.tools = vec![tools.canonicalize().expect("it is there")];
        lines
    }

    /// The user takes this out of the settings while an agent starts.
    pub fn take_out_meanwhile(&self, line: &'static str) {
        let settings = self.settings.clone();
        self.fake.now().meanwhile = Some(Box::new(move || {
            let mut settings = settings.lock().expect("no panic");
            assert!(settings.contains(line));
            *settings = settings.replace(line, "");
        }));
    }

    /// From now on, the engine does what it does by itself.
    pub async fn run(&mut self) {
        let engine = self.engine.clone();
        self.works = Some(tokio::spawn(async move { engine.run_works().await }));
        self.until(|now| now.works.is_some()).await;
    }

    /// Ends the sessions and waits for what follows, as a stop of the engine does it.
    pub async fn stop(&self) {
        self.engine.end_sessions(PATIENCE).await;
        self.engine.close_works().await;
        self.engine.give_up_running();
        self.engine.saved().await;
    }

    /// The next engine is there, on the same database.
    pub async fn next_engine(&mut self) {
        self.next_without_agents().await;
        self.begin();
    }

    pub async fn next_without_agents(&mut self) {
        if let Some(works) = self.works.take() {
            works.abort();
        }
        self.engine = engine(&self.dir, &self.fake);
        self.engine.sync().await;
    }

    /// As the last engine left them, which is closed.
    pub fn save(&self, sessions: &[SavedSession]) {
        let mut store = open_store(&self.dir);
        store.save_sessions(sessions).expect("save");
    }

    pub fn account(&self) -> Option<JiraAccount> {
        self.snapshot().account.clone()
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.engine.subscribe().borrow().clone()
    }

    pub async fn ask(&self, request: AgentRequest) -> AgentAnswer {
        let screen = (SIZE, Colors::default());
        self.engine.agent(self.account(), request, screen).await
    }

    pub async fn look(&self) -> AgentOffer {
        match self.ask(AgentRequest::Look(key(STORY))).await {
            AgentAnswer::Offer(offer) => *offer,
            other => panic!("{other:?}"),
        }
    }

    /// As the user agrees to it, without a change.
    pub async fn seen(&self) -> AgentStart {
        yes_to(&self.look().await)
    }

    pub fn handing_over(&self, branch: &str) -> HandOver {
        HandOver {
            story: key(STORY),
            account: self.account(),
            me: Some("github-alex".into()),
            repo: REPO.into(),
            agent: Some("claude".into()),
            model: None,
            branch: branch.into(),
            reviewer: Reviewer {
                id: "claude".into(),
                name: "Claude Code".into(),
                model: None,
            },
            words: None,
            asks_copilot: false,
            plans_checks: true,
            only_here: false,
            prepare: Preparing::default(),
            setup: None,
        }
    }

    pub async fn hand_over(&self, branch: &str) -> ActionOutcome {
        let request = WorkRequest::Start(Box::new(self.handing_over(branch)));
        self.engine.work(request).await
    }

    pub async fn begin_with(&self, start: AgentStart) -> AgentAnswer {
        self.ask(AgentRequest::Start(Box::new(start))).await
    }

    pub async fn start(&self) -> Uuid {
        match self.begin_with(self.seen().await).await {
            AgentAnswer::Started(session) => session,
            other => panic!("{other:?}"),
        }
    }

    pub async fn until(&self, fits: impl Fn(&Snapshot) -> bool) -> Arc<Snapshot> {
        let mut updates = self.engine.subscribe();
        let found = timeout(PATIENCE, updates.wait_for(|now| fits(now))).await;
        let Ok(found) = found else {
            panic!("it stays: {:?}", self.snapshot().sessions);
        };
        found.expect("an engine").clone()
    }

    pub async fn until_session(&self, id: Uuid, fits: impl Fn(&Session) -> bool) -> Session {
        let is_it = |x: &&Session| x.id == id && fits(x);
        let now = self
            .until(|now| now.sessions.iter().any(|x| is_it(&x)))
            .await;
        let found = now.sessions.iter().find(is_it);
        found.expect("just seen").clone()
    }

    /// Its last note says where the files are.
    pub async fn until_put_away(&self, id: Uuid) -> Session {
        self.until_session(id, |x| {
            let last = x.notes.last();
            last.is_some_and(|note| note.starts_with("Its files are in "))
        })
        .await
    }

    pub fn files_are_there(&self) -> String {
        format!("Its files are in {}.", self.fake.folder.display())
    }
}

/// Without a word of their own.
pub fn yes_to(offer: &AgentOffer) -> AgentStart {
    let repo = &offer.repos[0];
    let agent = &repo.agents[0];
    AgentStart {
        story: offer.story.clone(),
        repo: repo.name.clone(),
        agent: agent.id.clone(),
        model: agent.model.clone(),
        branch: repo.branch.clone().expect("a branch"),
        instructions: offer.instructions.clone(),
        task: offer.task.clone(),
        prepare: repo.prepare.clone(),
        setup: None,
        fresh: None,
        without_sandbox: None,
    }
}

fn engine(dir: &TempDir, fake: &Arc<Fake>) -> Engine {
    let demo = crate::demo::ports(Timestamp::now());
    let github = WithFiles {
        demo: demo.github.clone(),
        fake: fake.clone(),
    };
    let jira = WithLink {
        demo: demo.jira.clone(),
        fake: fake.clone(),
    };
    let ports = Ports {
        jira: Arc::new(jira),
        github: Arc::new(github),
        ..demo
    };
    // Only there may a script play an agent.
    Engine::new(ports, open_store(dir), true)
}

pub fn open_store(dir: &TempDir) -> Store {
    Store::open(&dir.path().join("data.db")).expect("store")
}
