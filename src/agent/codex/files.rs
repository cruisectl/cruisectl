//! What belongs to Codex besides the program itself.
//!
//! The sandbox shows only the one file of a program. But with most models, Codex runs its
//! commands through a second program beside it. Where that is missing, no command works, and
//! the user isn't told.

use std::path::{Path, PathBuf};

use tokio::task::spawn_blocking;

use crate::agent::refusal::Refusal;
use crate::agent::start::crashed;
use crate::agent::{AgentPlace, Runner};
use crate::ai::{Environment, Program};
use crate::config::holds_logins;

/// Runs the commands of the model.
const HELPER: &str = "codex-code-mode-host";
/// At the top of each release.
const RELEASE: &str = "codex-package.json";
/// What npm installs. It starts a release that is in another package of `@openai`.
const OF_NPM: &str = "node_modules/@openai/codex/bin/codex.js";

pub(super) const HIDDEN: &str = "An agent can't see all that Codex needs, so it didn't start. \
    Install Codex with the installer of OpenAI, or name the folders with Codex and Node.js in \
    `tools` in your settings.";

impl Runner {
    /// The same place, in which the agent can also read all that belongs to its program.
    pub(in crate::agent) async fn place_for(
        &self,
        program: Program,
        place: &AgentPlace,
    ) -> Result<AgentPlace, Refusal> {
        let place = place.clone();
        if program != Program::Codex {
            return Ok(place);
        }
        let env = place.env(&self.env).into_iter();
        let env = env.map(|(name, value)| (name.into(), value.into()));
        let env: Environment = env.collect();
        let looking = spawn_blocking(move || with_release(place, &env));
        let place = looking.await.map_err(crashed)?;
        place.ok_or_else(|| super::live::unusable(HIDDEN))
    }
}

/// `None` if the agent would not see all of it.
fn with_release(mut place: AgentPlace, env: &Environment) -> Option<AgentPlace> {
    let file = env.find(Program::Codex.command());
    let Some(file) = file.and_then(|file| file.canonicalize().ok()) else {
        // The start says that the program is missing.
        return Some(place);
    };
    let home = env.folder("HOME", "");
    let release = release(&file).filter(|release| !holds_logins(release, &home));
    place.reads.extend(release.map(Path::to_path_buf));
    let helper = file.with_file_name(HELPER);
    let is_shown = |folder: &PathBuf| folder.canonicalize().is_ok_and(|f| helper.starts_with(f));
    let mut shown = place.reads.iter().chain(&place.tools);
    let is_shown = helper.starts_with("/usr") || shown.any(is_shown);
    // Codex says itself what is missing of the packages of npm.
    let is_whole = file.ends_with(OF_NPM) || helper.is_file() && is_shown;
    is_whole.then_some(place)
}

/// The folder with all of it, which is only of `OpenAI`.
fn release(file: &Path) -> Option<&Path> {
    if file.ends_with(OF_NPM) {
        return file.ancestors().nth(3);
    }
    let bin = file.parent().filter(|folder| folder.ends_with("bin"))?;
    let release = bin.parent()?;
    release.join(RELEASE).is_file().then_some(release)
}
