//! A model of Ollama on this computer, in place of a service.
//!
//! The agent gets no key and reaches no AI service. The way out of its sandbox takes
//! only questions to this one model, see [`Network::model`](crate::pty::Network::model).
//!
//! Ollama also has models that run on the internet, and any name can become one of them.
//! So it is asked before each start, and each question names the model in a way that
//! Ollama only takes for one on this computer.

use std::path::Path;

use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::command::key_from;
use super::service::{Online, Service};
use crate::agent::Runner;
use crate::agent::refusal::Refusal;
use crate::ai::local::{LocalModel, look_for_agent};
use crate::pty;

/// The service before the name of a model. `OpenCode` calls it the same.
pub(super) const OLLAMA: &str = "ollama";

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
                settings["plugins"] = json!([format!("-opencode.provider.{OLLAMA}")]);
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
        // Then `OpenCode` sums up in time. Ollama would cut off the beginning, with the
        // task, and say nothing.
        if let Some(tokens) = model.known_tokens() {
            about["limit"] = json!({ "context": tokens });
        }
        json!({
            "name": "Ollama",
            "package": "@opencode/ai/providers/openai-compatible",
            "settings": { "baseURL": format!("http://127.0.0.1:{port}/v1") },
            "models": { model.name.clone(): about },
        })
    }
}

impl Runner {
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
