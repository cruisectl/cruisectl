//! A model of Ollama on this computer, in place of a service.
//!
//! The agent gets no key and reaches no AI service. The way out of its sandbox takes
//! only questions to this one model, see [`Network::model`](crate::pty::Network::model).
//!
//! Ollama also has models that run on the internet, and any name can become one of them.
//! So it is asked before each start, and each question names the model in a way that
//! Ollama only takes for one on this computer.

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::{Instant, sleep};
use tokio_util::sync::CancellationToken;

use super::command::key_from;
use super::service::{Online, Service};
use crate::agent::Runner;
use crate::agent::refusal::Refusal;
use crate::ai::Program;
use crate::ai::local::{LocalError, LocalModel, look_for_agent};
use crate::pty;

/// The service before the name of a model. `OpenCode` calls it the same.
pub(super) const OLLAMA: &str = "ollama";
/// How long `OpenCode` waits until an answer begins, in milliseconds. Ollama first loads the
/// model and reads the whole question. By itself, `OpenCode` would give up after 5 minutes and
/// ask the same again, so a slow computer would never answer. The way out of the sandbox
/// gives up after the same time.
const UNTIL_FIRST_WORD: u32 = 15 * 60 * 1000;
/// Before Ollama is asked again whether it is there.
const PAUSE: Duration = Duration::from_secs(1);

/// How long an agent may be silent before it counts as stalled. It waits so long for the first
/// word as said above, and it says nothing before a part of the answer is done.
const QUIET: Duration = Duration::from_secs(45 * 60);

/// The name that Ollama has for this model of the settings, if the agent uses one on this
/// computer.
pub fn local_model<'a>(agent: &str, model: Option<&'a str>) -> Option<&'a str> {
    let model = model.filter(|_| agent == Program::OpenCode.command())?;
    let (service, name) = model.split_once('/')?;
    (service == OLLAMA && !name.is_empty()).then_some(name)
}

/// How long this agent may be silent, if it needs more patience than one with a service.
pub fn quiet_here(agent: &str, model: Option<&str>) -> Option<Duration> {
    local_model(agent, model).map(|_| QUIET)
}

/// Where the model of one start runs. Only [`Runner::find_source`] makes a local one.
#[derive(Clone, Debug)]
pub(in crate::agent) enum Source {
    Online(Online),
    Local(Local),
}

/// A model on this computer, as Ollama has described it for this start.
#[derive(Clone, Debug)]
pub(in crate::agent) struct Local {
    port: u16,
    model: LocalModel,
}

impl Source {
    /// The provider before the name of the model.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Online(service) => service.name,
            Self::Local(_) => OLLAMA,
        }
    }

    pub fn hosts(&self) -> &'static [&'static str] {
        match self {
            Self::Online(service) => service.hosts,
            Self::Local(_) => &[],
        }
    }

    /// What the sandbox has to let through.
    pub fn model(&self) -> Option<pty::LocalModel> {
        match self {
            Self::Online(_) => None,
            Self::Local(local) => Some(pty::LocalModel {
                port: local.port,
                name: local.model.name_here(),
            }),
        }
    }

    /// The settings with what `OpenCode` has to know about the provider.
    pub fn add_to(&self, mut settings: Value, home: &Path) -> Value {
        let provider = match self {
            Self::Online(_) => json!({ "settings": key_from(home) }),
            Self::Local(local) => {
                // By itself it would ask Ollama for all models and take those in place of
                // the one that we describe, with their usual names.
                let without = format!("-opencode.provider.{OLLAMA}");
                match settings["plugins"].as_array_mut() {
                    Some(plugins) => plugins.push(without.into()),
                    None => settings["plugins"] = json!([without]),
                }
                local.provider()
            }
        };
        settings["providers"] = json!({ self.name(): provider });
        settings
    }
}

impl Local {
    /// It has only this one model. No picture gets through to it, so it takes only text.
    fn provider(&self) -> Value {
        let Self { port, model } = self;
        let mut about = json!({
            "modelID": model.name_here(),
            "capabilities": { "tools": true, "input": ["text"], "output": ["text"] },
        });
        // `OpenCode` sums up before the conversation is longer than that. If Ollama gives the
        // model fewer, it still cuts off the beginning, with the task, and says nothing.
        if let Some(tokens) = model.known_tokens() {
            about["limit"] = json!({ "context": tokens });
        }
        json!({
            "name": "Ollama",
            "package": "@opencode/ai/providers/openai-compatible",
            "settings": {
                "baseURL": format!("http://127.0.0.1:{port}/v1"),
                "headerTimeout": UNTIL_FIRST_WORD,
            },
            "models": { model.name.clone(): about },
        })
    }
}

impl Runner {
    /// Like [`Runner::find_source`], for a step. Ollama can be starting just now, or getting
    /// an update, and the next try of a step would come at once.
    pub(super) async fn wait_for_source(
        &self,
        service: &Service,
        stop: &CancellationToken,
    ) -> Result<Source, Refusal> {
        let end = Instant::now() + self.ollama_wait;
        loop {
            let found = self.find_source(service, stop).await;
            let is_off = matches!(found, Err(Refusal::Local(LocalError::Off(_))));
            if !is_off || Instant::now() >= end {
                return found;
            }
            // After a stop, the next look ends at once.
            let _ = stop.run_until_cancelled(sleep(PAUSE)).await;
        }
    }

    /// Looks where the model runs, before each start: since the last one, its name can
    /// have become the one of another model.
    pub(super) async fn find_source(
        &self,
        service: &Service,
        stop: &CancellationToken,
    ) -> Result<Source, Refusal> {
        let name = match service {
            Service::Online(service) => return Ok(Source::Online(*service)),
            Service::Local(name) => name,
        };
        let port = self.ollama;
        let looking = stop.run_until_cancelled(look_for_agent(port, name));
        let model = looking.await.ok_or(Refusal::Stopped)?;
        let model = model.map_err(Refusal::Local)?;
        if !model.has_tools {
            return Err(Refusal::NoTools(model.name));
        }
        Ok(Source::Local(Local { port, model }))
    }
}

#[cfg(test)]
impl Local {
    pub fn made_up(model: LocalModel) -> Self {
        let port = crate::ai::local::OLLAMA_PORT;
        Self { port, model }
    }
}
