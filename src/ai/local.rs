//! Whether a model really runs on this computer, and what it can do.
//!
//! Ollama also has models that run on the internet. They are asked in the same way, and
//! it hands on all texts to them. Their name can be any, so Ollama is asked where a model
//! runs. For some names it asks the internet itself first, so those are refused before.
//!
//! What it says counts for now. Another model can get the same name later.

use std::time::Duration;

use reqwest::{Method, Request, Url};
use serde_json::{Value, json};
use tokio::time::timeout;

use super::local_answer::{Info, Object, Running, Shown};
use crate::clean::clean_start;
use crate::http::web::{Failure, Reply, Web};

/// Where Ollama listens, unless somebody has changed it.
pub const OLLAMA_PORT: u16 = 11434;
/// How many tokens an agent should be able to keep in mind, as Ollama's guide says.
pub const ENOUGH_TOKENS: u64 = 64_000;
/// In billions of parameters. We tried an agent with a model of 9 billion: it went in circles
/// and needed help in a very small story.
const SMALL: u64 = 20;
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
    /// How many Ollama gives it for sure, by its settings. `None` if they don't say so.
    pub tokens: Option<u64>,
    /// How many the model itself sets with `num_ctx`. Ollama takes that before its own
    /// settings.
    pub own_tokens: Option<u64>,
    /// How many it has now, if it runs. Another program can have asked for that many, and
    /// Ollama loads the model again with fewer for somebody who doesn't ask.
    pub tokens_now: Option<u64>,
    /// How big it is, if Ollama says so.
    pub parameters: Option<u64>,
}

/// What the user should know before an agent uses a model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    pub what: String,
    /// What helps, if it isn't in the text yet. It can be the same for several models.
    pub advice: Option<String>,
}

/// Why a model may not be good enough for an agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weakness {
    NoTools,
    /// It keeps only so many tokens in mind, less than [`ENOUGH_TOKENS`].
    Forgets {
        tokens: u64,
    },
    /// Nobody knows how much it will keep in mind.
    Unknown,
    /// Nothing else is wrong, but it often needs help.
    Small,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LocalError {
    #[error("{0:?} is not the name of a model of Ollama. Check it in your settings.")]
    BadName(String),
    #[error("{name} runs at {host} and not on this computer. Choose a model that runs here.")]
    Elsewhere { name: String, host: String },
    #[error("Ollama doesn't answer at port {0} of this computer. Start it with \"ollama serve\".")]
    Off(u16),
    #[error("Ollama doesn't have the model {0}. Get it with \"ollama pull {0}\".")]
    Missing(String),
    #[error("Ollama took too long to answer. Try again.")]
    Slow,
    #[error(
        "Ollama had an error when it was asked about {0}. To see why, run \"ollama show {0}\" \
         in a terminal."
    )]
    Failed(String),
    /// Then nobody knows where the model runs.
    #[error(
        "Ollama's answer about {0} isn't clear, so cruisectl can't tell whether the model runs on \
         this computer. Update Ollama and try again."
    )]
    Unclear(String),
    /// It would take the name for the one of another model, or for none.
    #[error(
        "This version of Ollama doesn't know names such as {0}. Agents need them, so that Ollama \
         keeps their texts on this computer. Update Ollama to 0.18 or newer, then try again."
    )]
    Old(String),
    /// Our own client can't be made. The reason is a whole sentence.
    #[error("{0}")]
    NoClient(String),
}

impl LocalModel {
    pub fn weakness(&self) -> Option<Weakness> {
        match self.known_tokens() {
            _ if !self.has_tools => Some(Weakness::NoTools),
            Some(tokens) if is_too_few(tokens) => Some(Weakness::Forgets { tokens }),
            Some(_) if self.tokens.is_some() => self.is_small().then_some(Weakness::Small),
            _ => Some(Weakness::Unknown),
        }
    }

