//! What the user sees and decides before an agent starts for a story: in a terminal with
//! them, or by itself.

use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::weakened::WeakChange;
use super::work::{SeenTests, WeakId};
use super::{SetupAnswer, SetupIdea, Sha, StoryKey};

/// How to start an agent for a story. Nothing is sent to an agent by looking.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentOffer {
    pub story: StoryKey,
    pub title: String,
    /// Those for the project of the story come first.
    pub repos: Vec<AgentRepo>,
    /// The first words, which the user can change.
    pub instructions: String,
    /// All that the agent gets after them: our rules, and the story from Jira.
    pub task: String,
    /// `None` if no story can be handed over to an agent that works by itself.
    pub by_itself: Option<ByItself>,
    /// About the models of these agents that should run on this computer.
    pub local: Vec<LocalNote>,
    /// What these agents can't do, and what they still need, those that review too.
    pub notes: Vec<AgentNote>,
    /// The repos in which no agent may work yet, but could after a yes of the user.
    pub to_allow: Vec<RepoToAllow>,
}

/// What the user should know about an agent before they start it, because others can do more.
/// It only informs, so nothing is refused because of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentNote {
    /// As in [`AgentKind::id`].
    pub agent: String,
    /// As in the settings.
    pub model: Option<String>,
    /// Who runs the model and so gets the code, in words for the user. `None` if it should run
    /// on this computer.
    pub receiver: Option<String>,
    pub price: Price,
    /// Whether its conversation in a terminal can go on after it has ended.
    pub goes_on: bool,
    /// What the user has to get first, as a sentence, if it isn't there yet.
    pub needs: Option<String>,
}

/// Whether an agent says what it costs. Without that, no limit in money can stop it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Price {
    Told,
    /// Only if its program knows the price of the model.
    TellsSome,
    Untold,
}

/// What the user should know about a model that the settings name as one on this computer.
/// It only counts for the moment, so nothing is refused because of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalNote {
    /// As in [`AgentKind::id`].
    pub agent: String,
    /// As in the settings.
    pub model: String,
    /// Whether it really runs here. If nobody knows, it doesn't.
    pub is_here: bool,
    /// Whether Ollama says that it runs in another place, as the warning tells. No agent can
    /// start with it then.
    pub is_elsewhere: bool,
    /// Why it isn't good enough for an agent, or can't work at all.
    pub warning: Option<String>,
    /// What helps, if the warning doesn't say it. Several models can have the same.
    pub advice: Option<String>,
}

/// How far an agent goes with a story by itself before it asks the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByItself {
    pub hours: u32,
    pub dollars: u32,
    /// Only counts if an agent doesn't tell its price.
    pub million_tokens: u32,
}

/// Whether the settings of a repo have agents agree before the build on how to check each
/// criterion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepoChecks {
    Planned,
    LeftOut,
}

/// A repo of the settings in which the agent could work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRepo {
    /// With its owner, such as `shop/pay`. If the folder is missing and the settings don't name
    /// the repo, it is that folder, such as `~/pay`.
    pub name: String,
    /// The branch for the story, or why there can't be one.
    pub branch: Result<String, String>,
    /// The name and address that the commits will carry, or why nobody knows them. It isn't
    /// cleaned.
    pub commits_as: Result<String, String>,
    /// What becomes of a branch from earlier if the main branch has moved on since, or that
    /// nobody can tell whether it has.
    pub since_main: Option<String>,
    /// Those that the settings allow there, and the form begins with the first one. It can be
    /// none.
    pub agents: Vec<AgentKind>,
    /// Why the first one isn't the one that the settings name for the work, if they name one.
    pub passed_over: Option<String>,
    /// Why the form begins with this repo, if the settings and the title of the story don't
    /// name the same one.
    pub why_first: Option<String>,
    /// Whether the settings name a command for its tests, or nobody can say that.
    pub has_tests: bool,
    /// Whether they let Copilot review what an agent builds by itself. That can cost money.
    pub asks_copilot: bool,
    /// The user can choose otherwise for one story.
    pub checks: RepoChecks,
    pub prepare: Preparing,
    /// Whether the settings name servers that a setup may load packages from.
    pub has_servers: bool,
    /// What the settings open to others besides this agent, if they do.
    pub opened: Option<String>,
    /// The setup that the repo suggests, if the user should say something to it.
    pub idea: Option<SetupIdea>,
}

