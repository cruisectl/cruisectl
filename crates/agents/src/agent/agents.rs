//! The programs that can be agents, and what has to be known about each of them. A program
//! says it in a constant in its own folder, and [`known`] names that.

use std::collections::BTreeMap;

use async_trait::async_trait;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::company::Company;
use super::follow::Followed;
use super::home::Folders;
use super::keeper::Finished;
use super::live::{Adapter, LiveError, LiveJob};
use super::opencode::Local;
use super::program::Program;
use super::refusal::Refusal;
use super::verdict::Verdict;
use super::{AgentPlace, Runner, StepJob, antigravity, claude, codex, copilot, opencode};
use crate::ai;
use crate::domain::Price;
use crate::domain::work::WorkId;
use crate::pty::{AgentHome, Piped};

/// What is known about one program.
pub(super) struct Known {
    /// Only describes how it starts in a terminal, also if it may not start yet.
    pub terminal: &'static dyn Adapter,
    /// What it does as an agent, or why no agent may start with it.
    pub agent: Result<&'static dyn Agent, fn(ai::Program) -> LiveError>,
}

pub(super) fn known(program: ai::Program) -> &'static Known {
    match program {
        ai::Program::Claude => &claude::KNOWN,
        ai::Program::Copilot => &copilot::KNOWN,
        ai::Program::OpenCode => &opencode::KNOWN,
        ai::Program::Codex => &codex::KNOWN,
        ai::Program::Antigravity => &antigravity::KNOWN,
    }
}

/// Every way to an agent leads through here, so one that is refused gets no home, no login
/// and no code.
pub(super) fn agent_of(program: ai::Program) -> Result<&'static dyn Agent, LiveError> {
    known(program).agent.map_err(|why| why(program))
}

/// Those that can be agents, in a terminal and by themselves.
pub fn agent_programs() -> impl Iterator<Item = ai::Program> {
    let all = ai::Program::ALL.into_iter();
    all.filter(|program| agent_of(*program).is_ok())
}

/// Why no agent may start with this program.
pub fn check_program(program: ai::Program) -> Result<(), LiveError> {
    agent_of(program).map(drop)
}

/// Why no agent may start with this program in a terminal.
pub fn check_terminal(program: ai::Program) -> Result<(), LiveError> {
    check_terminal_on(cfg!(target_os = "macos"), program)
}

pub(super) fn check_terminal_on(is_macos: bool, program: ai::Program) -> Result<(), LiveError> {
    let agent = agent_of(program)?;
    check_system(is_macos, program)?;
    agent.check_terminal()
}

/// The homes of the others need files on top of other files, which only Linux can show.
pub(super) fn check_system(is_macos: bool, program: ai::Program) -> Result<(), LiveError> {
    if is_macos && !matches!(program, ai::Program::Claude | ai::Program::Codex) {
        return Err(LiveError::NotOnMacos(program));
    }
    Ok(())
}

/// The programs that can't work by themselves on this computer, and why.
pub fn not_alone(is_macos: bool) -> BTreeMap<String, String> {
    let all = ai::Program::ALL.into_iter();
    all.filter_map(|program| {
        let why = check_system(is_macos, program).err()?;
        Some((program.command().into(), why.to_string()))
    })
    .collect()
}

/// Whether an agent can use this model, or the usual one of the program.
pub fn check_model(program: ai::Program, model: Option<&str>) -> Result<(), LiveError> {
    agent_of(program)?.check_model(model)
}

/// Whether a conversation that has ended can go on in a terminal.
pub fn goes_on_in_terminal(program: ai::Program) -> bool {
    agent_of(program).is_ok_and(Agent::goes_on_in_terminal)
}

/// Whether an agent says what it costs. One that never starts costs nothing.
pub fn price_of(program: ai::Program, model: Option<&str>) -> Price {
    agent_of(program).map_or(Price::Told, |agent| agent.price(model))
}

/// Who gets the code from an agent, in words for the user. `None` for a model that should run
/// on this computer, and for an agent that never starts.
pub fn receiver_of(program: ai::Program, model: Option<&str>) -> Option<&'static str> {
    agent_of(program).ok()?.receiver(model)
}

/// One of the programs. What decides about code, questions or a login has no default here, so
/// that nobody forgets it for a new one.
#[async_trait]
pub(super) trait Agent: Sync {
    /// Where a company has its settings for this program.
    fn company(&self) -> &'static Company;

    /// How the user logs in for all agents. `folder` is ready to stand between `'`.
    fn login_command(&self, folder: &str) -> String;

    /// Whether the program renews its login by itself. Otherwise it has a key, which stays
    /// as it is.
    fn renews_login(&self) -> bool;

    /// Which login the user has to get for this model, as a sentence for them. `None` if a
    /// start would find one that fits. It reads the login, but changes nothing.
    fn needs(&self, folders: &Folders, model: Option<&str>) -> Option<String>;

    fn price(&self, model: Option<&str>) -> Price;

