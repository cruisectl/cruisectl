//! The services that an agent can use through `OpenCode`.

use super::NAME;
use super::local::OLLAMA;
use crate::agent::words::identifier;

/// Those that take a key and whose servers are known. One with an address in the user's
/// settings isn't in here, nor one with an account: nobody knows what else its login may
/// do.
const ONLINE: [Online; 4] = [
    Online::new("anthropic", "Anthropic", &["api.anthropic.com"]),
    Online::new("openai", "OpenAI", &["api.openai.com"]),
    Online::new("opencode", "opencode.ai", &["opencode.ai"]),
    Online::new("openrouter", "OpenRouter", &["openrouter.ai"]),
];
/// In bytes, for the name of a service. With a longer one, the reason would be too long.
const MOST_NAME: usize = 16;

/// Who runs the model, as the settings name it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::agent) enum Service {
    Online(Online),
    /// Ollama on this computer, with its name for the model.
    Local(String),
}

/// A service on the internet that takes a key of the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::agent) struct Online {
    pub name: &'static str,
    /// What the user knows it as.
    pub receiver: &'static str,
    pub hosts: &'static [&'static str],
}

impl Online {
    const fn new(
        name: &'static str,
        receiver: &'static str,
        hosts: &'static [&'static str],
    ) -> Self {
        Self {
            name,
            receiver,
            hosts,
        }
    }
}

impl Service {
    /// The one of this model. The reason has the form of the one in
    /// [`StepEnd::Failed`](crate::domain::work::StepEnd::Failed).
    pub fn of(model: &str) -> Result<Self, String> {
        let (provider, name) = match model.split_once('/') {
            Some((provider, name)) if !name.is_empty() => (provider, name),
            _ => {
                let why = "The model in the settings has no service before it, as in openai/gpt-5";
                return Err(why.into());
            }
        };
        if provider == OLLAMA {
            return Ok(Self::Local(name.into()));
        }
        let mut known = ONLINE.into_iter();
        if let Some(service) = known.find(|service| service.name == provider) {
            return Ok(Self::Online(service));
        }
        let provider = identifier(provider, MOST_NAME);
        Err(format!(
            "{NAME} can't use {provider} for agents, only {}, {OLLAMA}",
            ONLINE.map(|service| service.name).join(", ")
        ))
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Online(service) => service.name,
            Self::Local(_) => OLLAMA,
        }
    }

    /// Nobody pays for it.
    pub fn is_local(&self) -> bool {
        matches!(self, Self::Local(_))
    }
}