/// Whether whoever has `seen` this knows what is open `now`. If nothing is, nobody has to.
pub fn tells_opened(seen: Option<&str>, now: Option<&str>) -> bool {
    now.is_none() || seen == now
}

/// What happens in the work folder before an agent starts there, as the settings have it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preparing {
    /// A command. It runs unless it has worked there before.
    pub setup: Option<String>,
    /// How long that may take.
    pub minutes: u32,
    /// Files that Git ignores, from the user's own folder.
    pub files: Vec<CopiedFile>,
    /// If the agent works by itself, the second one tries the app in the end. Then it can read
    /// the files too.
    pub tries_app: bool,
}

impl Preparing {
    /// Whether whoever has seen this knows all that would happen `now`. A file that may have
    /// held a secret can be harmless by then, but not the other way round.
    pub fn tells(&self, now: &Self) -> bool {
        let knows = |(seen, now): (&CopiedFile, &CopiedFile)| {
            seen.path == now.path && (seen.may_be_secret || !now.may_be_secret)
        };
        self.setup == now.setup
            && (self.setup.is_none() || self.minutes == now.minutes)
            && self.files.len() == now.files.len()
            && self.files.iter().zip(&now.files).all(knows)
            && (self.tries_app || !now.tries_app)
    }

    /// What will happen once the settings have what the user said yes to. `None` if they have
    /// another setup by now than the user saw.
    pub fn after(self, answer: Option<&SetupAnswer>) -> Option<Self> {
        let Some(SetupAnswer::Use { setup, instead_of }) = answer else {
            return Some(self);
        };
        // It can be there already, from a start that failed later.
        let is_there = self.setup.as_ref() == Some(&setup.command);
        (is_there || self.setup == *instead_of).then(|| Self {
            setup: Some(setup.command.clone()),
            ..self
        })
    }
}

/// The agent can read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopiedFile {
    /// As in the settings.
    pub path: String,
    /// It looks like that, or nobody could look.
    pub may_be_secret: bool,
}

/// An AI program that the settings name for a repo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentKind {
    /// As in the settings, such as `claude`.
    pub id: String,
    /// For the user, such as `Claude Code`.
    pub name: String,
    /// Without one, the program uses its own default.
    pub model: Option<String>,
    /// Why it can't start there in a terminal.
    pub why_not: Option<String>,
    /// How it works there by itself, or why it can't.
    pub by_itself: Result<Alone, String>,
}

/// How an agent builds a story by itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alone {
    /// If the settings name one.
    pub model: Option<String>,
    pub reviewer: Reviewer,
}

/// The agent that reviews what one by itself has built. It sees the code too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reviewer {
    /// As in the settings. It can be the same program.
    pub id: String,
    /// For the user.
    pub name: String,
    pub model: Option<String>,
}

/// The name of an agent with the provider of its model, such as `OpenCode (openrouter)`. The same
/// program can send all that it reads to one or to another.
pub fn with_provider(name: &str, model: Option<&str>) -> String {
    match model.and_then(|model| model.split_once('/')) {
        Some((provider, _)) => format!("{name} ({provider})"),
        None => name.into(),
    }
}

/// What the user has agreed to. If anything of it isn't so any more, nothing starts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentStart {
    pub story: StoryKey,
    pub repo: String,
    pub agent: String,
    pub model: Option<String>,
    pub branch: String,
    pub instructions: String,
    /// As in the [`AgentOffer`] that they saw.
    pub task: String,
    /// With the setup that they say yes to.
    pub prepare: Preparing,
    /// What they say to a setup that the repo suggests.
    pub setup: Option<SetupAnswer>,
    /// As in the [`AgentRepo`] that they saw.
    pub opened: Option<String>,
    /// The agent gets a fresh Git folder if this is still why it needs one, as in
    /// [`AgentAnswer::NeedsFresh`].
    pub fresh: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentRequest {
    Look(StoryKey),
    Start(Box<AgentStart>),
    /// Goes on with the conversation of this ended session, in a new one. It is about no
    /// story of the board, so it doesn't matter whose board the user sees by now.
    Resume(Uuid),
    /// The same after [`AgentAnswer::SetsUp`], once the user knows how long that can take.
    ResumeAfterSetup {
        session: Uuid,
        minutes: u32,
    },
    /// Asks what a stop of this session would leave unsaved.
    OpenWork(Uuid),
    /// Asks what a push of the branch of this ended session would send.
    LookAtPush(Uuid),
    Push(Box<PushOrder>),
    /// Lets an agent see the code of a repo from now on. It starts none. The answer is a new
    /// offer.
    Allow(Box<AgentYes>),
}

