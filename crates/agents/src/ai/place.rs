//! Where a text for a model of Ollama really goes.
//!
//! Ollama hands on the texts for some of its models to the internet, and `OpenCode` can't
//! tell. So Ollama is asked before the user is, and once more before each text.

use std::time::Duration;

use async_trait::async_trait;
use reqwest::Url;
use serde_json::Value;

use super::Program;
use super::address::shown;
use super::local::{LocalError, OLLAMA_PORT, runs_here};
use super::services::{Service, in_settings};
use crate::domain::split_level;

/// How long Ollama may take to say where a model runs. The user waits for the question
/// meanwhile, and Ollama only reads a small file for it.
const MOST_WAIT: Duration = Duration::from_secs(3);

/// Who to ask about a model, so that a test can have a made-up Ollama.
#[async_trait]
pub trait Models: Send + Sync {
    /// Asks the Ollama at this port of 127.0.0.1. Fails if the model doesn't surely run on
    /// this computer.
    async fn runs_here(&self, port: u16, name: &str) -> Result<(), LocalError>;
}

pub struct Ollama;

#[async_trait]
impl Models for Ollama {
    async fn runs_here(&self, port: u16, name: &str) -> Result<(), LocalError> {
        runs_here(port, name, MOST_WAIT).await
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
                "cruisectl can't tell where {model} runs, because it only asks an Ollama at \
                 http://127.0.0.1 or http://localhost. If yours is on this computer, write its \
                 address like that in OpenCode's settings."
            ),
            Self::Unknown { model, why } => {
                format!("cruisectl can't tell whether {model} runs on this computer. {why}")
            }
        }
    }

    /// Where the texts go besides the addresses in the settings.
    pub fn service(&self) -> Option<Service> {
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

impl Wanted {
    /// Whether the text goes to an Ollama on this computer, which can still hand it on.
    pub fn is_here(&self) -> bool {
        matches!(self.server, Server::Here(_))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Server {
    /// At this port of this computer.
    Here(u16),
    Elsewhere,
    /// The reason is whole sentences.
    Unclear(&'static str),
}

const SEVERAL: &str = "OpenCode's settings, with those of your organization, name more than one \
                       address for it. Leave only one there.";
const NO_ADDRESS: &str = "OpenCode's settings for it can lead to another place. Add its baseURL \
                          there, such as http://127.0.0.1:11434/v1.";
const OTHER_NAME: &str = "OpenCode's settings give it another name. Use the name there that Ollama \
                          has.";
/// What a program doesn't say itself is no sign that nothing is set.
pub(super) const UNREAD: &str = "OpenCode doesn't say what your organization has set for it. \
                                 Update OpenCode and try again.";

/// How the settings of a provider are written, which says where `OpenCode` looks for an
/// address. It drops one in the field of the other form without a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Form {
    /// Under `provider`.
    One,
    /// Under `providers`, only in version 2.
    Two,
}

impl Form {
    pub const ALL: [Self; 2] = [Self::One, Self::Two];

    /// Where the settings have their providers.
    pub fn place(self) -> &'static str {
        match self {
            Self::One => "provider",
            Self::Two => "providers",
        }
    }

    /// The program part that asks an Ollama, with the field for it.
    pub fn package(self) -> (&'static str, &'static str) {
        match self {
            Self::One => ("npm", "@ai-sdk/openai-compatible"),
            Self::Two => ("package", "@opencode/ai/providers/openai-compatible"),
        }
    }

    /// Where a provider has its address and its limits.
    pub fn field(self) -> &'static str {
        match self {
            Self::One => "options",
            Self::Two => "settings",
        }
    }

    /// The address of a provider or a model. Without a text, there is none.
    pub fn address(self, settings: &Value) -> Option<&str> {
        let address = settings.get(self.field())?.get("baseURL")?.as_str()?;
        (!address.trim().is_empty()).then_some(address)
    }

    fn other_field(self) -> &'static str {
        match self {
            Self::One => Self::Two.field(),
            Self::Two => Self::One.field(),
        }
    }
}

/// What a provider can have without another address coming from it. A new version of
/// `OpenCode` can add something that leads elsewhere, as `canonical` and `package` do.
const HARMLESS: [&str; 7] = [
    "body", "env", "headers", "models", "name", "options", "settings",
];
/// The same for a model.
const HARMLESS_IN_MODEL: [&str; 20] = [
    "attachment",
    "body",
    "capabilities",
    "cost",
    "disabled",
    "family",
    "headers",
    "id",
    "interleaved",
    "limit",
    "modalities",
    "modelID",
    "name",
    "options",
    "reasoning",
    "release_date",
    "settings",
    "temperature",
    "tool_call",
    "variants",
];

/// `None` if the texts don't go to an Ollama. `settings` are those of the provider with
/// only this model, each from another file, and `addresses` are all that are set for it.
pub(super) fn wanted(
    (provider, model): (&str, &str),
    settings: &[(Form, Value)],
    addresses: &[String],
) -> Option<Wanted> {
    let mut servers: Vec<_> = addresses.iter().map(|address| port_here(address)).collect();
    servers.sort_unstable();
    servers.dedup();
    let is_usual = servers.contains(&Some(OLLAMA_PORT));
    if provider != "ollama" && !is_usual {
        return None;
    }
    let (model, _) = split_level(model);
    let server = match *servers {
        _ if settings.iter().any(|(_, one)| is_renamed(model, one)) => Server::Unclear(OTHER_NAME),
        // The address of one place doesn't help against what another one sets after it.
        _ if !settings.iter().all(|(form, one)| is_clear(*form, one)) => {
            Server::Unclear(NO_ADDRESS)
        }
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

/// Whether these settings of a provider can't lead to another place than their addresses say.
fn is_clear(form: Form, settings: &Value) -> bool {
    let path = format!("/{}/baseURL", form.field());
    let mut rest = settings.clone();
    // The one of a single model says nothing about the others, so it doesn't count here.
    rest.pointer_mut(&path).map(Value::take);
    let has_own = form.address(settings).is_some();
    let models = rest.get_mut("models").and_then(Value::as_object_mut);
    for model in models.into_iter().flat_map(|models| models.values_mut()) {
        model.pointer_mut(&path).map(Value::take);
    }
    // Nobody knows whether OpenCode reads an address that is anywhere else. One of another
    // computer is never called local, so the user reads about it in any case.
    let is_here = |one: &Service| one.address.as_deref().and_then(port_here).is_some();
    let more = in_settings(Program::OpenCode, "", &rest);
    let has_more = more.map_or(true, |more| more.iter().any(is_here));
    !has_more && (has_own || is_harmless(form, settings))
}

/// Whether these settings of a provider lead nowhere else, if there is no address in them.
fn is_harmless(form: Form, settings: &Value) -> bool {
    let has_only = |value: &Value, known: &[&str]| {
        let mut fields = value.as_object().into_iter().flatten();
        fields.all(|(key, _)| known.contains(&key.as_str()) && key != form.other_field())
    };
    let mut models = settings["models"].as_object().into_iter().flatten();
    has_only(settings, &HARMLESS) && models.all(|(_, model)| has_only(model, &HARMLESS_IN_MODEL))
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
    match models.runs_here(port, &model).await {
        Ok(()) => Place::Here { model },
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
