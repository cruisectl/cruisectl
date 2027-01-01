//! Going on with an agent that has ended, in the same folder and with the same conversation.

use uuid::Uuid;

use super::questions::{Answer, Question};
use super::start_agent::{AgentPart, Agents};
use super::terminals::agent;
use super::{App, Effect, Engine, Panes};
use crate::domain::{AgentRequest, Snapshot, StoryKey};
use crate::ui::text::clean;

/// Why it isn't possible: for the message, and in a few words for the menu.
type Problem = (&'static str, &'static str);

const NOTHING: &str = "There is nothing to go on with.";
const IS_SHELL: Problem = (
    "A shell can't go on. Open a new one instead.",
    "a shell can't go on",
);
const STILL_RUNS: Problem = ("This still runs.", "it still runs");
const CAN_NOT: Problem = (
    "This session can't go on. Start an agent for its story instead: it finds the files as they \
     are.",
    "it can't go on",
);
const GOES_ON: &str = "Going on with it. This can take a moment.";
const ON_ITS_WAY: Problem = ("It is about to go on already.", "it goes on already");
const NOT_ON: &str = "The engine is gone, so the agent doesn't go on. Try again in a moment.";
const COPIED: &str = "Copied the command. Run it in a terminal, then try again here.";

impl App {
    /// Shows the new session where the old one was, unless the user is elsewhere by now.
    pub(super) fn on_gone_on(&mut self, old: Uuid, new: Uuid, story: &StoryKey) {
        let is_free = !self.is_covered() && self.prompt.is_none() && self.front.dialogs.is_empty();
        if is_free && self.current_session() == Some(old) {
            // What the user still types was meant for something else.
            self.open_pane(new, false);
        } else {
            let story = clean(&story.0);
            self.front
                .messages
                .inform(&format!("The agent goes on with {story}. It's in :agents."));
        }
    }
}

impl Agents {
    pub fn why_not_go_on(
        &self,
        id: Uuid,
        panes: &Panes,
        snapshot: Option<&Snapshot>,
    ) -> Option<Problem> {
        let is_asked = self.asked.iter().any(|x| x.resumes == Some(id))
            || self.set_up.iter().any(|(_, x, _)| *x == id);
        let named = panes.session_name(id);
        let has_ended = named.is_some_and(|(_, state)| state.is_over());
        match snapshot.and_then(|s| agent(id, s)) {
            _ if !has_ended => Some(STILL_RUNS),
            None => Some(IS_SHELL),
            Some(_) if is_asked => Some(ON_ITS_WAY),
            Some(agent) if !agent.can_resume => Some(CAN_NOT),
            Some(_) => None,
        }
    }
}

impl AgentPart<'_> {
    /// For the key, on this session or on none.
    pub fn go_on(&mut self, session: Option<Uuid>) -> Vec<Effect> {
        let Some(id) = session else {
            self.around.front.messages.inform(NOTHING);
            return Vec::new();
        };
        if let Some((problem, _)) = self
            .agents
            .why_not_go_on(id, self.panes, self.around.snapshot)
        {
            self.around.front.messages.inform(problem);
            return Vec::new();
        }
        if !self.around.front.finds_engine() {
            return Vec::new();
        }
        let agent = self.around.snapshot.and_then(|s| agent(id, s));
        let Some(story) = agent.map(|agent| agent.story.clone()) else {
            return Vec::new();
        };
        let effect = self.ask(story, AgentRequest::Resume(id), None);
        self.around.front.messages.inform(GOES_ON);
        vec![effect]
    }

    /// The user has seen the command and the files when the agent started, but not that this
    /// takes so long now.
    pub fn on_sets_up(&mut self, story: StoryKey, session: Uuid, minutes: u32) {
        self.around.front.messages.inform(&format!(
            "Going on with {}. The setup may run again first, for up to {minutes} min.",
            clean(&story.0)
        ));
        self.agents.set_up.push((story, session, minutes));
    }

    pub fn go_on_after_setup(&mut self) -> Vec<Effect> {
        let all = std::mem::take(&mut self.agents.set_up);
        if self.around.front.engine != Engine::Connected {
            if !all.is_empty() {
                self.around.front.messages.fail(NOT_ON);
            }
            return Vec::new();
        }
        all.into_iter()
            .map(|(story, session, minutes)| {
                let request = AgentRequest::ResumeAfterSetup { session, minutes };
                self.ask(story, request, None)
            })
            .collect()
    }

    pub fn on_no_login(&mut self, why: &str, command: String, notes: &[String]) {
        let mut paragraphs = vec![format!("The agent can't go on yet. {}", clean(why))];
        paragraphs.extend(notes.iter().map(|note| clean(note)));
        let after = "Copy this command? Run it in a terminal, then try again here.";
        paragraphs.extend([String::new(), clean(&command), String::new(), after.into()]);
        let question = Question::new(paragraphs, Answer::Command(command));
        self.around.front.ask_later(question);
    }

    pub fn copy_command(&mut self, command: String) -> Vec<Effect> {
        self.around.front.messages.inform(COPIED);
        vec![Effect::Copy(command)]
    }
}
