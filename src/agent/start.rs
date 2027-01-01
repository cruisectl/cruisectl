//! Starts the program of an agent for a step, with a home and a copy of the login.

use std::ffi::OsString;
use std::io;
use std::sync::{Arc, PoisonError};

use tokio::task::{JoinError, spawn_blocking};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::about;
use super::agents::{Agent, Running, Step, agent_of, agent_programs};
use super::copy::StepCopy;
use super::former;
use super::home::{self, Folders, HomeError};
use super::keeper::{Keeper, Settled, settle};
use super::program::Call;
use super::refusal::Refusal;
use super::{AgentPlace, Rights, Runner, StepJob, steps};
use crate::ai;
use crate::domain::work::WorkId;
use crate::pty::{Access, AgentHome, LocalModel, Network, Piped};

/// What a program takes on its standard input, in bytes.
const MOST_INPUT: usize = 10_000_000;

const UNCHECKED: &str = "An agent was cut off earlier, and its login could not be checked. \
     cruisectl tries it again.";

/// What is known about the logins of agents while none of them runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Logins {
    /// What the user should know. It stays until they log in for agents again.
    pub about: Option<String>,
    /// Whether it helps to call [`Runner::settle_logins`] again later.
    pub is_open: bool,
}

impl Runner {
    pub(super) async fn start_agent(
        &self,
        work: &WorkId,
        place: &AgentPlace,
        job: &StepJob,
        step: Box<dyn Step>,
        stop: &CancellationToken,
    ) -> Result<(Piped, Box<dyn Running>), Refusal> {
        self.check_company(job.choice.program).await?;
        step.start(self, work, place, job, stop).await
    }

    /// Before anything of the program runs.
    pub(super) async fn check_company(&self, program: ai::Program) -> Result<(), Refusal> {
        let why = self.why_company_stops(program).await;
        why.map_or(Ok(()), |why| Err(Refusal::Company(why)))
    }

    /// Takes over or deletes the logins of steps that nobody ended, such as after a
    /// crash. Each step does that first, but the next one may never come. Says what the
    /// user should know about the login that counts, also from earlier. It can wait for
    /// the service.
    pub async fn settle_logins(&self, program: ai::Program) -> Logins {
        let folders = Folders::new(&self.data_dir, program);
        let steps = folders.steps.clone();
        // Without an answer, the next look says what is wrong.
        if let Ok(false) = spawn_blocking(move || steps.is_dir()).await {
            return Logins::default();
        }
        if agent_of(program).is_ok_and(|agent| !agent.renews_login()) {
            // Its keys are never renewed.
            let tidying = spawn_blocking(move || steps::tidy_up(&folders));
            if let Err(error) = tidying.await.map_err(io::Error::other).flatten() {
                tracing::warn!("could not tidy up after agents: {}", error.kind());
            }
            return Logins::default();
        }
        let (folders, settled) = match self.settle_left(program).await {
            Ok(settled) => settled,
            Err(refusal) => {
                tracing::warn!("the logins of earlier steps could not be settled: {refusal}");
                return Logins {
                    about: Some(refusal.to_string()),
                    is_open: true,
                };
            }
        };
        let reading = spawn_blocking(move || {
            let _all = folders.lock()?;
            about::read(&folders)
        });
        let about = match reading.await.map_err(io::Error::other).flatten() {
            Ok(None) if settled.is_open => Some(UNCHECKED.into()),
            Ok(about) => about.map(|about| about.text().into()),
            Err(error) => {
                let kind = error.kind();
                Some(format!(
                    "What is known about the login of the agents can't be read: {kind}. If \
                     agents can't log in any more, log in for them again."
                ))
            }
        };
        let is_open = settled.is_open;
        Logins { about, is_open }
    }

    /// The same for every program. Those with a key come first, since a service has to be
    /// asked about the others.
    pub async fn settle_all_logins(&self) -> Logins {
        let data_dir = self.data_dir.clone();
        if let Err(error) = spawn_blocking(move || former::delete_left(&data_dir)).await {
            tracing::warn!("could not look for former agents: {error}");
        }
        let renews = |program: &ai::Program| agent_of(*program).is_ok_and(Agent::renews_login);
        let (renewed, keys): (Vec<_>, Vec<_>) = agent_programs().partition(renews);
        let mut all = Logins::default();
        for program in keys.into_iter().chain(renewed) {
            let logins = self.settle_logins(program).await;
            let about = all.about.into_iter().chain(logins.about);
            let about: Vec<_> = about.collect();
            all = Logins {
                about: (!about.is_empty()).then(|| about.join(" ")),
                is_open: all.is_open || logins.is_open,
            };
        }
        all
    }

