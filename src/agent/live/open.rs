//! Prepares an agent for a terminal: its home with a copy of the login, its task and its
//! sandbox. The engine starts it, and gives the login back at the end.

use std::ffi::OsString;
use std::path::Path;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::{LiveError, LiveJob, LiveStart, Places, live_start};
use crate::agent::about::About;
use crate::agent::copy::StepCopy;
use crate::agent::home::{Folders, HomeError, delete_unused, is_conversation_gone, login_command};
use crate::agent::keeper::Keeper;
use crate::agent::opencode::Service;
use crate::agent::question::Answer;
use crate::agent::refusal::Refusal;
use crate::agent::run::with_left;
use crate::agent::start::{Care, add_variables, crashed};
use crate::agent::{AgentPlace, Runner};
use crate::ai::Program;
use crate::ai::local::{LocalError, LocalModel, look_for_agent};
use crate::domain::work::{Conversation, WorkId};
use crate::pty::{AgentHome, Launch};

const NO_TASK: &str = "The task for the agent can't be saved";
const LOST: &str = "Its conversation is gone, or never began. Start an agent for the story \
     instead: it finds the files as they are.";

/// What the engine needs to start an agent in a terminal.
pub struct Opened {
    pub launch: Launch,
    pub login: Box<dyn LiveLogin>,
}

/// Why nothing can start, for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotOpened {
    /// Until the user has run this command in a terminal.
    NeedsLogin {
        why: String,
        command: String,
    },
    Failed(String),
}

/// The copy of the login that an agent in a terminal has. Whoever has it calls
/// [`LiveLogin::finish`] in the end, also if the agent didn't start.
#[async_trait]
pub trait LiveLogin: Send {
    /// Takes back what the program renews meanwhile. Ends with the reason if the agent
    /// may not go on with its login, or without one when it is `over`. Don't drop it
    /// before.
    async fn watch(&mut self, over: &CancellationToken) -> Option<String>;

    /// Looks a last time, when nothing of the agent runs any more. Says what the user
    /// should know about the login.
    async fn finish(self: Box<Self>) -> Option<String>;
}

/// Prepares agents for terminals.
#[async_trait]
pub trait LiveAgents: Send + Sync {
    /// Nothing runs yet when this returns.
    async fn open(&self, place: &AgentPlace, job: LiveJob) -> Result<Opened, NotOpened>;

    /// Asks Ollama about the model with this name, as before an agent uses it.
    async fn look_for_model(&self, name: &str) -> Result<LocalModel, LocalError>;
}

#[async_trait]
impl LiveAgents for Runner {
    async fn open(&self, place: &AgentPlace, job: LiveJob) -> Result<Opened, NotOpened> {
        let program = job.choice.program;
        let opened = self.open_live(place, job).await;
        opened.map_err(|refusal| match &refusal {
            Refusal::Home(HomeError::NoLogin | HomeError::OtherAccount | HomeError::NoKey(_)) => {
                NotOpened::NeedsLogin {
                    why: refusal.to_string(),
                    command: login_command(&self.data_dir, program),
                }
            }
            Refusal::Home(HomeError::Lost) => NotOpened::Failed(LOST.into()),
            _ => NotOpened::Failed(refusal.to_string()),
        })
    }

    async fn look_for_model(&self, name: &str) -> Result<LocalModel, LocalError> {
        look_for_agent(self.ollama, name).await
    }
}

impl Runner {
    async fn open_live(&self, place: &AgentPlace, job: LiveJob) -> Result<Opened, Refusal> {
        let (program, conversation) = (job.choice.program, job.conversation.id);
        self.check_company(program).await?;
        let place = &self.place_for(program, place).await?;
        let own = OwnHome {
            folders: Folders::new(&self.data_dir, program),
            conversation,
        };
        let (home, care) = match self.home_for(place, &job).await {
            Ok(opened) => opened,
            Err(refusal) => {
                own.delete_unused().await;
                return Err(refusal);
            }
        };
        let login = Login {
            care,
            about_left: Arc::clone(&self.about_left),
            own,
        };
        let described = if self.has_lost(&job).await {
            Err(Refusal::Home(HomeError::Lost))
        } else {
            self.describe_live(home, &login.care, place, job).await
        };
        match described {
            Ok(launch) => Ok(Opened {
                launch,
                login: Box::new(login),
            }),
            Err(refusal) => {
                login.care.finish().await;
                login.own.delete_unused().await;
                Err(refusal)
            }
        }
    }

    /// Whether there is nothing to go on with. The program would say so too, but only in
    /// its terminal, and by then the session before would count as gone on with. The home
    /// is there by now, so one that was deleted is empty.
    async fn has_lost(&self, job: &LiveJob) -> bool {
        let Conversation { id, is_started } = job.conversation;
        if !is_started {
            return false;
        }
        let (data_dir, program) = (self.data_dir.clone(), job.choice.program);
        let look = move || is_conversation_gone(&data_dir, program, &WorkId(id), id);
        spawn_blocking(look).await.unwrap_or(false)
    }