    /// What the user should know before an agent uses it.
    pub fn warning(&self) -> Option<Warning> {
        let name = &self.name;
        let enough = grouped(ENOUGH_TOKENS);
        let what = match self.weakness()? {
            Weakness::NoTools => return Some(no_tools(name).into()),
            Weakness::Forgets { tokens } => {
                if let Some(most) = self.most_tokens.filter(|most| is_too_few(*most)) {
                    // Then no setting helps.
                    let what = format!(
                        "{name} can keep at most {} tokens in mind, and agents need about \
                         {enough}. Better choose another model.",
                        grouped(most)
                    );
                    return Some(what.into());
                }
                format!("{name} keeps only {} tokens in mind.", grouped(tokens))
            }
            Weakness::Unknown => format!("Ollama can't say how much {name} keeps in mind."),
            Weakness::Small => {
                let what = format!(
                    "{name} is small, so agents with it often need your help, even in a small \
                     story."
                );
                return Some(what.into());
            }
        };
        let how = if self.own_tokens.is_some() {
            format!("raise num_ctx in {name}")
        } else {
            format!("start Ollama with OLLAMA_CONTEXT_LENGTH={ENOUGH_TOKENS}")
        };
        Some(Warning {
            what,
            advice: Some(format!("Agents need about {enough} tokens: {how}.")),
        })
    }

    fn is_small(&self) -> bool {
        self.parameters
            .is_some_and(|count| is_small(count / 1_000_000_000))
    }

    /// How many tokens it keeps in mind, as far as anybody knows. It can be fewer.
    pub fn known_tokens(&self) -> Option<u64> {
        // It never gets more than it can keep in mind.
        let all = [self.tokens.or(self.tokens_now), self.most_tokens];
        all.into_iter().flatten().min()
    }

    /// The name with which Ollama only finds a model on this computer. With the usual one,
    /// it would hand on the texts if somebody gave the name to a model on the internet
    /// after we have looked.
    pub fn name_here(&self) -> String {
        let end = self.name.rsplit_once(':');
        let end = end.filter(|(_, end)| end.eq_ignore_ascii_case("local"));
        let name = end.map_or(&*self.name, |(name, _)| name);
        // An older Ollama would take a single `local` for a tag, so for another model.
        let tag = if has_tag(name) { "" } else { ":latest" };
        format!("{name}{tag}:local")
    }
}

impl From<String> for Warning {
    fn from(what: String) -> Self {
        Self { what, advice: None }
    }
}

/// Without tools, it can only talk.
pub fn no_tools(name: &str) -> String {
    format!(
        "{name} can't use tools, so it can't work as an agent. Choose another model in your \
         settings."
    )
}

/// Whether an agent with a model of so many billions of parameters often needs help.
pub(super) fn is_small(billions: u64) -> bool {
    billions < SMALL
}

fn is_too_few(tokens: u64) -> bool {
    tokens < ENOUGH_TOKENS
}

/// With a comma before every three digits, as in 64,000.
pub fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// Fails if this model doesn't surely run on this computer, or if Ollama takes too long to say.
/// What the model can do isn't asked.
pub(super) async fn runs_here(port: u16, name: &str, most: Duration) -> Result<(), LocalError> {
    let web = Web::to_this_computer();
    let web = web.map_err(|error| LocalError::NoClient(error.to_string()))?;
    check_name(name)?;
    let shown = timeout(most, show(&web, port, name)).await;
    read(port, name, shown.map_err(|_| LocalError::Slow)?).map(|_| ())
}

/// The same before an agent uses the model. Then Ollama also has to know it by its
/// [`LocalModel::name_here`].
pub async fn look_for_agent(port: u16, name: &str) -> Result<LocalModel, LocalError> {
    let web = Web::to_this_computer();
    let web = web.map_err(|error| LocalError::NoClient(error.to_string()))?;
    look_for_agent_with(&web, port, name).await
}

pub(super) async fn look_with(web: &Web, port: u16, name: &str) -> Result<LocalModel, LocalError> {
    check_name(name)?;
    let mut model = read(port, name, show(web, port, name).await)?;
    if model.tokens.is_none() {
        // Without an answer, it stays unknown.
        let running = ask(web, port, Method::GET, "/api/ps", None).await;
        model.tokens_now = running.ok().and_then(|running| tokens_of(name, &running));
    }
    Ok(model)
}