/// What a push of the branch of an ended session would send to GitHub.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToPush {
    pub repo: String,
    pub branch: String,
    /// The newest commit of the branch.
    pub commit: Sha,
    /// The titles of the commits that GitHub lacks, the newest first. At most
    /// [`ToPush::MOST_TITLES`].
    pub titles: Vec<String>,
    /// How many such commits there are.
    pub commits: usize,
    /// New and changed files that are in no commit, so they stay here.
    pub files: usize,
    /// The changes that make checks weaker, safe to show.
    pub weakened: Vec<WeakChange>,
    /// The work folder.
    pub folder: String,
    /// Some of the commits were in an earlier push whose answer was lost. If somebody has
    /// deleted them on GitHub since then, this push brings them back.
    pub is_again: bool,
}

impl ToPush {
    pub const MOST_TITLES: usize = 20;

    pub fn weak_ids(&self) -> Vec<WeakId> {
        let ids = self.weakened.iter().map(WeakChange::id);
        ids.cloned().collect()
    }
}

/// The yes of the user to a [`ToPush`]. If there is something else to push by now, nothing is
/// pushed, and they are asked again.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushOrder {
    pub session: Uuid,
    pub commit: Sha,
    /// The weakened checks that they have seen.
    pub weakened: Vec<WeakId>,
    /// As in [`ToPush::is_again`].
    pub is_again: bool,
    /// Why these are fine. Needed if there are any.
    pub reason: Option<String>,
}

impl PushOrder {
    /// How many characters a reason can have.
    pub const LONGEST_REASON: usize = 300;
}

/// The reason is a text of the user, so it must not get into a log.
impl fmt::Debug for PushOrder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PushOrder")
            .field("session", &self.session)
            .field("commit", &self.commit)
            .field("weakened", &self.weakened)
            .field("is_again", &self.is_again)
            .finish_non_exhaustive()
    }
}

/// A repo whose settings allow no agent, and what a yes of the user would change. The whole
/// repo gets it, as an agent may only see a repo if all folders of it say so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoToAllow {
    /// As in [`AgentRepo::name`].
    pub repo: String,
    /// All folders of it in the settings, also those that are missing right now.
    pub folders: Vec<String>,
    /// Those that could start come first.
    pub agents: Vec<AgentToAllow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentToAllow {
    /// As in [`AgentKind::id`].
    pub id: String,
    /// For the user.
    pub name: String,
    /// The only one that the yes is for. Without one, it is for all models.
    pub model: Option<String>,
    /// Why a yes to it would be of no use.
    pub why_not: Option<String>,
    /// As soon as a repo names an agent, no other AI program gets the stories of its projects.
    pub loses: Vec<LostStories>,
    /// The projects for whose stories no program is left then.
    pub leaves_none: Vec<String>,
    /// The projects whose stories another repo keeps on this computer. This agent would get its
    /// story all the same, and its model runs elsewhere.
    pub takes_out: Vec<String>,
}

/// An AI program that writes and checks stories today, and couldn't after the yes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LostStories {
    /// For the user.
    pub program: String,
    /// The projects of these stories.
    pub projects: Vec<String>,
}

/// What the user has said yes to. If anything of it isn't so any more, the settings stay.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentYes {
    pub story: StoryKey,
    /// The whole question, as they saw it.
    pub seen: RepoToAllow,
    /// One of its agents.
    pub agent: String,
    pub model: Option<String>,
}

