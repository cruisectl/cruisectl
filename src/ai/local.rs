//! Whether a model really runs on this computer, and what it can do.
//!
//! Ollama also has models that run on the internet. They are asked in the same way, and
//! it hands on all texts to them. Their name can be any, so Ollama is asked where a model
//! runs. For some names it asks the internet itself first, so those are refused before.
//!
//! What it says counts for now. Another model can get the same name later.

use reqwest::{Method, Request, Url};
use serde_json::{Value, json};

use crate::clean::clean_start;
use crate::http::web::{Failure, Reply, Web};

/// Where Ollama listens, unless somebody has changed it.
pub const OLLAMA_PORT: u16 = 11434;
/// How many tokens an agent should be able to keep in mind, as Ollama's guide says.
pub const ENOUGH_TOKENS: u64 = 64_000;
/// In bytes, for a name.
const MOST_NAME: usize = 200;
/// In characters, for the place where a model runs.
const MOST_HOST: usize = 80;

/// What Ollama says about a model that runs on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalModel {
    pub name: String,
    /// Whether it can use tools. Without them, it can't do the work of an agent.
    pub has_tools: bool,
    /// How many tokens it can keep in mind at most, if Ollama says so.
    pub most_tokens: Option<u64>,
    /// How many Ollama gives it. `None` if that isn't known before it runs.
    pub tokens: Option<u64>,
}

/// Why a model may not be good enough for an agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weakness {
    NoTools,
    /// It keeps only so many tokens in mind, less than [`ENOUGH_TOKENS`].
    Forgets {
        tokens: u64,
    },
    /// Nobody knows how much it keeps in mind.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LocalError {
    #[error("{0:?} is not the name of a model of Ollama. Check it in your settings.")]
    BadName(String),
    #[error("{name} runs at {host} and not on this computer. Choose a model that runs here.")]
    Elsewhere { name: String, host: String },
    #[error("Ollama doesn't answer at port {0} of this computer. Start it with: ollama serve")]
    Off(u16),
    #[error("Ollama doesn't have the model {0}. Get it with: ollama pull {0}")]
    Missing(String),
    #[error("Ollama took too long to answer. Try again.")]
    Slow,
    #[error(
        "Ollama had an error when it was asked about {0}. To see why, run this in a terminal: \
         ollama show {0}"
    )]
    Failed(String),
    /// Then nobody knows where the model runs.
    #[error(
        "Ollama's answer about {0} isn't clear, so cruisectl can't tell whether the model runs on \
         this computer. Update Ollama and try again."
    )]
    Unclear(String),
    /// Our own client can't be made. The reason is a whole sentence.
    #[error("{0}")]
    NoClient(String),
}

impl LocalModel {
    pub fn weakness(&self) -> Option<Weakness> {
        // It never gets more than it can keep in mind.
        let tokens = [self.tokens, self.most_tokens].into_iter().flatten().min();
        match tokens {
            _ if !self.has_tools => Some(Weakness::NoTools),
            Some(tokens) if tokens < ENOUGH_TOKENS => Some(Weakness::Forgets { tokens }),
            Some(_) if self.tokens.is_some() => None,
            _ => Some(Weakness::Unknown),
        }
    }
}

/// Asks the Ollama at this port of 127.0.0.1 about a model. `name` is as in the settings,
/// without the service before it.
pub async fn look_at(port: u16, name: &str) -> Result<LocalModel, LocalError> {
    let web = Web::to_this_computer();
    let web = web.map_err(|error| LocalError::NoClient(error.to_string()))?;
    look_with(&web, port, name).await
}