    async fn settle_left(&self, program: ai::Program) -> Result<(Folders, Settled), Refusal> {
        let data_dir = self.data_dir.clone();
        let looking = spawn_blocking(move || {
            let folders = home::prepare(&data_dir, program)?;
            let left = StepCopy::left(&folders)?;
            Ok((folders, left))
        });
        let (folders, left) = looking.await.map_err(crashed)?.map_err(Refusal::Home)?;
        let settled = settle(left, &self.registry, &self.seen).await;
        if let Some(about) = settled.about {
            let left = &self.about_left;
            let mut left = left.lock().unwrap_or_else(PoisonError::into_inner);
            *left = Some(about.or_more_urgent(*left));
        }
        Ok((folders, settled))
    }

    pub(super) async fn open_home(
        &self,
        work: &WorkId,
        program: ai::Program,
        conversation: Uuid,
    ) -> Result<(AgentHome, StepCopy), Refusal> {
        let (folders, _) = self.settle_left(program).await?;
        let work = *work;
        let reads_of_company = self.company_reads(program);
        let seen = self.seen.clone();
        let opening = spawn_blocking(move || {
            // What a company has set counts for an agent as well. It can read all of it,
            // like each user of the computer, so a key in there is no secret.
            let reads = reads_of_company().map_err(Refusal::Company)?;
            let opened = home::open(&folders, &work, conversation);
            let (mut home, copy, logins) = opened.map_err(Refusal::Home)?;
            home.reads = reads;
            let mut seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
            seen.add(logins);
            drop(seen);
            Ok::<_, Refusal>((home, copy))
        });
        let (home, copy) = opening.await.map_err(crashed)??;
        if copy.is_new {
            // What was to be told is about the login before.
            let about = &self.about_left;
            about.lock().unwrap_or_else(PoisonError::into_inner).take();
        }
        Ok((home, copy))
    }

    pub(super) fn keeper(&self, copy: StepCopy) -> Keeper {
        let (registry, seen) = (Arc::clone(&self.registry), Arc::clone(&self.seen));
        Keeper::new(copy, registry, seen, self.pause)
    }

    pub(super) async fn start_in(
        &self,
        mut home: AgentHome,
        place: &AgentPlace,
        job: &StepJob,
        call: Call,
    ) -> Result<Piped, Refusal> {
        let Call {
            program,
            arguments,
            environment,
            input,
            hosts,
            model,
        } = call;
        if input.len() > MOST_INPUT {
            return Err(Refusal::TooLarge);
        }
        add_variables(&mut home, environment)?;
        let args = arguments.into_iter().map(OsString::from).collect();
        let access = match job.rights {
            Rights::Read => Access::Read,
            Rights::Try => Access::WriteFiles,
            Rights::Write => Access::Write,
        };
        let hosts = hosts.iter().copied().map(String::from).collect();
        let network = network_for(job.rights, &place.network, hosts, model);
        let limits = place.limits(Some(home), access, network);
        let launch = self.launch(program, args, place, limits);
        self.start(move || Ok((launch, input.into_bytes()))).await
    }
}

/// What an agent with these rights reaches: the `hosts` and the `model` of its own service, and
/// what it may have of the repo's.
pub(super) fn network_for(
    rights: Rights,
    repo: &Network,
    mut hosts: Vec<String>,
    model: Option<LocalModel>,
) -> Network {
    if rights != Rights::Read {
        hosts.extend_from_slice(&repo.hosts);
    }
    // The app that it tries can need it, such as for a database. If it is the one of the
    // agent's own model, only that model is there. All of the server would be too much,
    // because it can also run models elsewhere.
    let of_model = model.as_ref().map(|model| model.port);
    let local_port = repo.local_port.filter(|port| Some(*port) != of_model);
    Network {
        hosts,
        local_port: local_port.filter(|_| rights == Rights::Try),
        model,
        open_localhost: repo.open_localhost && rights != Rights::Read,
    }
}

/// Those that the program gets besides the usual ones.
pub(super) fn add_variables(
    home: &mut AgentHome,
    variables: Vec<(&'static str, OsString)>,
) -> Result<(), Refusal> {
    for (name, value) in variables {
        let value = value.into_string().map_err(|_| {
            let why = "The folder for the data of cruisectl has a name that isn't text.";
            Refusal::Home(HomeError::Unusable(why.into()))
        })?;
        home.variables.push((name.into(), value));
    }
    Ok(())
}

pub(super) fn crashed(error: JoinError) -> Refusal {
    Refusal::Start(io::Error::other(error).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_only_reads_reaches_nothing_of_the_repo() {
        let repo = Network {
            hosts: vec!["packages.example".into()],
            local_port: Some(5432),
            model: None,
            open_localhost: true,
        };
        let own = || vec!["ai.example".to_owned()];
        let only_own = Network {
            hosts: own(),
            ..Network::default()
        };
        assert_eq!(network_for(Rights::Read, &repo, own(), None), only_own);
        for (rights, local_port) in [(Rights::Write, None), (Rights::Try, Some(5432))] {
            let expected = Network {
                hosts: vec!["ai.example".into(), "packages.example".into()],
                local_port,
                ..repo.clone()
            };
            assert_eq!(network_for(rights, &repo, own(), None), expected);
        }
    }
}
