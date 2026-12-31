//! Runs a real agent for one step, in the sandbox and with nobody watching.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

use super::about::About;
use super::agents::{Step, agent_of, check_system};
use super::app;
use super::company;
use super::disks::{Room, room};
use super::follow::{Cut, Followed, follow};
use super::home::{HomeError, is_conversation_gone, login_command};
use super::leak::Seen;
use super::lines::Lines;
use super::memory::out_of_memory;
use super::owner::{self, Registry};
use super::passed::without_codes;
use super::program::Program;
use super::reasons::BAD_LEVEL;
use super::refusal::Refusal;
use super::watch::{Limit, Watch};
use super::words::Words;
use super::{AgentEnd, AgentPlace, News, Rights, Sign, StepJob, StepRunner, Tell, local_model};
use crate::ai;
use crate::ai::local::OLLAMA_PORT;
use crate::domain::work::{Act, AgentNow, LimitKind, OutOfMemory, StepEnd, WorkId, memory_rule};
use crate::pty::{self, Launch, Limits, Piped, Size, StartError, start_piped};

/// Starts a program, or says why not.
type Start = Arc<dyn Fn(Launch, Vec<u8>) -> Result<Piped, StartError> + Send + Sync>;

/// See [`pty::most_memory`].
type MostMemory = Arc<dyn Fn(&[(String, String)], Option<u64>, bool) -> Option<u64> + Send + Sync>;

/// Runs agents, and the tests of a repo. There is no way to do it without the
/// sandbox. At most one step of a conversation may run at a time.
///
/// What it runs reaches only its service, or one model of Ollama on this computer, and
/// what the settings of the user name for this repo. Each step has a copy of the login.
/// If the program renews it, only the part comes back of which the service says that it
/// belongs to the same account, so the user has to log in again some hours later.
///
/// **Call [`Runner::settle_logins`] when the engine starts.** If an engine ends while a
/// step runs, the copy of its login stays until then. Show what it says.
///
/// Nobody has tried with the real program whether it renews its login as we expect, and
/// what it writes beside it.
///
/// One command of an agent can fill the disk within a moment, before anybody
/// looks. It is ended then, but what it wrote stays.
pub struct Runner {
    pub(super) data_dir: PathBuf,
    /// The values of the logins that steps had. Only in memory.
    pub(super) seen: Arc<Mutex<Seen>>,
    /// What the next step has to tell about the logins of steps that nobody ended.
    pub(super) about_left: Arc<Mutex<Option<About>>>,
    pub(super) env: Vec<(String, String)>,
    pub(super) start: Start,
    /// Knows whose login it is.
    pub(super) registry: Arc<dyn Registry>,
    /// How often to look whether a login was renewed.
    pub(super) pause: Duration,
    /// Tells how much is free on a disk.
    pub(super) room: Room,
    pub(super) most_memory: MostMemory,
    /// Where a company has the folders with its settings.
    pub(super) company: PathBuf,
    /// Where it has its profiles. Only macOS has them, and other places for the folders.
    pub(super) profiles: Option<PathBuf>,
    /// The port of Ollama on this computer.
    pub(super) ollama: u16,
    /// How long a step waits for an Ollama that doesn't answer.
    pub(super) ollama_wait: Duration,
}

impl Runner {
    /// The logins and conversations of agents are kept in `data_dir`. `env` has
    /// the variables of the user, from which an agent gets only harmless ones.
    pub fn new(data_dir: &Path, env: Vec<(String, String)>) -> Self {
        let (company, profiles) = company::places(cfg!(target_os = "macos"));
        Self {
            data_dir: data_dir.into(),
            seen: Arc::default(),
            env,
            start: Arc::new(start_piped),
            registry: Arc::new(owner::Claude),
            pause: Duration::from_secs(2),
            about_left: Arc::default(),
            room,
            most_memory: Arc::new(pty::most_memory),
            company,
            profiles,
            ollama: OLLAMA_PORT,
            ollama_wait: Duration::from_secs(30),
        }
    }

    pub(super) fn launch(
        &self,
        program: &str,
        args: Vec<OsString>,
        place: &AgentPlace,
        limits: Limits,
    ) -> Launch {
        Launch {
            program: program.into(),
            args,
            folder: place.folder.clone(),
            env: place.env(&self.env),
            more: place.variables.clone(),
            size: Size {
                rows: 1,
                columns: 1,
            },
            limits,
        }
    }