    /// See [`receiver_of`]. It has to fit the hosts that the agent reaches.
    fn receiver(&self, model: Option<&str>) -> Option<&'static str>;

    fn check_model(&self, model: Option<&str>) -> Result<(), LiveError>;

    /// Why it may only work by itself, if that is so.
    fn check_terminal(&self) -> Result<(), LiveError> {
        Ok(())
    }

    /// Whether the program surely has nothing of this conversation any more. An agent can
    /// delete its own, but it can't hide it.
    fn is_conversation_gone(&self, folders: &Folders, work: &WorkId, conversation: Uuid) -> bool;

    /// The same place, in which the agent can also read all that belongs to its program.
    async fn place(&self, runner: &Runner, place: &AgentPlace) -> Result<AgentPlace, Refusal> {
        let _ = runner;
        Ok(place.clone())
    }

    /// Makes the home for a conversation in a terminal, with the login.
    async fn open(
        &self,
        runner: &Runner,
        place: &AgentPlace,
        job: &LiveJob,
    ) -> Result<(AgentHome, Box<dyn Care>), Refusal>;

    /// Makes sure that it asks the user in a terminal before it changes something.
    async fn asks_the_user(
        &self,
        runner: &Runner,
        home: &AgentHome,
        place: &AgentPlace,
    ) -> Result<(), Refusal>;

    /// Whether its version changes how it starts in a terminal.
    fn needs_version(&self, job: &LiveJob) -> bool {
        let _ = job;
        false
    }

    fn goes_on_in_terminal(&self) -> bool {
        false
    }

    /// Prepares it for a step. The reason has the form of the one in
    /// [`StepEnd::Failed`](crate::domain::work::StepEnd::Failed).
    fn step(&self, job: &StepJob, place: &AgentPlace) -> Result<Box<dyn Step>, String>;
}

/// A step that hasn't started.
#[async_trait]
pub(super) trait Step: Send + Sync {
    async fn start(
        self: Box<Self>,
        runner: &Runner,
        work: &WorkId,
        place: &AgentPlace,
        job: &StepJob,
        stop: &CancellationToken,
    ) -> Result<(Piped, Box<dyn Running>), Refusal>;
}

/// The program of a step that runs, and its login.
#[async_trait]
pub(super) trait Running: Send {
    fn parts(&mut self) -> (&mut dyn Program, &mut dyn Care);

    /// Finds out what the program doesn't tell by itself about what it used up, and keeps
    /// what the next step has to know. Nothing of the step may run any more, but its home is
    /// still needed.
    async fn count(
        &mut self,
        runner: &Runner,
        place: &AgentPlace,
        followed: &Followed,
        stop: &CancellationToken,
    );

    fn split(self: Box<Self>) -> (Box<dyn Program>, Box<dyn Care>);
}

/// See [`Running::count`].
#[async_trait]
pub(super) trait Counted<C>: Program {
    async fn count_with(
        &mut self,
        care: &mut C,
        runner: &Runner,
        place: &AgentPlace,
        followed: &Followed,
        stop: &CancellationToken,
    );
}

struct Both<P, C> {
    program: P,
    care: C,
}

pub(super) fn running<P, C>(program: P, care: C) -> Box<dyn Running>
where
    P: Counted<C> + 'static,
    C: Care + 'static,
{
    Box::new(Both { program, care })
}

#[async_trait]
impl<P, C> Running for Both<P, C>
where
    P: Counted<C> + 'static,
    C: Care + 'static,
{
    fn parts(&mut self) -> (&mut dyn Program, &mut dyn Care) {
        (&mut self.program, &mut self.care)
    }

    async fn count(
        &mut self,
        runner: &Runner,
        place: &AgentPlace,
        followed: &Followed,
        stop: &CancellationToken,
    ) {
        let counting = self
            .program
            .count_with(&mut self.care, runner, place, followed, stop);
        counting.await;
    }

    fn split(self: Box<Self>) -> (Box<dyn Program>, Box<dyn Care>) {
        (Box::new(self.program), Box::new(self.care))
    }
}

/// The login of an agent, until its end.
#[async_trait]
pub(super) trait Care: Send + Sync {
    /// Ends when the agent may not go on, or when it is `over`. Don't drop it before.
    async fn watch(&mut self, over: &CancellationToken);

    /// Whether the step was ended for a limit that we count while it runs.
    fn is_over(&self) -> bool {
        false
    }

    /// What is wrong with the login after [`Care::watch`] has ended by itself. A key is the
    /// same until the end.
    async fn verdict(&mut self) -> Verdict;

    /// The model on this computer, if it uses one.
    fn local(&self) -> Option<&Local> {
        None
    }

    /// Nothing of the agent may run any more.
    async fn finish(self: Box<Self>) -> Finished;
}

/// The end of a login that the program doesn't renew. `is_outdated` says whether there is
/// another one by now.
pub(super) fn finished(is_outdated: bool) -> Finished {
    Finished {
        verdict: Verdict::Ours,
        was_renewed: false,
        is_outdated,
        about: None,
        is_left: false,
    }
}