/// What an agent that runs has not saved yet. A stop deletes none of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenWork {
    /// New and changed files without a commit. A new folder counts once.
    pub files: usize,
    /// Commits that aren't on GitHub, as far as the last look there tells.
    pub commits: usize,
    /// Whether there are more commits, on other branches or in a stash.
    pub has_more: bool,
    /// Whether there are further worktrees or submodules. Nobody looks into those, and a
    /// stop deletes them if they are in the temporary folder of the agent.
    pub has_repos: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentAnswer {
    Offer(Box<AgentOffer>),
    /// Nothing has started, since the user saw something else. This is how it is now.
    Changed(Box<AgentOffer>),
    /// The ID of its session.
    Started(Uuid),
    OpenWork(OpenWork),
    /// Nothing was pushed yet. This is what a push would send now.
    ToPush(Box<ToPush>),
    Pushed {
        branch: String,
        commits: usize,
    },
    /// Nothing has started, because the user has to log in for agents first.
    NeedsLogin {
        why: String,
        /// To be run in a terminal.
        command: String,
        /// What else the user should know, such as what is new about the folder.
        notes: Vec<String>,
    },
    /// Nothing has started, because the Git folder of the agent before has something that
    /// isn't on the branch. The user can put it aside.
    NeedsFresh {
        /// All that the user agrees to.
        why: String,
        /// What they can do in place of that.
        instead: String,
    },
    /// Nothing has started, because the setup failed or took too long.
    NotPrepared {
        run: Box<SeenTests>,
        /// Which changes are gone since a setup ran. The user has to read this first.
        lost: Option<String>,
        /// As in [`AgentAnswer::NeedsLogin`].
        notes: Vec<String>,
    },
    /// Nothing has started yet. Before this agent goes on, the setup may run again, for so many
    /// minutes at most.
    SetsUp {
        minutes: u32,
    },
    /// Nothing has started, or nothing was pushed. For the user.
    Failed(String),
}

impl AgentOffer {
    /// `None` if this model isn't meant to run on this computer.
    pub fn local(&self, agent: &str, model: Option<&str>) -> Option<&LocalNote> {
        let mut notes = self.local.iter();
        notes.find(|note| note.agent == agent && Some(&*note.model) == model)
    }

    pub fn note(&self, agent: &str, model: Option<&str>) -> Option<&AgentNote> {
        let mut notes = self.notes.iter();
        notes.find(|note| note.agent == agent && note.model.as_deref() == model)
    }

    /// Those that a yes would let see the code of a repo.
    pub fn agents_to_allow(&self) -> impl Iterator<Item = &AgentToAllow> {
        let all = self.to_allow.iter().flat_map(|repo| &repo.agents);
        all.filter(|agent| agent.why_not.is_none())
    }

    pub fn repo(&self, name: &str) -> Option<&AgentRepo> {
        self.repos.iter().find(|repo| repo.name == name)
    }

    /// Whether this is still what the user agreed to.
    pub fn is_as_seen(&self, start: &AgentStart) -> bool {
        let repo = self.repo(&start.repo);
        let agent = repo.and_then(|repo| repo.agent(&start.agent));
        let prepare = repo.and_then(|repo| repo.prepare.clone().after(start.setup.as_ref()));
        self.story == start.story
            && self.task == start.task
            && repo.is_some_and(|repo| repo.branch.as_ref() == Ok(&start.branch))
            && prepare.as_ref() == Some(&start.prepare)
            && repo
                .is_some_and(|repo| tells_opened(start.opened.as_deref(), repo.opened.as_deref()))
            && agent.is_some_and(|agent| agent.model == start.model)
    }
}

impl AgentRepo {
    pub fn agent(&self, id: &str) -> Option<&AgentKind> {
        self.agents.iter().find(|agent| agent.id == id)
    }

    /// Why no agent can start there at all.
    pub fn why_not(&self) -> Option<&str> {
        match (&self.branch, &self.agents[..]) {
            (Err(why), _) => Some(why),
            (Ok(_), []) => Some("Your settings allow no agent there. Add one to \"agents\"."),
            (Ok(_), agents) => {
                let all_fail = agents.iter().all(|agent| agent.why_not.is_some());
                all_fail.then(|| agents[0].why_not.as_deref())?
            }
        }
    }
}