    /// Prepares and starts something where nobody waits for this thread. If this
    /// is given up, the program is ended as soon as it has started.
    pub(super) async fn start(
        &self,
        prepare: impl FnOnce() -> Result<(Launch, Vec<u8>), Refusal> + Send + 'static,
    ) -> Result<Piped, Refusal> {
        let start = Arc::clone(&self.start);
        let starting = spawn_blocking(move || {
            let (launch, input) = prepare()?;
            start(launch, input).map_err(Refusal::Start)
        });
        let crashed = |error| Refusal::Start(std::io::Error::other(error).into());
        starting.await.map_err(crashed)?
    }

    /// The limits that we hold ourselves. None of them trusts what runs.
    pub(super) fn watch(
        &self,
        place: &AgentPlace,
        time: Duration,
        quiet: Option<Duration>,
    ) -> Watch {
        let folders = vec![place.folder.clone(), place.git.clone(), place.temp.clone()];
        let mut disks = folders.clone();
        disks.push(self.data_dir.clone());
        let mut watch = Watch::new(time, quiet, folders);
        watch.guard(disks, self.room);
        watch
    }

    fn refused(&self, refusal: &Refusal, job: &StepJob) -> AgentEnd {
        let end = match refusal {
            Refusal::Home(HomeError::NoLogin | HomeError::OtherAccount | HomeError::NoKey(_)) => {
                StepEnd::Login(self.login_command(job))
            }
            Refusal::Stopped => StepEnd::Stopped,
            // Only the sentence itself says what helps.
            Refusal::Home(HomeError::Unusable(why)) => StepEnd::Failed {
                why: why.trim_end_matches('.').into(),
                again: false,
            },
            _ => {
                let (why, again) = refusal.why();
                let why = why.into();
                StepEnd::Failed { why, again }
            }
        };
        AgentEnd {
            words: Words::of(&refusal.to_string()).text(),
            is_conversation_lost: matches!(refusal, Refusal::Home(HomeError::Lost)),
            about_login: self.about_login(None),
            ..AgentEnd::only(end)
        }
    }

    fn step_for(&self, job: &StepJob, place: &AgentPlace) -> Result<Box<dyn Step>, String> {
        let why = self.works_alone(job.choice.program, job.rights == Rights::Try);
        why.map_err(|why| why.trim_end_matches('.').to_string())?;
        step_for(job, place)
    }

    fn login_command(&self, job: &StepJob) -> String {
        login_command(&self.data_dir, job.choice.program)
    }
}

#[async_trait]
impl StepRunner for Runner {
    async fn why_company_stops(&self, program: ai::Program) -> Option<String> {
        Self::why_company_stops(self, program).await
    }

    fn works_alone(&self, program: ai::Program, tries_app: bool) -> Result<(), String> {
        let is_macos = cfg!(target_os = "macos");
        check_system(is_macos, program).map_err(|error| error.to_string())?;
        app::check_system(is_macos, tries_app)
    }

