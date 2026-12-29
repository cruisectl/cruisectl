//! Our list of models that can work as agents. The newest one is in the repo of cruisectl on
//! GitHub, so that a new model needs no new version of cruisectl.

use std::time::Duration;

use reqwest::{Method, Request, Url};
use serde::Deserialize;
use tokio::time::timeout;

use crate::ai::local::{is_of_cloud, is_small};
use crate::http::web::Web;

#[cfg(test)]
#[path = "known_tests.rs"]
mod tests;

/// The list that comes with cruisectl.
const BUILT_IN: &str = include_str!("agent-models.json");
const HOST: &str = "raw.githubusercontent.com";
/// The same file. Every version of cruisectl asks for it, so it has to stay there, and those
/// that are out already have to understand it.
const PATH: &str = "/cruisectl/cruisectl/main/src/ai/suited/agent-models.json";
/// The user waits for it, and there is another list.
const PATIENCE: Duration = Duration::from_secs(5);
/// In bytes. The list has a few thousand.
const LARGEST: usize = 64 * 1024;
/// llmfit needs a part of a second for each one.
const MOST_MODELS: usize = 60;
/// In characters, so that the table stays readable.
const LONGEST_NAME: usize = 60;
/// In bytes, for downloads.
const SIZES: std::ops::RangeInclusive<u64> = 100_000_000..=5_000_000_000_000;
/// In billions of parameters.
const PARAMETERS: std::ops::RangeInclusive<u64> = 1..=10_000;

/// A model of Ollama that can use tools and has room for what an agent has to keep in mind.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct AgentModel {
    /// What Ollama calls it.
    pub name: String,
    /// The size of the download in bytes, from Ollama's registry.
    pub download: u64,
    /// In billions, rounded down.
    parameters: u64,
    /// What llmfit calls it, or another one that is built the same. Then the file has a note
    /// that says why.
    pub(super) in_llmfit: String,
    /// How its numbers are stored, in the words of llmfit.
    pub(super) format: String,
}

/// Which list of models was used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelList {
    Newest,
    /// The one that came with cruisectl, because GitHub couldn't be reached.
    NotLoaded,
    /// The same, because the newest one is made for another version of cruisectl.
    NotUnderstood,
}

pub(super) struct KnownModels {
    pub models: Vec<AgentModel>,
    pub list: ModelList,
}

#[derive(Deserialize)]
struct File {
    models: Vec<AgentModel>,
}

impl AgentModel {
    /// The size of the download.
    pub fn gigabytes(&self) -> f64 {
        in_gigabytes(self.download)
    }

    /// Whether an agent with it often needs help.
    pub fn is_small(&self) -> bool {
        is_small(self.parameters)
    }

    #[cfg(test)]
    pub fn made_up(name: &str, download: u64, parameters: u64) -> Self {
        Self {
            name: name.into(),
            download,
            parameters,
            in_llmfit: "Some/Body".into(),
            format: "Q4_K_M".into(),
        }
    }

    /// Whether it can be a real one. The names get into commands that the user copies, and
    /// the list comes from the internet.
    fn is_possible(&self) -> bool {
        // Without a tag, or with `latest`, Ollama could mean another model some day. It takes
        // `local` for a place.
        let is_no_version =
            |tag: &str| (["latest", "local"].iter()).any(|other| tag.eq_ignore_ascii_case(other));
        let tagged =
            |(family, tag): (&str, &str)| is_name(family) && is_name(tag) && !is_no_version(tag);
        self.name.split_once(':').is_some_and(tagged)
            && !is_of_cloud(&self.name)
            && self.name.len() <= LONGEST_NAME
            && (self.in_llmfit.split_once('/'))
                .is_some_and(|(owner, name)| is_name(owner) && is_name(name))
            && is_name(&self.format)
            && SIZES.contains(&self.download)
            && PARAMETERS.contains(&self.parameters)
    }
}

/// In the unit that Ollama shows.
#[expect(clippy::cast_precision_loss, reason = "a few bytes don't count")]
pub fn in_gigabytes(bytes: u64) -> f64 {
    bytes as f64 / 1e9
}

/// Without a sign that means something to a shell, to the terminal or in the settings.
fn is_name(text: &str) -> bool {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
    text.starts_with(|c: char| c.is_ascii_alphanumeric()) && text.chars().all(is_plain)
}

pub(super) async fn newest() -> KnownModels {
    match Web::new() {
        Ok(web) => newest_with(&web, PATIENCE).await,
        Err(_) => built_in(ModelList::NotLoaded),
    }
}

/// It sends nothing but the request for this file.
async fn newest_with(web: &Web, patience: Duration) -> KnownModels {
    let Ok(url) = format!("{}://{HOST}{PATH}", web.scheme()).parse::<Url>() else {
        return built_in(ModelList::NotLoaded);
    };
    let reply = timeout(patience, web.send(Request::new(Method::GET, url))).await;
    let Ok(Ok(reply)) = reply else {
        return built_in(ModelList::NotLoaded);
    };
    if !reply.is_success() {
        return built_in(ModelList::NotLoaded);
    }
    read(&reply.body).map_or_else(
        || built_in(ModelList::NotUnderstood),
        |models| KnownModels {
            models,
            list: ModelList::Newest,
        },
    )
}

pub(super) fn built_in(list: ModelList) -> KnownModels {
    KnownModels {
        // A test reads it. If it could not be read, llmfit would be said to judge nothing.
        models: read(BUILT_IN.as_bytes()).unwrap_or_default(),
        list,
    }
}

/// All of the list or nothing, since a part of it would look like a complete one.
fn read(file: &[u8]) -> Option<Vec<AgentModel>> {
    if file.len() > LARGEST {
        return None;
    }
    let File { models } = serde_json::from_slice(file).ok()?;
    let is_new = |(at, model): (usize, &AgentModel)| {
        let others = &models[..at];
        (others.iter()).all(|other| !other.name.eq_ignore_ascii_case(&model.name))
    };
    let is_fine = (1..=MOST_MODELS).contains(&models.len())
        && models.iter().all(AgentModel::is_possible)
        && models.iter().enumerate().all(is_new);
    is_fine.then_some(models)
}
