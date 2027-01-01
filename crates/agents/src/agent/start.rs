//! Starts the program of an agent for a step, with a home and a copy of the login.

use std::ffi::OsString;
use std::io;
use std::sync::{Arc, PoisonError};

use tokio::task::{JoinError, spawn_blocking};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::agents::{Running, Step, agent_programs};
use super::copy::StepCopy;
use super::former;
use super::home::{self, Folders, HomeError};
use super::keeper::Keeper;
use super::program::Call;
use super::refusal::Refusal;
use super::{AgentPlace, Rights, Runner, StepJob, steps};
use crate::ai;
use crate::domain::work::WorkId;
use crate::pty::{Access, AgentHome, LocalModel, Network, Piped};

/// What a program takes on its standard input, in bytes.
const MOST_INPUT: usize = 10_000_000;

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

    /// Deletes the logins of steps that nobody ended, such as after a crash. Each step does
    /// that first, but the next one may never come.
    pub async fn settle_logins(&self, program: ai::Program) {
        let folders = Folders::new(&self.data_dir, program);
        let tidying = spawn_blocking(move || {
            if !folders.steps.is_dir() {
                return Ok(());
            }
            steps::tidy_up(&folders)
        });
        if let Err(error) = tidying.await.map_err(io::Error::other).flatten() {
            tracing::warn!("could not tidy up after agents: {}", error.kind());
        }
    }

    /// The same for every program.
    pub async fn settle_all_logins(&self) {
        let data_dir = self.data_dir.clone();
        if let Err(error) = spawn_blocking(move || former::delete_left(&data_dir)).await {
            tracing::warn!("could not look for former agents: {error}");
        }
        for program in agent_programs() {
            self.settle_logins(program).await;
        }
    }

    /// This can wait for a login that is renewed. If it is stopped meanwhile, no agent may start.
    pub(super) async fn open_home(
        &self,
        work: &WorkId,
        program: ai::Program,
        conversation: Uuid,
        stop: &CancellationToken,
    ) -> Result<(AgentHome, StepCopy), Refusal> {
        tokio::select! {
            () = stop.cancelled() => Err(Refusal::Stopped),
            opened = self.open_renewed(work, program, conversation) => opened,
        }
    }

    async fn open_renewed(
        &self,
        work: &WorkId,
        program: ai::Program,
        conversation: Uuid,
    ) -> Result<(AgentHome, StepCopy), Refusal> {
        let data_dir = self.data_dir.clone();
        let preparing = spawn_blocking(move || home::prepare(&data_dir, program));
        let folders = preparing.await.map_err(crashed)?.map_err(Refusal::Home)?;
        let renewed = self.renewer.renew_before(&folders).await;
        renewed.map_err(Refusal::Home)?;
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
        opening.await.map_err(crashed)?
    }

    pub(super) fn keeper(&self, copy: StepCopy) -> Keeper {
        let (renewer, seen) = (self.renewer.clone(), Arc::clone(&self.seen));
        Keeper::new(copy, renewer, seen, self.pause)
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