    async fn run(
        &self,
        work: &WorkId,
        place: &AgentPlace,
        job: StepJob,
        stop: CancellationToken,
        tell: Tell<'_>,
    ) -> AgentEnd {
        if stop.is_cancelled() {
            return AgentEnd::only(StepEnd::Stopped);
        }
        let (ref place, job) = self.with_memory_rule(place, job).await;
        let step = match self.step_for(&job, place) {
            Ok(step) => step,
            Err(why) => return AgentEnd::only(StepEnd::Failed { why, again: false }),
        };
        let started = self.start_agent(work, place, &job, step, &stop).await;
        let (piped, mut running) = match started {
            Ok(started) => started,
            Err(refusal) => return self.refused(&refusal, &job),
        };
        let (program, care) = running.parts();
        // The start can wait for the service, which is no work of the agent either.
        let begun = Instant::now();
        let mut watch = self.watch(place, job.limits.time, Some(job.limits.quiet));
        let mut lines = Lines::default();
        // The program did something else than we asked for, or enough.
        let mut is_over = false;
        let stop_all = stop.child_token();
        let mut teller = Teller::new(tell, program);
        let following = follow(&piped, &mut watch, &stop_all, |piece, watch| {
            let mut is_new = false;
            for line in lines.take(piece) {
                watch.heard();
                teller.waits = false;
                for sign in program.read(&line) {
                    match sign {
                        Sign::Strange(_) | Sign::Over => is_over = true,
                        Sign::Retry { at } => {
                            teller.waits = true;
                            if let Some(at) = at {
                                watch.waits_until(at);
                            }
                        }
                        _ => {}
                    }
                }
                is_new = true;
            }
            teller.look(program, is_new, watch);
            !is_over
        });
        let over = CancellationToken::new();
        let following = async {
            let followed = following.await;
            // What comes after it is no work of the agent.
            let took = begun.elapsed();
            over.cancel();
            (followed, took)
        };
        let watching = async {
            care.watch(&over).await;
            stop_all.cancel();
        };
        let ((mut followed, took), ()) = tokio::join!(following, watching);
        if let Some(line) = lines.last() {
            is_over |= program.read(&line).iter().any(is_last);
        }
        if care.is_over() && !stop.is_cancelled() {
            // Nobody wanted it but we, and the program tells the limit.
            followed.cut = None;
        }
        running.count(self, place, &followed, &stop).await;
        let (program, care) = running.split();
        let login = care.finish().await;
        let end = program.end(followed.code, took);
        let out_of_memory = out_of_memory(&piped).await;
        let how = self.how(end.end, &followed, is_over, &job);
        let how = match (how, login.verdict.failure()) {
            (how, _) if followed.is_left => how,
            // A stop can also come after the end, while the service is asked.
            (StepEnd::Stopped, _) if stop.is_cancelled() => StepEnd::Stopped,
            (_, Some(why)) => {
                let why = why.into();
                StepEnd::Failed { why, again: false }
            }
            (StepEnd::Login(_), None) if login.is_outdated => renewed_elsewhere(),
            // The program itself can be what the system ended, and it can't say so.
            (how, None) if followed.cut.is_none() => {
                with_memory(how, out_of_memory, followed.code.is_none())
            }
            (how, None) => how,
        };
        let end = AgentEnd {
            end: how,
            about_login: self.about_login(login.verdict.text(login.was_renewed)),
            left_out: piped.left_out().to_vec(),
            blocked: piped.blocked(),
            is_memory_open: !piped.has_memory_limit(),
            out_of_memory,
            ..end
        };
        let errors = piped.errors().await;
        let is_failure = end.end.failure().is_some();
        let is_lost = is_failure && program.has_lost(&errors) && self.is_gone(*work, &job).await;
        let told = self.told_in_errors(program.as_ref(), &errors, login.is_outdated, &job);
        let told = told.filter(|_| is_failure && has_ended(&followed));
        let explained = explain(end, &errors);
        let end = AgentEnd {
            is_conversation_lost: is_lost && told.is_none(),
            end: told.unwrap_or(explained.end),
            ..explained
        };
        self.without_login(work, end).await
    }
}

impl Runner {
    /// An agent that runs programs has to know how much memory they may take. What it is told is
    /// what it gets, also if less is free a moment later.
    pub(super) async fn with_memory_rule(
        &self,
        place: &AgentPlace,
        job: StepJob,
    ) -> (AgentPlace, StepJob) {
        let (mut place, mut job) = (place.clone(), job);
        let builds = job.rights != Rights::Read;
        let choice = &job.choice;
        // Ollama loads its model only once the agent asks for something, and outside of what we
        // limit. So what is free now isn't free for long.
        let has_model_here = local_model(choice.program.command(), choice.model.as_deref());
        let may_grow = builds && has_model_here.is_none();
        let (look, env) = (Arc::clone(&self.most_memory), self.env.clone());
        let wanted = place.most_memory;
        // Without an answer, the start still limits it.
        let most = spawn_blocking(move || look(&env, wanted, may_grow)).await;
        if let Some(most) = most.ok().flatten() {
            place.most_memory = Some(most);
            if builds {
                let rule = memory_rule(most / 1024 / 1024);
                job.instructions = format!("{}\n\n{rule}", job.instructions);
            }
        }
        (place, job)
    }

    /// Why the step ended, if its program said that only beside its output.
    fn told_in_errors(
        &self,
        program: &dyn Program,
        errors: &str,
        is_outdated: bool,
        job: &StepJob,
    ) -> Option<StepEnd> {
        if program.has_bad_login(errors) {
            return Some(if is_outdated {
                renewed_elsewhere()
            } else {
                StepEnd::Login(self.login_command(job))
            });
        }
        program
            .has_bad_level(errors)
            .then(|| BAD_LEVEL.end(job.choice.program.name()))
    }

    /// Whether the conversation of this job has no file any more. The program and
    /// the agent may say what they want.
    async fn is_gone(&self, work: WorkId, job: &StepJob) -> bool {
        let data_dir = self.data_dir.clone();
        let (program, conversation) = (job.choice.program, job.conversation.id);
        let look = move || is_conversation_gone(&data_dir, program, &work, conversation);
        spawn_blocking(look).await.unwrap_or(false)
    }

    fn about_login(&self, login: Option<String>) -> Option<String> {
        with_left(&self.about_left, login)
    }

