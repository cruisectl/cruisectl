//! One model and no other, for `OpenCode` in a terminal.
//!
//! Its window takes the model of the settings only if that is in the first list that it
//! gets. If not, because the list came too early or `OpenCode` doesn't know the model, it
//! takes the first one of the list without a word, and the code goes there. So there is no
//! other: the service gets a name of ours, under which it has only this model, and the
//! policies allow nothing else. A step names its model with an option, and `OpenCode`
//! never takes another one than that.

use std::path::Path;

use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::command::{SETTINGS, key_from};
use super::local::Source;
use crate::agent::home::HomeError;
use crate::agent::refusal::Refusal;
use crate::agent::{AgentPlace, Runner};
use crate::pty::AgentHome;

/// The service in our settings. `OpenCode` has none with this name.
const OURS: &str = "cruisectl";

/// Takes the free models out of the service of `OpenCode`. They are there before the
/// policies count.
pub(in crate::agent) const NO_OTHERS: (&str, &str) = ("OPENCODE_DISABLE_FREE_MODELS", "1");

const ANOTHER_MODEL: &str = "This version of OpenCode could use another model than the one in \
    your settings, so the agent didn't start. Update cruisectl, or choose another AI program.";

impl Source {
    /// The provider that has only the model of this start.
    pub fn only_name(&self) -> &'static str {
        match self {
            Self::Online(_) => OURS,
            // It has only one model anyway.
            Self::Local(_) => self.name(),
        }
    }

    /// Adds the model to the settings, and nothing else that `OpenCode` could use. `model` is
    /// the one of the user's settings, with its service.
    pub fn add_only(&self, mut settings: Value, model: &str, home: &Path) -> Value {
        let Self::Online(service) = self else {
            settings["model"] = model.into();
            return self.add_to(settings, home);
        };
        let name = model.split_once('/').map_or(model, |(_, name)| name);
        settings["model"] = format!("{OURS}/{name}").into();
        settings["providers"] = json!({ OURS: {
            // Its address and what `OpenCode` knows about the model come from there. For some
            // models of OpenAI, it takes other limits than under the name of the service.
            "canonical": service.name,
            "settings": key_from(home),
            "models": { without_effort(name): {} },
        }});
        settings
    }
}

impl Runner {
    /// Asks the program for its models. None at all means that it hasn't read its settings yet.
    pub(super) async fn has_only_our_model(
        &self,
        home: &AgentHome,
        place: &AgentPlace,
        stop: &CancellationToken,
    ) -> Result<(), Refusal> {
        let ours = model_of(home).ok_or(Refusal::Silent)?;
        let question = ["models", "--standalone"];
        let read = |models: &str| {
            let mut models = models
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty());
            Ok(models.all(|model| model == without_effort(&ours)))
        };
        if self.ask_until(&question, place, home, stop, read).await? {
            Ok(())
        } else {
            Err(Refusal::Home(HomeError::Unusable(ANOTHER_MODEL.into())))
        }
    }
}

fn model_of(home: &AgentHome) -> Option<String> {
    let mut variables = home.variables.iter();
    let (_, settings) = variables.find(|(name, _)| name == SETTINGS)?;
    let settings: Value = serde_json::from_str(settings).ok()?;
    settings["model"].as_str().map(Into::into)
}

/// How much the model should think can stand behind its name, as in `gpt-5#high`.
fn without_effort(model: &str) -> &str {
    model.split('#').next().unwrap_or(model)
}
