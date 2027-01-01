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
use crate::agent::agents::{Care, agent_of, check_terminal};
use crate::agent::home::{
    Folders, HomeError, delete_unused, is_conversation_gone, login_command, needs,
};
use crate::agent::question::Answer;
use crate::agent::refusal::Refusal;
use crate::agent::run::with_left;
use crate::agent::start::{add_variables, crashed, network_for};
use crate::agent::{AgentPlace, Rights, Runner};
use crate::ai::local::{LocalError, LocalModel, look_for_agent};
use crate::ai::{Environment, Installed, Program};
use crate::domain::work::{Conversation, WorkId};
use crate::pty::{Access, AgentHome, Launch, Network};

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

    /// What the user has to get before an agent can use this program with this model, as a
    /// sentence. `None` if there is a login for it, though nobody has tried whether it works.
    /// This reads files.
    fn needs(&self, program: Program, model: Option<&str>) -> Option<String>;

    /// Those that are on this computer. This only looks for their files and starts none.
    fn installed(&self) -> Vec<Program>;

    /// Whether `localhost` in the sandbox is the one of this computer. Then the settings can
    /// open it, and others reach what listens there.
    fn shares_localhost(&self) -> bool {
        cfg!(target_os = "macos")
    }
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

    fn needs(&self, program: Program, model: Option<&str>) -> Option<String> {
        needs(&self.data_dir, program, model)
    }

    fn installed(&self) -> Vec<Program> {
        let variables = self.env.iter().cloned();
        let variables = variables.map(|(name, value)| (name.into(), value.into()));
        Installed::look(&variables.collect::<Environment>()).programs
    }
}

impl Runner {
    async fn open_live(&self, place: &AgentPlace, job: LiveJob) -> Result<Opened, Refusal> {
        let (program, conversation) = (job.choice.program, job.conversation.id);
        check_terminal(program).map_err(|error| unusable(&error))?;
        self.check_company(program).await?;
        let agent = agent_of(program).map_err(|error| unusable(&error))?;
        let place = &agent.place(self, place).await?;
        let own = OwnHome {
            folders: Folders::new(&self.data_dir, program),
            conversation,
        };
        let (home, care) = match agent.open(self, place, &job).await {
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
            self.describe_live(home, login.care.as_ref(), place, job)
                .await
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

    async fn describe_live(
        &self,
        mut home: AgentHome,
        care: &dyn Care,
        place: &AgentPlace,
        job: LiveJob,
    ) -> Result<Launch, Refusal> {
        let agent = agent_of(job.choice.program).map_err(|error| unusable(&error))?;
        let LiveStart {
            program,
            arguments,
            environment,
            network,
            task,
        } = describe(
            &job,
            place,
            &home.folder,
            &self.version_for(&job, place).await,
            care,
        )?;
        add_variables(&mut home, environment)?;
        agent.asks_the_user(self, &home, place).await?;
        if let Some(task) = task {
            let saved = spawn_blocking(move || task.save()).await.map_err(crashed)?;
            saved.map_err(|error| {
                Refusal::Home(HomeError::Unusable(format!("{NO_TASK}: {}.", error.kind())))
            })?;
        }
        let Network { hosts, model, .. } = network;
        // It writes, as one that works by itself does.
        let network = network_for(Rights::Write, &place.network, hosts, model);
        let limits = place.limits(Some(home), Access::Write, network);
        let arguments = arguments.into_iter().map(OsString::from).collect();
        Ok(self.launch(program, arguments, place, limits))
    }

    /// What the program says about its version, or nothing if that doesn't matter or if it
    /// doesn't say it.
    async fn version_for(&self, job: &LiveJob, place: &AgentPlace) -> String {
        let program = job.choice.program;
        if !agent_of(program).is_ok_and(|agent| agent.needs_version(job)) {
            return String::new();
        }
        let stop = CancellationToken::new();
        let answer = self.ask_program(program, &["--version"], place, None, &stop);
        answer.await.and_then(Answer::whole).unwrap_or_default()
    }
}

fn describe(
    job: &LiveJob,
    place: &AgentPlace,
    home: &Path,
    version: &str,
    care: &dyn Care,
) -> Result<LiveStart, Refusal> {
    let places = Places {
        folder: place.folder.clone(),
        home: home.into(),
        temp: place.temp.clone(),
    };
    live_start(job, &places, version, care.local()).map_err(|error| unusable(&error))
}

pub(in crate::agent) fn unusable(error: &LiveError) -> Refusal {
    Refusal::Home(HomeError::Unusable(error.to_string()))
}

struct Login {
    care: Box<dyn Care>,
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
        let verdict = self.care.verdict().await;
        verdict.failure().map(|why| format!("{why}."))
    }

    async fn finish(self: Box<Self>) -> Option<String> {
        let finished = self.care.finish().await;
        let text = finished.verdict.text(finished.was_renewed);
        self.own.delete_unused().await;
        with_left(&self.about_left, text)
    }
}