    async fn home_for(
        &self,
        place: &AgentPlace,
        job: &LiveJob,
    ) -> Result<(AgentHome, Care), Refusal> {
        let LiveJob {
            choice,
            conversation,
            ..
        } = job;
        // It is the only conversation of this home, so its name says it all.
        let work = WorkId(conversation.id);
        match choice.program {
            Program::Claude => {
                let opened = self.open_home(&work, choice.program, conversation.id).await;
                opened.map(|(home, copy)| (home, Care::Login(self.keeper(copy))))
            }
            Program::OpenCode => {
                let model = choice
                    .model
                    .as_deref()
                    .ok_or_else(|| unusable(&LiveError::NoModel(choice.program)))?;
                let service = Service::of(model).map_err(LiveError::Model);
                let service = service.map_err(|error| unusable(&error))?;
                let opened = self.open_code_in_terminal(&work, place, *conversation, &service);
                let opened = opened.await;
                opened.map(|(home, step)| (home, Care::Key(step)))
            }
            Program::Copilot => Err(unusable(&LiveError::UnknownRights(choice.program))),
            Program::Codex => {
                let opened = self.codex_in_terminal(place, *conversation).await;
                opened.map(|(home, step)| (home, Care::Codex(step, None)))
            }
        }
    }

    async fn describe_live(
        &self,
        mut home: AgentHome,
        care: &Care,
        place: &AgentPlace,
        job: LiveJob,
    ) -> Result<Launch, Refusal> {
        let LiveStart {
            program,
            arguments,
            environment,
            mut network,
            task,
        } = describe(
            &job,
            place,
            &home.folder,
            &self.version_for(&job, place).await,
            care,
        )?;
        add_variables(&mut home, environment)?;
        match care {
            Care::Login(_) => {}
            Care::Key(_) => self.asks_the_user(&home, place).await?,
            Care::Codex(..) => self.codex_asks(&home, place).await?,
        }
        if let Some(task) = task {
            let saved = spawn_blocking(move || task.save()).await.map_err(crashed)?;
            saved.map_err(|error| {
                Refusal::Home(HomeError::Unusable(format!("{NO_TASK}: {}.", error.kind())))
            })?;
        }
        // The port of this computer is only for tests, as with an agent that works by
        // itself.
        network.hosts.extend_from_slice(&place.network.hosts);
        let limits = place.limits(Some(home), true, network);
        let arguments = arguments.into_iter().map(OsString::from).collect();
        Ok(self.launch(program, arguments, place, limits))
    }

    /// What the program says about its version, or nothing if that doesn't matter or if it
    /// doesn't say it. Copilot CLI looks at it too, but it can't start.
    async fn version_for(&self, job: &LiveJob, place: &AgentPlace) -> String {
        let program = job.choice.program;
        if program != Program::Claude || !job.continues_after_limit {
            return String::new();
        }
        let stop = CancellationToken::new();
        let answer = self.ask_program(program, &["--version"], place, None, &stop);
        answer.await.and_then(Answer::whole).unwrap_or_default()
    }

    fn keeper(&self, copy: StepCopy) -> Keeper {
        let (registry, seen) = (Arc::clone(&self.registry), Arc::clone(&self.seen));
        Keeper::new(copy, registry, seen, self.pause)
    }
}

fn describe(
    job: &LiveJob,
    place: &AgentPlace,
    home: &Path,
    version: &str,
    care: &Care,
) -> Result<LiveStart, Refusal> {
    let places = Places {
        folder: place.folder.clone(),
        home: home.into(),
        temp: place.temp.clone(),
    };
    let local = match care {
        Care::Login(_) | Care::Codex(..) => None,
        Care::Key(step) => step.local(),
    };
    live_start(job, &places, version, local).map_err(|error| unusable(&error))
}

fn unusable(error: &LiveError) -> Refusal {
    Refusal::Home(HomeError::Unusable(error.to_string()))
}

struct Login {
    care: Care,
    /// What is still to be told about the logins of others.
    about_left: Arc<Mutex<Option<About>>>,
    own: OwnHome,
}

/// Where the program keeps what belongs to its conversation.
struct OwnHome {
    folders: Folders,
    conversation: Uuid,
}

impl OwnHome {
    /// Deletes it, unless the program has written something there.
    async fn delete_unused(self) {
        let Self {
            folders,
            conversation,
        } = self;
        let work = WorkId(conversation);
        let deleting = spawn_blocking(move || delete_unused(&folders, &work, conversation));
        // An empty folder that stays does no harm.
        let _ = deleting.await;
    }
}

#[async_trait]
impl LiveLogin for Login {
    async fn watch(&mut self, over: &CancellationToken) -> Option<String> {
        self.care.watch(over).await;
        if over.is_cancelled() {
            return None;
        }
        // A key is the same until the end.
        let Care::Login(keeper) = &mut self.care else {
            return None;
        };
        // It knows by now, and asks nobody again.
        let verdict = keeper.look(false).await;
        verdict.failure().map(|why| format!("{why}."))
    }

    async fn finish(self: Box<Self>) -> Option<String> {
        let finished = self.care.finish().await;
        let text = finished.verdict.text(finished.was_renewed);
        self.own.delete_unused().await;
        with_left(&self.about_left, text)
    }
}
