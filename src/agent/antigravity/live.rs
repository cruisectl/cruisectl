//! What Antigravity CLI says about itself before an agent starts, and whether it asks the user
//! in a terminal.
//!
//! A later version could read its settings in another way without a word. So it is asked before
//! each start in a terminal which rules count.

use std::sync::PoisonError;

use serde_json::Value;
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

use super::home::{self, Opened, Wanted};
use super::settings::{ASKS, Mode, permissions};
use crate::agent::home::HomeError;
use crate::agent::live::folder_name;
use crate::agent::refusal::Refusal;
use crate::agent::start::crashed;
use crate::agent::{AgentPlace, Runner};
use crate::ai::{self, AiError, Version};
use crate::domain::work::{Conversation, WorkId};
use crate::pty::{AgentHome, SHORT_TEMP, StartError};

const PROGRAM: ai::Program = ai::Program::Antigravity;
/// The oldest one that was seen asking.
const FIRST: Version = Version(1, 6, 6);
const AFTER: Version = Version(2, 0, 0);

const ASKS_NOTHING: &str = "Antigravity CLI doesn't say that it would ask you before it changes \
    files or runs commands, so the agent didn't start. Update cruisectl, or choose another AI \
    program.";
const CANT_GO_ON: &str = "Antigravity CLI can't go on with an earlier conversation in a terminal \
    yet. Start a new agent for the story.";
/// The sandbox shows only the one file of a program. Homebrew puts a script around it.
const HIDDEN: &str = "An agent can't see all that Antigravity CLI needs, so it didn't start. \
    Install Antigravity CLI with the installer of Google, or name the folder with all of it in \
    `tools` in your settings.";
const NO_HOME: &str = "The variable HOME is missing, so Antigravity CLI didn't start.";

impl Runner {
    /// Makes the home for a conversation in a terminal, with the key.
    ///
    /// It has to be a new one, since nothing of an earlier one is kept.
    pub(super) async fn antigravity_in_terminal(
        &self,
        place: &AgentPlace,
        conversation: Conversation,
    ) -> Result<Opened, Refusal> {
        if conversation.is_started {
            return Err(unusable(CANT_GO_ON));
        }
        let stop = CancellationToken::new();
        let mode = Mode::Terminal;
        self.antigravity_home(place, mode, None, &stop).await
    }

    /// Makes the home of an agent, with the key. The version comes first, since others may not
    /// keep to our settings. Only a step has a conversation that is kept.
    pub(super) async fn antigravity_home(
        &self,
        place: &AgentPlace,
        mode: Mode,
        kept: Option<(WorkId, Conversation)>,
        stop: &CancellationToken,
    ) -> Result<Opened, Refusal> {
        let version = self.ask_program(PROGRAM, &["--version"], place, None, stop);
        let version = version.await.map_err(|refusal| match refusal {
            Refusal::Start(StartError::NoInterpreter { .. }) => unusable(HIDDEN),
            other => other,
        })?;
        let version = version.whole().map_err(|_| unusable(HIDDEN))?;
        check_version(&version).map_err(Refusal::Version)?;

        let mut env = self.env.iter();
        let home = env.find(|(name, _)| name == "HOME").map(|(_, home)| home);
        let wanted = Wanted {
            mode,
            folder: name_of_work(place)?,
            temp: SHORT_TEMP.into(),
            home: home.ok_or_else(|| unusable(NO_HOME))?.clone(),
            kept,
        };
        let data_dir = self.data_dir.clone();
        let opening = spawn_blocking(move || home::open(&data_dir, &wanted));
        let (opened, values) = opening.await.map_err(crashed)?.map_err(Refusal::Home)?;
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.add(values);
        Ok(opened)
    }

    /// Whether Antigravity CLI would ask the user in this home. It has the key for that, but no
    /// network, and can change nothing in the folder.
    pub(super) async fn antigravity_asks(
        &self,
        home: &AgentHome,
        place: &AgentPlace,
    ) -> Result<(), Refusal> {
        let ours = permissions(Mode::Terminal, &name_of_work(place)?, SHORT_TEMP);
        let rules = self.ask_antigravity("permissions", home, place).await?;
        let settings = self.ask_antigravity("config", home, place).await?;
        if has_only(&rules, &ours) && asks(&settings, &ours) {
            Ok(())
        } else {
            Err(unusable(ASKS_NOTHING))
        }
    }

