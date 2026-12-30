//! What belongs to Copilot besides the file that the user starts.
//!
//! The sandbox shows only the one file of a program. The one of npm needs other packages, which
//! are around its own.

use std::path::Path;

use tokio::task::spawn_blocking;

use super::live::unusable;
use crate::agent::refusal::Refusal;
use crate::agent::start::crashed;
use crate::agent::{AgentPlace, Runner};
use crate::ai::{Environment, Program};
use crate::config::holds_logins;

/// What npm installs. The program itself is in another package of `@github`.
const OF_NPM: &str = "node_modules/@github/copilot/npm-loader.js";
/// It also needs this one. npm puts it into the folder of Copilot, or beside `@github` if that
/// is installed for one project.
const LIBC: &str = "detect-libc";

pub(super) const HIDDEN: &str = "An agent can't see all that Copilot needs, so it didn't start. \
    Install GitHub Copilot CLI with the installer of GitHub, or name the folders with Copilot \
    and Node.js in `tools` in your settings.";

impl Runner {
    /// The same place, in which the agent can also read all that belongs to its program.
    pub(super) async fn place_of_copilot(&self, place: &AgentPlace) -> Result<AgentPlace, Refusal> {
        let place = place.clone();
        let env = place.env(&self.env).into_iter();
        let env = env.map(|(name, value)| (name.into(), value.into()));
        let env: Environment = env.collect();
        let looking = spawn_blocking(move || with_packages(place, &env));
        looking
            .await
            .map_err(crashed)?
            .ok_or_else(|| unusable(HIDDEN))
    }
}

/// `None` if the agent would see a login beside them.
fn with_packages(mut place: AgentPlace, env: &Environment) -> Option<AgentPlace> {
    let file = env.find(Program::Copilot.command());
    // Without the program, the start says that it is missing.
    let file = file.and_then(|file| file.canonicalize().ok());
    if let Some(file) = file.filter(|file| file.ends_with(OF_NPM)) {
        let packages = file.ancestors().nth(2)?;
        let is_shown = |folder: &Path| folder.canonicalize().is_ok_and(|f| file.starts_with(f));
        let home = env.folder("HOME", "");
        if !holds_logins(packages, &home) {
            let libc = packages.with_file_name(LIBC);
            let is_beside = libc.is_dir() && !holds_logins(&libc, &home);
            place.reads.push(packages.into());
            place.reads.extend(is_beside.then_some(libc));
        } else if !place.tools.iter().any(|folder| is_shown(folder)) {
            return None;
        }
    }
    Some(place)
}
