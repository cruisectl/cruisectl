//! Going on with an agent that has ended, in the same folder and with the same conversation.

use uuid::Uuid;

use super::questions::{Answer, Question};
use super::start_agent::Asked;
use super::{App, Effect, Engine};
use crate::domain::{AgentRequest, StoryKey};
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
    /// For the key, on this session or on none.
    pub(super) fn go_on_with(&mut self, session: Option<Uuid>) -> Vec<Effect> {
        let Some(id) = session else {
            self.front.messages.inform(NOTHING);
            return Vec::new();
        };
        if let Some((problem, _)) = self.why_not_go_on(id) {
            self.front.messages.inform(problem);
            return Vec::new();
        }
        if !self.front.finds_engine() {
            return Vec::new();
        }
        let Some(story) = self.agent(id).map(|agent| agent.story.clone()) else {
            return Vec::new();
        };
        let effect = self.ask_agent(story, AgentRequest::Resume(id), None);
        self.front.messages.inform(GOES_ON);
        vec![effect]
    }

    /// The user has seen the command and the files when the agent started, but not that this
    /// takes so long now.
    pub(super) fn on_sets_up(&mut self, story: StoryKey, session: Uuid, minutes: u32) {
        self.front.messages.inform(&format!(
            "Going on with {}. The setup may run again first, for up to {minutes} min.",
            clean(&story.0)
        ));
        self.agents.set_up.push((story, session, minutes));
    }

    pub(super) fn go_on_after_setup(&mut self) -> Vec<Effect> {
        let all = std::mem::take(&mut self.agents.set_up);
        if self.front.engine != Engine::Connected {
            if !all.is_empty() {
                self.front.messages.fail(NOT_ON);
            }
            return Vec::new();
        }
        all.into_iter()
            .map(|(story, session, minutes)| {
                let request = AgentRequest::ResumeAfterSetup { session, minutes };
                self.ask_agent(story, request, None)
            })
            .collect()
    }

    pub(super) fn why_not_go_on(&self, id: Uuid) -> Option<Problem> {
        let is_asked = self.agents.asked.iter().any(|x| x.resumes == Some(id))
            || self.agents.set_up.iter().any(|(_, x, _)| *x == id);
        let named = self.panes.session_name(id);
        let has_ended = named.is_some_and(|(_, state)| state.is_over());
        match self.agent(id) {
            _ if !has_ended => Some(STILL_RUNS),
            None => Some(IS_SHELL),
            Some(_) if is_asked => Some(ON_ITS_WAY),
            Some(agent) if !agent.can_resume => Some(CAN_NOT),
            Some(_) => None,
        }
    }

    /// Shows the new session where the old one was, unless the user is elsewhere by now.
    pub(super) fn on_gone_on(&mut self, old: Uuid, new: Uuid, asked: &Asked) {
        let is_free = !self.is_covered() && self.prompt.is_none() && self.front.dialogs.is_empty();
        if is_free && self.current_session() == Some(old) {
            // What the user still types was meant for something else.
            self.open_pane(new, false);
        } else {
            let story = clean(&asked.story.0);
            self.front
                .messages
                .inform(&format!("The agent goes on with {story}. It's in :agents."));
        }
    }

    pub(super) fn on_no_login(&mut self, why: &str, command: String, notes: &[String]) {
        let mut paragraphs = vec![format!("The agent can't go on yet. {}", clean(why))];
        paragraphs.extend(notes.iter().map(|note| clean(note)));
        let after = "Copy this command? Run it in a terminal, then try again here.";
        paragraphs.extend([String::new(), clean(&command), String::new(), after.into()]);
        let question = Question::new(paragraphs, Answer::Command(command));
        self.front.ask_later(question);
    }

    pub(super) fn copy_command(&mut self, command: String) -> Vec<Effect> {
        self.front.messages.inform(COPIED);
        vec![Effect::Copy(command)]
    }
}