pub(super) async fn look_with(web: &Web, port: u16, name: &str) -> Result<LocalModel, LocalError> {
    check_name(name)?;
    let ask = async |method, path, body: Option<Value>| {
        let url = format!("http://127.0.0.1:{port}{path}");
        let url: Url = url.parse().map_err(|_| Failure::Lost)?;
        let mut request = Request::new(method, url);
        *request.body_mut() = body.map(|body| body.to_string().into());
        web.send(request).await
    };
    let shown = ask(Method::POST, "/api/show", Some(json!({ "model": name }))).await;
    let mut model = read(port, name, shown)?;
    if model.tokens.is_none() {
        // Without an answer, it stays unknown.
        let running = ask(Method::GET, "/api/ps", None).await;
        model.tokens = running.ok().and_then(|running| tokens_of(name, &running));
    }
    Ok(model)
}

/// Names that Ollama itself takes as those of models on the internet are refused here. It
/// would hand on the question, and its answer may not say so.
fn check_name(name: &str) -> Result<(), LocalError> {
    let is_allowed = |c: char| c.is_ascii_alphanumeric() || "._:/-".contains(c);
    let is_name = name.len() <= MOST_NAME
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.chars().all(is_allowed);
    if !is_name {
        return Err(LocalError::BadName(clean_start(name, MOST_NAME)));
    }
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(":cloud") || lower.ends_with("-cloud") {
        return Err(LocalError::Elsewhere {
            name: name.into(),
            host: "ollama.com".into(),
        });
    }
    Ok(())
}

fn read(port: u16, name: &str, shown: Result<Reply, Failure>) -> Result<LocalModel, LocalError> {
    let unclear = || LocalError::Unclear(name.into());
    let shown = shown.map_err(|failure| match failure {
        Failure::Offline => LocalError::Off(port),
        Failure::TooLate => LocalError::Slow,
        _ => unclear(),
    })?;
    // In anything but an object, nothing is found below.
    let about: Value = serde_json::from_slice(&shown.body).map_err(|_| unclear())?;
    if shown.status != 200 {
        // Another program could listen there.
        return Err(match shown.status {
            _ if !about["error"].is_string() => unclear(),
            404 => LocalError::Missing(name.into()),
            _ => LocalError::Failed(name.into()),
        });
    }
    for key in ["remote_host", "remote_model"] {
        if !matches!(&about[key], Value::Null) && about[key] != "" {
            let host = about["remote_host"].as_str().unwrap_or_default();
            let host = clean_start(host, MOST_HOST);
            let host = host.trim();
            return Err(LocalError::Elsewhere {
                name: name.into(),
                host: if host.is_empty() {
                    "another place"
                } else {
                    host
                }
                .into(),
            });
        }
    }
    // Only a model whose file is here has a format.
    let has_file = about["details"]["format"]
        .as_str()
        .is_some_and(|format| !format.is_empty());
    let abilities = about["capabilities"].as_array().filter(|_| has_file);
    let abilities = abilities.ok_or_else(unclear)?;
    let info = &about["model_info"];
    let kind = info["general.architecture"].as_str().unwrap_or_default();
    Ok(LocalModel {
        name: name.into(),
        has_tools: abilities.iter().any(|ability| ability == "tools"),
        most_tokens: count(&info[format!("{kind}.context_length")]),
        // If the settings of Ollama or of the model say so.
        tokens: count(&about["serving_context_length"]),
    })
}

/// What Ollama has given this model, if it is running.
fn tokens_of(name: &str, running: &Reply) -> Option<u64> {
    let running: Value = serde_json::from_slice(&running.body).ok()?;
    let mut models = running["models"].as_array()?.iter();
    let name = whole(name);
    let is_it = |model: &&Value| {
        model["model"]
            .as_str()
            .is_some_and(|other| whole(other) == name)
    };
    count(&models.find(is_it)?["context_length"])
}

/// The name as Ollama compares it.
fn whole(name: &str) -> String {
    let has_tag = name
        .rsplit('/')
        .next()
        .is_some_and(|last| last.contains(':'));
    let tag = if has_tag { "" } else { ":latest" };
    format!("{}{tag}", name.to_ascii_lowercase())
}

/// Zero stands for something that Ollama doesn't know.
fn count(value: &Value) -> Option<u64> {
    value.as_u64().filter(|count| *count > 0)
}
