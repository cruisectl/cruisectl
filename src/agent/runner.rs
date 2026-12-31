//! Where an agent works, and who lets it.

use std::env::{join_paths, split_paths};
use std::num::NonZeroU64;
use std::path::PathBuf;

use async_trait::async_trait;
use tokio_util::sync::CancellationToken;

use super::{AgentEnd, StepJob};
use crate::ai::Program;
use crate::domain::work::{AgentNow, WorkId};
use crate::git::AgentGit;
use crate::pty::{Access, AgentHome, Limits, Network};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentPlace {
    /// The folder with the files of the work.
    pub folder: PathBuf,
    /// The Git folder of the agent, which it finds there in place of the user's.
    pub git: PathBuf,
    /// Folders that it finds empty, such as those of submodules.
    pub covered: Vec<PathBuf>,
    /// What else the agent may read.
    pub reads: Vec<PathBuf>,
    /// Folders with programs of the user, which it can read and run. They come from the
    /// settings of the user, never from the repo.
    pub tools: Vec<PathBuf>,
    /// An existing folder for this step. What an agent leaves there, the next
    /// one in it can read.
    pub temp: PathBuf,
    /// What tests may reach: servers with packages, and a port of this computer. An
    /// agent that may change files gets the servers as well, besides its service, and one
    /// that tries out the app gets both. It comes from the settings of the user, never from
    /// the repo.
    pub network: Network,
    /// What this story has for itself, such as a port, see
    /// [`crate::git::WorkFolders::own_variables`].
    pub variables: Vec<(String, String)>,
    /// How much memory may be taken, in bytes, if the user has set it for the repo.
    pub most_memory: Option<u64>,
    /// Nobody works there, and all of it is deleted after the step.
    pub is_copy: bool,
}

impl AgentPlace {
    /// Nothing can be reached from there.
    pub fn new(git: &AgentGit, temp: PathBuf) -> Self {
        Self {
            folder: git.folder.clone(),
            git: git.git.clone(),
            covered: git.submodules.clone(),
            reads: git.reads.clone(),
            tools: Vec::new(),
            temp,
            network: Network::default(),
            variables: Vec::new(),
            most_memory: None,
            is_copy: false,
        }
    }

    /// The variables of the user, with these programs before all others.
    pub(super) fn env(&self, all: &[(String, String)]) -> Vec<(String, String)> {
        let mut all = all.to_vec();
        for (_, value) in all.iter_mut().filter(|(name, _)| name == "PATH") {
            let known: Vec<PathBuf> = split_paths(value.as_str()).collect();
            let bins = self.tools.iter().map(|folder| {
                let is_bin = folder.ends_with("bin");
                if is_bin {
                    folder.clone()
                } else {
                    folder.join("bin")
                }
            });
            let new = bins.filter(|folder| folder.is_dir() && !known.contains(folder));
            let path = join_paths(new.chain(known.iter().cloned()));
            // One with a colon in its name can't be a part of it.
            if let Some(path) = path.ok().and_then(|path| path.into_string().ok()) {
                *value = path;
            }
        }
        all
    }

    /// For the sandbox. The temporary folder and the home can always be changed.
    pub(crate) fn limits(
        &self,
        home: Option<AgentHome>,
        access: Access,
        network: Network,
    ) -> Limits {
        Limits::Agent {
            folder: self.folder.clone(),
            git: self.git.clone(),
            access,
            covered: self.covered.clone(),
            reads: [&*self.reads, &self.tools].concat(),
            home: home.map(Box::new),
            temp: self.temp.clone(),
            network,
            most_memory: self.most_memory.and_then(NonZeroU64::new),
        }
    }
}

/// Where something new about an agent comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// Its program has told something, so that is alive.
    Line,
    /// We have counted on by ourselves, while the program said nothing.
    Count,
}

/// Hears what an agent does while it runs.
pub type Tell<'a> = &'a (dyn Fn(AgentNow, News) + Send + Sync);

/// Runs an agent for one step.
#[async_trait]
pub trait StepRunner: Send + Sync {
    /// Why no agent may start with what a company has set for this program on this
    /// computer. Made-up ones know no company.
    async fn why_company_stops(&self, _program: Program) -> Option<String> {
        None
    }

    /// Why this program can't work by itself on this computer, as a sentence. `tries_app` is
    /// whether it would also start an app. Made-up ones know no computer.
    fn works_alone(&self, _program: Program, _tries_app: bool) -> Result<(), String> {
        Ok(())
    }

    /// Ends only when nothing of the agent runs any more, also after `stop`. What it says never
    /// has its login in it. `tell` hears each time that there is something new.
    async fn run(
        &self,
        work: &WorkId,
        place: &AgentPlace,
        job: StepJob,
        stop: CancellationToken,
        tell: Tell<'_>,
    ) -> AgentEnd;
}
