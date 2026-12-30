//! What a program does in another way than we asked for, so that its step ends at once.

use std::path::{Component, Path, PathBuf};

use super::{AgentPlace, Rights, StepJob};

/// Why a step ended for it, and what helps.
pub(super) struct Strange {
    /// Without a full stop, for a question of the work.
    pub why: String,
    rest: String,
}

impl Strange {
    pub fn new(program: &str, why: String) -> Self {
        let rest = format!(
            ", and cruisectl doesn't allow that in this step. Update cruisectl. If that doesn't \
             help, ask whoever manages {program} on this computer."
        );
        Self { why, rest }
    }

    pub fn used(program: &str, tool: &str) -> Self {
        Self::new(program, format!("{program} used the tool \"{tool}\""))
    }

    /// An agent that writes itself a script to try the app does it. No other version of
    /// anything helps against that.
    pub fn changed_a_file(program: &str) -> Self {
        Self {
            why: format!("{program} changed a file, but in this step it only tries the app"),
            rest: ". It was a copy, so your work is as before. Let another program do this step, \
                   for example with `reviewer = \"claude\"` in the settings of the repo."
                .into(),
        }
    }

    pub fn words(&self) -> String {
        format!("{}{}", self.why, self.rest)
    }
}

/// What the tools of an agent may not change in a step, for programs that always have some that
/// could.
///
/// In a step that only reads, the sandbox prevents it, so something is wrong if it worked. One
/// that tries the app has a copy that it can write to, but no program gets a tool for that there.
pub(super) struct Fixed {
    rights: Rights,
    folders: Vec<PathBuf>,
}

impl Fixed {
    pub fn of(job: &StepJob, place: &AgentPlace) -> Self {
        let folders = match job.rights {
            Rights::Read | Rights::Try => vec![place.folder.clone(), place.git.clone()],
            Rights::Write => Vec::new(),
        };
        Self {
            rights: job.rights,
            folders,
        }
    }

    /// What is wrong if this tool has changed the file at this path. A note in the temporary
    /// folder of the agent is fine. Without a whole path, nobody knows where the file is.
    pub fn changed(&self, program: &str, tool: &str, path: Option<&str>) -> Option<Strange> {
        let is_elsewhere = path.map(Path::new).is_some_and(|path| {
            path.is_absolute()
                && !path.components().any(|part| part == Component::ParentDir)
                && !self.folders.iter().any(|folder| path.starts_with(folder))
        });
        match self.rights {
            Rights::Write => None,
            _ if is_elsewhere => None,
            Rights::Try => Some(Strange::changed_a_file(program)),
            Rights::Read => Some(Strange::used(program, tool)),
        }
    }
}