    /// Asks it about itself, without its model.
    async fn ask_antigravity(
        &self,
        what: &str,
        home: &AgentHome,
        place: &AgentPlace,
    ) -> Result<Value, Refusal> {
        let question = format!("--print=/{what}");
        let question = [&*question, "--output-format=json"];
        let stop = CancellationToken::new();
        let answer = self.ask_program(PROGRAM, &question, place, Some(home.clone()), &stop);
        let answer = answer.await?;
        let answer = answer.is_good().then_some(answer.text);
        let answer = answer.and_then(|text| serde_json::from_str::<Value>(&text).ok());
        let command = answer.map(|mut answer| answer["command"].take());
        let command = command.filter(|command| command["name"] == what);
        let mut command = command.ok_or_else(|| unusable(ASKS_NOTHING))?;
        Ok(command["data"][what].take())
    }
}

/// Whether these are all the rules, wherever they are from.
fn has_only(rules: &Value, ours: &Value) -> bool {
    let Some(places) = rules.as_array() else {
        return false;
    };
    let is_ours = |rules: &Value| ["allow", "ask", "deny"].map(|kind| rules[kind] == ours[kind]);
    let of_user = |place: &&Value| place["scope"] == "global";
    let is_empty = |place: &Value| {
        let mut parts = place.as_object().into_iter().flatten();
        place.is_object() && parts.all(|(name, _)| name == "scope")
    };
    places.iter().filter(of_user).count() == 1
        && places.iter().all(|place| {
            if of_user(&place) {
                is_ours(place) == [true; 3]
            } else {
                is_empty(place)
            }
        })
}

fn asks(settings: &Value, ours: &Value) -> bool {
    let is_ours = |(name, value): (&str, &str)| settings[name] == value;
    ASKS.into_iter().all(is_ours) && settings["permissions"] == *ours
}

/// The work folder for a rule and for the description of the agent.
fn name_of_work(place: &AgentPlace) -> Result<String, Refusal> {
    folder_name(&place.folder).map_err(|error| unusable(&error.to_string()))
}

pub(super) fn unusable(why: &str) -> Refusal {
    Refusal::Home(HomeError::Unusable(why.into()))
}

/// Refuses versions that nobody has looked at, since they may not keep to our settings.
fn check_version(text: &str) -> Result<(), AiError> {
    let version = Version::find(text);
    if version.is_some_and(|version| version >= FIRST && version < AFTER) {
        return Ok(());
    }
    Err(AiError::WrongVersion {
        program: PROGRAM,
        version: version.map(|version| version.to_string()),
        advice: "Agents need Antigravity CLI 1.6.6 or newer, but not 2.0 yet.",
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn ours() -> Value {
        permissions(Mode::Terminal, "/work", SHORT_TEMP)
    }

    /// As the real one says it.
    fn rules() -> Value {
        let mut global = ours();
        global["scope"] = "global".into();
        json!([{"scope": "project"}, {"scope": "shared"}, global])
    }

    #[test]
    fn only_our_rules_may_count() {
        assert!(has_only(&rules(), &ours()));
        let but = |place: &str, value: Value| {
            let mut rules = rules();
            *rules.pointer_mut(place).expect("a place") = value;
            assert!(!has_only(&rules, &ours()), "{rules}");
        };
        but("/0", json!({"scope": "project", "allow": ["command(ls)"]}));
        but("/1", json!({"scope": "global"}));
        but("/1", json!("shared"));
        but("/2/ask", json!(["write_file(*)"]));
        but("/2/allow", json!(["read_file(*)"]));
        but("/2/deny", Value::Null);
        but("/2/scope", json!("other"));
        assert!(!has_only(&Value::Null, &ours()));
        assert!(!has_only(&json!([]), &ours()));
    }

    #[test]
    fn its_other_settings_have_to_make_it_ask_too() {
        let settings = json!({
            "agentMode": "", "modelProvider": "gemini", "toolPermission": "request-review",
            "permissions": ours(), "verbosity": "medium",
        });
        assert!(asks(&settings, &ours()));
        for (name, other) in [
            ("agentMode", "accept-edits"),
            ("modelProvider", ""),
            ("toolPermission", "always-proceed"),
            ("permissions", ""),
        ] {
            let mut settings = settings.clone();
            settings[name] = other.into();
            assert!(!asks(&settings, &ours()), "{name}");
        }
    }
}
