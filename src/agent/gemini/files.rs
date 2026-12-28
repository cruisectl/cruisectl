//! What belongs to Gemini CLI besides the file that the user starts.
//!
//! The sandbox shows only the one file of a program, and that one loads many others beside it.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use tokio::task::spawn_blocking;

use super::live::unusable;
use crate::agent::refusal::Refusal;
use crate::agent::start::crashed;
use crate::agent::{AgentPlace, Runner};
use crate::ai::{Environment, Program};
use crate::config::holds_logins;

/// What npm installs, also for Homebrew.
const OF_NPM: &str = "node_modules/@google/gemini-cli/bundle/gemini.js";

pub(super) const HIDDEN: &str = "An agent can't see all that Gemini CLI needs, so it didn't \
    start. Install Gemini CLI with npm, or name the folders with Gemini CLI and Node.js in \
    `tools` in your settings.";

const VARIABLES: &str = "The work folder has a file `.gemini/.env`, or a `.gemini` that is no \
    folder. That could change what Gemini CLI does, so the agent didn't start. Remove it, or \
    choose another AI program.";

impl Runner {
    /// The same place, in which the agent can also read all that belongs to its program.
    pub(super) async fn place_of_gemini(&self, place: &AgentPlace) -> Result<AgentPlace, Refusal> {
        let place = place.clone();
        let env = place.env(&self.env).into_iter();
        let env = env.map(|(name, value)| (name.into(), value.into()));
        let env: Environment = env.collect();
        let looking = spawn_blocking(move || with_package(place, &env));
        let place = looking.await.map_err(crashed)?;
        place.ok_or_else(|| unusable(HIDDEN))
    }
}

/// In a folder with trust, Gemini CLI takes all variables from this file, whatever our settings
/// say. One of them could change what it is told, or which rules count. A step has no trust in
/// it, so for a step this only matters if a later version forgets that.
pub(super) async fn check_folder(place: &AgentPlace) -> Result<(), Refusal> {
    let own = place.folder.join(".gemini");
    let looking = spawn_blocking(move || {
        let is_there = |file: &Path| match file.symlink_metadata() {
            Err(error) => error.kind() != ErrorKind::NotFound,
            Ok(_) => true,
        };
        // A link could lead to another folder in the sandbox than here.
        let is_folder = own.symlink_metadata().is_ok_and(|about| about.is_dir());
        is_there(&own) && (!is_folder || is_there(&own.join(".env")))
    });
    if looking.await.map_err(crashed)? {
        return Err(unusable(VARIABLES));
    }
    Ok(())
}

/// `None` if the agent would not see all of it.
fn with_package(mut place: AgentPlace, env: &Environment) -> Option<AgentPlace> {
    let file = env.find(Program::Gemini.command());
    let Some(file) = file.and_then(|file| file.canonicalize().ok()) else {
        // The start says that the program is missing.
        return Some(place);
    };
    let package = file.ancestors().nth(2).filter(|_| file.ends_with(OF_NPM));
    let package = package.filter(|package| !holds_logins(package, &env.folder("HOME", "")));
    place.reads.extend(package.map(Into::into));
    let is_shown = |folder: &PathBuf| folder.canonicalize().is_ok_and(|f| file.starts_with(f));
    let is_whole = file.starts_with("/usr") || place.reads.iter().chain(&place.tools).any(is_shown);
    is_whole.then_some(place)
}