    /// What we did to the program counts more than what it says itself.
    pub(super) fn how(
        &self,
        end: StepEnd,
        followed: &Followed,
        is_over: bool,
        job: &StepJob,
    ) -> StepEnd {
        if followed.is_left {
            let why = "Some processes of the agent could not be ended".into();
            return StepEnd::Failed { why, again: false };
        }
        match (followed.cut, end) {
            // It is ours to say how to log in for agents.
            (None, StepEnd::Login(_)) => StepEnd::Login(self.login_command(job)),
            (Some(Cut::Stopped), _) => StepEnd::Stopped,
            (Some(Cut::Limit(limit)), _) if !is_over => match limit {
                Limit::Time => StepEnd::Limit(LimitKind::Time),
                Limit::Quiet => StepEnd::Stalled,
                Limit::Room => {
                    let why = "The disk of this computer is nearly full, so the step was stopped";
                    let (why, again) = (why.into(), false);
                    StepEnd::Failed { why, again }
                }
            },
            (_, end) => end,
        }
    }
}

/// Tells what an agent does.
struct Teller<'a> {
    tell: Tell<'a>,
    /// The program tries again later.
    waits: bool,
    last: AgentNow,
}

impl<'a> Teller<'a> {
    fn new(tell: Tell<'a>, program: &dyn Program) -> Self {
        Self {
            tell,
            waits: false,
            last: program.now(),
        }
    }

    /// `has_line` says whether the program has told something since the last look.
    fn look(&mut self, program: &dyn Program, has_line: bool, watch: &mut Watch) {
        let now = program.now();
        let act = if self.waits {
            Some(Act::Waits)
        } else {
            now.act
        };
        let now = AgentNow { act, ..now };
        if has_line {
            (self.tell)(now, News::Line);
        } else if now != self.last {
            (self.tell)(now, News::Count);
        }
        if now.turns > self.last.turns {
            // The model can answer without a line of the program.
            watch.heard();
        }
        self.last = now;
    }
}

/// Whether it ended by itself, with all that it started.
fn has_ended(followed: &Followed) -> bool {
    followed.cut.is_none() && !followed.is_left
}

fn renewed_elsewhere() -> StepEnd {
    let why = "The login was renewed elsewhere while the agent worked".into();
    StepEnd::Failed { why, again: true }
}

/// Whether nothing after it counts any more.
fn is_last(sign: &Sign) -> bool {
    matches!(sign, Sign::Strange(_) | Sign::Over)
}

/// Trying again fails the same way if nobody knows what the limit was. If the system ended the
/// agent itself, another one right after it would most likely end like that too, and cost money.
fn with_memory(mut how: StepEnd, full: Option<OutOfMemory>, was_ended: bool) -> StepEnd {
    let Some(full) = full else { return how };
    if let Some(why) = how.failure_mut() {
        let advice = full.advice("It");
        *why = format!("{why}. The memory ran out while it worked. {advice}");
    }
    if let StepEnd::Failed { again, .. } = &mut how {
        *again &= !was_ended;
    }
    how
}

/// What the user should know, also about logins that were left before.
pub(super) fn with_left(left: &Mutex<Option<About>>, login: Option<String>) -> Option<String> {
    let left = left.lock().unwrap_or_else(PoisonError::into_inner).take();
    let left = left.map(|left| left.text().into());
    let all: Vec<_> = left.into_iter().chain(login).collect();
    (!all.is_empty()).then(|| all.join(" "))
}

/// Checks what can be known before a start. The reason has the form of the one in
/// [`StepEnd::Failed`].
fn step_for(job: &StepJob, place: &AgentPlace) -> Result<Box<dyn Step>, String> {
    let choice = &job.choice;
    let name = choice.program.name();
    if job.rights == Rights::Try && !place.is_copy {
        return Err("An agent can try out an app only in a copy of the work".into());
    }
    if !choice.allowed.contains(&choice.program) {
        return Err(format!("The settings don't allow {name}"));
    }
    if choice
        .model
        .as_ref()
        .is_some_and(|model| !ai::is_model(model))
    {
        return Err("The name of the model in the settings isn't valid".into());
    }
    let agent = agent_of(choice.program);
    let agent = agent.map_err(|_| format!("{name} can't work on a story by itself yet"))?;
    agent.step(job, place)
}

/// Adds what only the errors of the program tell. There is no answer if the step
/// wasn't done, also if we ended it.
fn explain(end: AgentEnd, errors: &str) -> AgentEnd {
    let answer = end.answer.filter(|_| matches!(end.end, StepEnd::Done(_)));
    let errors = without_codes(errors);
    let errors = errors.trim();
    let words = if end.end.failure().is_some() && !errors.is_empty() {
        [end.words.as_str(), &Words::of(errors).text()]
            .join("\n\n")
            .trim()
            .to_string()
    } else {
        end.words
    };
    AgentEnd {
        answer,
        words,
        ..end
    }
}
