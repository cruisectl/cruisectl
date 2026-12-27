//! Looks whether `OpenCode` asks the user in a terminal and has only the model that they
//! chose, before it starts there.
//!
//! It drops rules that it doesn't understand without a word and keeps the rest of the
//! settings, also the key. By default it asks for nearly nothing. So a version with other
//! rules would do everything at once, and nobody would notice in time.

use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::command::{CONVERSATIONS, SETTINGS};
use super::home::DATABASE;
use super::start::OpenStep;
use super::{Service, company};
use crate::agent::home::HomeError;
use crate::agent::refusal::Refusal;
use crate::agent::{AgentPlace, Runner};
use crate::domain::work::{Conversation, WorkId};
use crate::pty::AgentHome;

const ASKS_NOTHING: &str = "OpenCode doesn't say that it would ask you before it changes files or \
    runs commands, so the agent didn't start. Try again. If that happens again, update cruisectl, or \
    choose another AI program.";

/// How often it gets the same question. It waits only a few seconds until it has read its
/// settings, and on a busy computer it then answers without them, or fails.
const TRIES: usize = 3;

const CANT_GO_ON: &str = "OpenCode can't go on with an earlier conversation in a terminal yet. \
    Start a new agent for the story.";

impl Runner {
    /// Makes the home for a conversation in a terminal, with the key if it needs one.
    ///
    /// It has to be a new one. When the user answers "always", `OpenCode` keeps that with
    /// the conversation, and it wins over our questions. A command of the agent can write
    /// it there too. So before one can go on, this has to look at what
    /// `api permission.saved.list` has, and at logins and rights as a step does.
    pub(in crate::agent) async fn open_code_in_terminal(
        &self,
        work: &WorkId,
        place: &AgentPlace,
        conversation: Conversation,
        service: &Service,
    ) -> Result<(AgentHome, OpenStep), Refusal> {
        if conversation.is_started {
            return Err(Refusal::Home(HomeError::Unusable(CANT_GO_ON.into())));
        }
        let stop = CancellationToken::new();
        self.check_open_code(place, &stop).await?;
        self.company_allows(service).await?;
        let source = self.find_source(service, &stop).await?;
        let opened = self.open_code_home(work, conversation, &source).await;
        let (home, step) = opened?;
        let step = OpenStep::new(step, source, home.clone(), conversation);
        Ok((home, step))
    }

    /// Asks the program what it makes of our settings, which are in the variables of its
    /// home. It has its key then, but no network, and can change nothing in the folder.
    pub(in crate::agent) async fn asks_the_user(
        &self,
        home: &AgentHome,
        place: &AgentPlace,
    ) -> Result<(), Refusal> {
        let stop = CancellationToken::new();
        let rules = rules(home).ok_or(Refusal::Silent)?;
        let question = ["debug", "agents", "--standalone"];
        let read = |agents: &str| match keep(agents, &rules) {
            Some(true) => Ok(()),
            Some(false) => Err(Refusal::Home(HomeError::Unusable(ASKS_NOTHING.into()))),
            None => Err(Refusal::Silent),
        };
        self.ask_until(&question, place, home, &stop, read).await?;
        self.has_only_our_model(home, place, &stop).await
    }

    /// Asks again as long as `read` makes nothing of the answer.
    pub(super) async fn ask_until<T>(
        &self,
        question: &[&str],
        place: &AgentPlace,
        home: &AgentHome,
        stop: &CancellationToken,
        read: impl Fn(&str) -> Result<T, Refusal>,
    ) -> Result<T, Refusal> {
        let mut last = Refusal::Silent;
        for _ in 0..TRIES {
            let asked = Some(without_conversation(home));
            let answer = self.ask(question, place, asked, stop).await?;
            match answer.whole().and_then(|answer| read(&answer)) {
                Ok(read) => return Ok(read),
                Err(why) => last = why,
            }
        }
        Err(last)
    }
}

/// `OpenCode` makes the file at each start, and then the conversation would seem to have
/// begun.
fn without_conversation(home: &AgentHome) -> AgentHome {
    let mut home = home.clone();
    let other = home.folder.join("cache").join(DATABASE);
    for (name, value) in &mut home.variables {
        if name == CONVERSATIONS {
            *value = other.display().to_string();
        }
    }
    home
}

/// Those that we have set for all agents.
fn rules(home: &AgentHome) -> Option<Vec<Value>> {
    let mut variables = home.variables.iter();
    let (_, settings) = variables.find(|(name, _)| name == SETTINGS)?;
    let mut settings: Value = serde_json::from_str(settings).ok()?;
    let rules = serde_json::from_value::<Vec<Value>>(settings["permissions"].take()).ok()?;
    (!rules.is_empty()).then_some(rules)
}

/// Whether all agents of the program have these rules, and nothing after them allows more:
/// the last one that fits counts. It says nothing about servers and plugins, which have
/// policies instead. `None` if the answer names no agent.
fn keep(agents: &str, rules: &[Value]) -> Option<bool> {
    let agents: Vec<Value> = serde_json::from_str(agents.trim()).ok()?;
    let keeps = |agent: &Value| {
        let all = agent["permissions"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        let at = all.windows(rules.len()).rposition(|part| part == rules);
        let after = at.map(|at| &all[at + rules.len()..]);
        after.is_some_and(|after| after.iter().all(company::is_stricter))
    };
    (!agents.is_empty()).then(|| agents.iter().all(keeps))
}
