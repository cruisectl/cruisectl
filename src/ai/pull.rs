//! Lets the Ollama on this computer download a model. Only for a model to which the user has
//! said yes.

use std::collections::HashMap;
use std::time::Duration;

use reqwest::Method;
use serde::Deserialize;
use serde_json::json;

use super::local::{
    LocalError, LocalModel, OLLAMA_PORT, ask, check_name, look_for_agent_with, request,
};
use super::local_answer::{Object, Plain};
use super::version::Version;
use crate::clean::clean_start;
use crate::http::web::{Failure, Web};

#[cfg(test)]
#[path = "pull_tests.rs"]
mod tests;

/// The first one that knows the names which agents use for a model.
const OLDEST: Version = Version(0, 18, 0);
/// What an Ollama says that somebody has built without a version.
const NO_VERSION: Version = Version(0, 0, 0);
/// While it downloads, Ollama says something all the time. But it checks the whole file
/// without a word, and that can be a big one on a slow disk.
const QUIET: Duration = Duration::from_secs(30 * 60);
/// A model has a few files.
const MOST_FILES: usize = 1000;
/// In characters.
const MOST_REASON: usize = 300;

/// The Ollama of this computer.
pub struct LocalOllama {
    web: Web,
    port: u16,
}

/// How far a download is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PullStep {
    /// In bytes. An earlier try counts too.
    Loading { done: u64, total: u64 },
    /// All of it is here, and Ollama checks it.
    Checking,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PullError {
    #[error(transparent)]
    Local(#[from] LocalError),
    /// The reason is in the words of Ollama.
    #[error(
        "Ollama couldn't download {name}: {why}\nOnce that is solved, try again: the download \
         goes on where it stopped."
    )]
    Refused { name: String, why: String },
    #[error(
        "Ollama stopped before it had all of {0}. Look if it still runs, then try again: the \
         download goes on where it stopped."
    )]
    Stopped(String),
}

/// One line about a download.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Said {
    status: Plain,
    error: Plain,
    /// The file that it is about.
    digest: Plain,
    total: Plain,
    completed: Plain,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Build {
    version: Plain,
}

impl LocalOllama {
    pub fn new() -> Result<Self, LocalError> {
        let web = Web::to_this_computer();
        let web = web.map_err(|error| LocalError::NoClient(error.to_string()))?;
        Ok(Self {
            web,
            port: OLLAMA_PORT,
        })
    }

    #[cfg(test)]
    pub(crate) fn of(web: Web) -> Self {
        Self {
            web,
            port: OLLAMA_PORT,
        }
    }

    /// Fails if it doesn't run or is too old for agents, so that nobody downloads a model in
    /// vain. `name` is a model that they could use.
    pub async fn check(&self, name: &str) -> Result<(), LocalError> {
        let unclear = || LocalError::Unclear("its version".into());
        let reply = ask(&self.web, self.port, Method::GET, "/api/version", None).await;
        let reply = reply.map_err(|failure| match failure {
            Failure::Offline => LocalError::Off(self.port),
            Failure::TooLate => LocalError::Slow,
            _ => unclear(),
        })?;
        let build = serde_json::from_slice::<Object<Build>>(&reply.body);
        let Object(build) = build.map_err(|_| unclear())?;
        match build.version.text().and_then(Version::find) {
            Some(version) if version == NO_VERSION || version >= OLDEST => Ok(()),
            Some(_) => Err(LocalError::Old(format!("{name}:local"))),
            None => Err(unclear()),
        }
    }

    /// The model as an agent would use it.
    pub async fn look(&self, name: &str) -> Result<LocalModel, LocalError> {
        look_for_agent_with(&self.web, self.port, name).await
    }

    /// Downloads the model, or what is missing of it. If nobody waits for this any more,
    /// Ollama stops too. `size` is what the user has been told, in bytes.
    pub async fn pull(
        &self,
        name: &str,
        size: u64,
        mut tell: impl FnMut(PullStep),
    ) -> Result<(), PullError> {
        check_name(name)?;
        let stopped = || PullError::Stopped(name.into());
        let body = json!({ "model": name });
        let request = request(self.port, Method::POST, "/api/pull", Some(body));
        let request = request.map_err(|_| stopped())?;
        let mut pull = Pull::default();
        let each = |line: &[u8]| {
            if let Some(step) = pull.read(line, size) {
                tell(step);
            }
        };
        let answered = self.web.lines(request, QUIET, each).await;
        if let Some(why) = pull.error {
            let name = name.into();
            return Err(PullError::Refused { name, why });
        }
        match answered {
            Ok(()) if pull.is_done => Ok(()),
            Err(Failure::Offline) => Err(LocalError::Off(self.port).into()),
            _ => Err(stopped()),
        }
    }
}

/// What has been said about a download so far.
#[derive(Default)]
struct Pull {
    /// How much there is of each file, and how big it is.
    files: HashMap<String, (u64, u64)>,
    is_done: bool,
    error: Option<String>,
}

impl Pull {
    fn read(&mut self, line: &[u8], size: u64) -> Option<PullStep> {
        let Object(said) = serde_json::from_slice::<Object<Said>>(line).ok()?;
        if let Some(why) = said.error.text() {
            self.error = Some(clean_start(&only_hosts(why), MOST_REASON));
            return None;
        }
        self.is_done = said.status.text() == Some("success");
        if let (Some(file), Some(total)) = (said.digest.text(), said.total.count()) {
            if self.files.len() < MOST_FILES || self.files.contains_key(file) {
                let done = said.completed.count().unwrap_or(0).min(total);
                self.files.insert(file.into(), (done, total));
            }
        } else if !self.files.is_empty() {
            return Some(PullStep::Checking);
        }
        let sum = |size: fn(&(u64, u64)) -> u64| {
            let sizes = self.files.values().map(size);
            sizes.fold(0, u64::saturating_add)
        };
        Some(PullStep::Loading {
            done: sum(|(done, _)| *done),
            total: sum(|(_, total)| *total).max(size),
        })
    }
}

/// Leaves only the name of the server of each address. The rest is long, and can be signed so
/// that whoever has it gets the file.
fn only_hosts(text: &str) -> String {
    const START: &str = "://";
    let is_end = |c: char| c.is_whitespace() || "\"'<>".contains(c);
    let (mut out, mut rest) = (String::new(), text);
    while let Some(at) = rest.find(START) {
        let (before, address) = rest.split_at(at + START.len());
        let end = address.find(is_end).unwrap_or(address.len());
        let (address, after) = address.split_at(end);
        let host = address.find(['/', '?', '#']).unwrap_or(address.len());
        out.push_str(before);
        out.push_str(&address[..host]);
        rest = after;
    }
    out + rest
}
