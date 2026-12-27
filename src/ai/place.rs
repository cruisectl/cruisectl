//! Where a text for a model of Ollama really goes.
//!
//! Ollama hands on the texts for some of its models to the internet, and `OpenCode` can't
//! tell. So Ollama is asked before the user is, and once more before each text.

use async_trait::async_trait;
use reqwest::Url;
use serde_json::Value;

use super::address::shown;
use super::local::{LocalError, LocalModel, OLLAMA_PORT, look_at};
use super::services::Service;

/// Who to ask about a model, so that a test can have a made-up Ollama.
#[async_trait]
pub trait Models: Send + Sync {
    /// Asks the Ollama at this port of 127.0.0.1.
    async fn look_at(&self, port: u16, name: &str) -> Result<LocalModel, LocalError>;
}

pub struct Ollama;

#[async_trait]
impl Models for Ollama {
    async fn look_at(&self, port: u16, name: &str) -> Result<LocalModel, LocalError> {
        look_at(port, name).await
    }
}

/// Where a model of Ollama runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// On this computer, says Ollama.
    Here { model: String },
    /// Ollama hands on the texts to this host.
    Elsewhere { model: String, host: String },
    /// The Ollama itself isn't on this computer, and nobody asks it.
    OtherServer { model: String },
    /// Nobody can say. The reason is whole sentences.
    Unknown { model: String, why: String },
}

impl Place {
    /// What the user should know before a text goes there.
    pub fn note(&self) -> String {
        match self {
            Self::Here { model } => format!("Ollama says that {model} runs on this computer."),
            Self::Elsewhere { model, host } => {
                format!(
                    "{model} doesn't run on this computer: Ollama hands on your texts to {host}."
                )
            }
            Self::OtherServer { model } => format!(
                "cruisectl can't tell where {model} runs, because it only asks an Ollama on this \
                 computer. Another one could hand on your texts."
            ),
            Self::Unknown { model, why } => {
                format!("cruisectl can't tell whether {model} runs on this computer. {why}")
            }
        }
    }

    /// Where the texts go besides the addresses in the settings.
    pub(super) fn service(&self) -> Option<Service> {
        let (model, address) = match self {
            Self::Here { .. } | Self::OtherServer { .. } => return None,
            Self::Elsewhere { model, host } => (model, host.as_str()),
            Self::Unknown { model, .. } => (model, "a place that nobody knows"),
        };
        Some(Service {
            setting: format!("the model {model} of Ollama"),
            address: Some(address.into()),
        })
    }
}

/// What the settings of `OpenCode` say about a model of Ollama.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Wanted {
    /// As Ollama calls it.
    pub model: String,
    pub server: Server,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Server {
    /// At this port of this computer.
    Here(u16),
    Elsewhere,
    /// The reason is whole sentences.
    Unclear(&'static str),
}

const SEVERAL: &str =
    "OpenCode's settings name more than one address for it. Leave only one there.";
const NO_ADDRESS: &str = "OpenCode's settings name a package for it, but no address. Add its \
                          baseURL there, such as http://127.0.0.1:11434/v1.";
const OTHER_NAME: &str = "OpenCode's settings give it another name. Use the name there that Ollama \
                          has.";

/// `None` if the texts don't go to an Ollama. `settings` are those of the provider with
/// only this model, each from another file, and `addresses` are all that are set for it.
pub(super) fn wanted(
    (provider, model): (&str, &str),
    settings: &[&Value],
    addresses: &[String],
) -> Option<Wanted> {
    let mut servers: Vec<_> = addresses.iter().map(|address| port_here(address)).collect();
    servers.sort_unstable();
    servers.dedup();
    let is_usual = servers.contains(&Some(OLLAMA_PORT));
    if provider != "ollama" && !is_usual {
        return None;
    }
    let model = model.split('#').next().unwrap_or(model);
    let server = match *servers {
        _ if settings.iter().any(|one| is_renamed(model, one)) => Server::Unclear(OTHER_NAME),
        [] if settings.iter().any(|one| has_package(one)) => Server::Unclear(NO_ADDRESS),
        [] => Server::Here(OLLAMA_PORT),
        [Some(port)] => Server::Here(port),
        [None] => Server::Elsewhere,
        _ => Server::Unclear(SEVERAL),
    };
    let model = model.into();
    Some(Wanted { model, server })
}

/// The port, if this address is one of this computer.
fn port_here(address: &str) -> Option<u16> {
    let has_scheme = address.contains("://");
    let start = if has_scheme { "" } else { "http://" };
    let url = Url::parse(&format!("{start}{address}")).ok()?;
    let is_here = matches!(url.host_str(), Some("127.0.0.1" | "localhost"));
    (is_here && url.scheme() == "http").then(|| url.port_or_known_default())?
}

/// Whether another package than the usual one could decide where the texts go.
fn has_package(settings: &Value) -> bool {
    any_field(settings, &|key, _| ["npm", "package"].contains(&key))
}

/// Whether Ollama gets another name for the model than the one in our settings.
fn is_renamed(model: &str, settings: &Value) -> bool {
    let is_other = |value: &Value| value.as_str().is_some_and(|name| name != model);
    let own = settings["models"].as_object();
    let mut own = own.into_iter().flat_map(|models| models.values());
    own.any(|own| is_other(&own["id"]))
        || any_field(settings, &|key, value| {
            let key = key.to_lowercase().replace(['_', '-'], "");
            ["model", "modelid"].contains(&&*key) && is_other(value)
        })
}

fn any_field(settings: &Value, is_it: &dyn Fn(&str, &Value) -> bool) -> bool {
    match settings {
        Value::Object(fields) => fields
            .iter()
            .any(|(key, value)| is_it(key, value) || any_field(value, is_it)),
        Value::Array(items) => items.iter().any(|item| any_field(item, is_it)),
        _ => false,
    }
}

pub(super) async fn look(models: &dyn Models, wanted: Wanted) -> Place {
    let Wanted { model, server } = wanted;
    let port = match server {
        Server::Here(port) => port,
        Server::Elsewhere => return Place::OtherServer { model },
        Server::Unclear(why) => {
            let why = why.into();
            return Place::Unknown { model, why };
        }
    };
    match models.look_at(port, &model).await {
        Ok(_) => Place::Here { model },
        Err(LocalError::Elsewhere { host, .. }) => {
            // Any text could stand there, also one that calms the user.
            let host = shown(&host).unwrap_or_else(|| "another place".into());
            Place::Elsewhere { model, host }
        }
        Err(error) => {
            let why = error.to_string();
            Place::Unknown { model, why }
        }
    }
}