pub(super) async fn look_for_agent_with(
    web: &Web,
    port: u16,
    name: &str,
) -> Result<LocalModel, LocalError> {
    let model = look_with(web, port, name).await?;
    let here = model.name_here();
    match read(port, &here, show(web, port, &here).await) {
        Ok(_) => Ok(model),
        // The model is there, so it must be the name.
        Err(LocalError::Missing(_) | LocalError::Failed(_)) => Err(LocalError::Old(here)),
        Err(error) => Err(error),
    }
}

async fn show(web: &Web, port: u16, name: &str) -> Result<Reply, Failure> {
    let body = json!({ "model": name });
    ask(web, port, Method::POST, "/api/show", Some(body)).await
}

async fn ask(
    web: &Web,
    port: u16,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> Result<Reply, Failure> {
    let url = format!("http://127.0.0.1:{port}{path}");
    let url: Url = url.parse().map_err(|_| Failure::Lost)?;
    let mut request = Request::new(method, url);
    *request.body_mut() = body.map(|body| body.to_string().into());
    web.send(request).await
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
    if is_of_cloud(name) {
        return Err(LocalError::Elsewhere {
            name: name.into(),
            host: "ollama.com".into(),
        });
    }
    Ok(())
}

/// Whether Ollama takes this name for the one of a model on the internet.
pub fn is_of_cloud(name: &str) -> bool {
    // Without a tag, it is an ordinary name. What is behind a port isn't a tag.
    let tag = name.rsplit_once(':').map(|(_, tag)| tag);
    let tag = tag.filter(|tag| !tag.contains('/'));
    let tag = tag.unwrap_or_default().to_ascii_lowercase();
    tag == "cloud" || tag.ends_with("-cloud")
}

fn read(port: u16, name: &str, shown: Result<Reply, Failure>) -> Result<LocalModel, LocalError> {
    let unclear = || LocalError::Unclear(name.into());
    let shown = shown.map_err(|failure| match failure {
        Failure::Offline => LocalError::Off(port),
        Failure::TooLate => LocalError::Slow,
        _ => unclear(),
    })?;
    let Object(about) =
        serde_json::from_slice::<Object<Shown>>(&shown.body).map_err(|_| unclear())?;
    if shown.status != 200 {
        // Another program could listen there.
        return Err(match shown.status {
            _ if about.error.text().is_none() => unclear(),
            404 => LocalError::Missing(name.into()),
            _ => LocalError::Failed(name.into()),
        });
    }
    if !about.remote_host.is_nothing() || !about.remote_model.is_nothing() {
        let host = about.remote_host.text().unwrap_or_default();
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
    let own_tokens = about.own_tokens();
    // Only a model whose file is here has a format.
    let format = about.details.map(|details| details.0.format);
    let has_file = format.is_some_and(|format| format.text().is_some() && !format.is_nothing());
    let abilities = about.capabilities.filter(|_| has_file);
    let abilities = abilities.ok_or_else(unclear)?.0;
    let info = about.model_info.as_ref();
    Ok(LocalModel {
        name: name.into(),
        has_tools: abilities
            .iter()
            .any(|ability| ability.text() == Some("tools")),
        most_tokens: info.and_then(Info::most_tokens),
        // An older Ollama doesn't say what it gives the model, but what the model sets.
        tokens: about.serving_context_length.count().or(own_tokens),
        own_tokens,
        tokens_now: None,
        parameters: info.and_then(Info::parameters),
    })
}

/// What Ollama has given this model, if it is running.
fn tokens_of(name: &str, running: &Reply) -> Option<u64> {
    let Object(running) = serde_json::from_slice::<Object<Running>>(&running.body).ok()?;
    let name = whole(name);
    let mut models = running.models?.0.into_iter().map(|model| model.0);
    let model = models.find(|model| model.model.text().map(whole).as_ref() == Some(&name));
    model?.context_length.count()
}

/// The name as Ollama compares it.
fn whole(name: &str) -> String {
    let tag = if has_tag(name) { "" } else { ":latest" };
    format!("{}{tag}", name.to_ascii_lowercase())
}

/// What is behind a port isn't a tag.
fn has_tag(name: &str) -> bool {
    let mut parts = name.rsplit('/');
    parts.next().is_some_and(|last| last.contains(':'))
}
