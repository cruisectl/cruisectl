//! Pushing the branch of an agent that has ended, after the user has seen what goes to GitHub.

use uuid::Uuid;

use super::{App, Effect, Engine, Note};
use crate::domain::{AgentAnswer, AgentRequest};
use crate::ui::forms::push;
use crate::ui::screens::words::count;
use crate::ui::text::clean;

/// Why it isn't possible: for the message, and in a few words for the menu.
type Problem = (&'static str, &'static str);

const NOTHING: &str = "There is nothing to push.";
const IS_SHELL: Problem = (
    "Only the branch of an agent can be pushed here. In a shell, use Git.",
    "a shell has no branch",
);
const STILL_WORKS: Problem = (
    "The agent still works. Stop it first, then push.",
    "the agent still works",
);
const ON_ITS_WAY: Problem = ("It is on its way already.", "it is on its way already");
const UNCLEAR: &str =
    "It's unclear whether the branch was pushed. Look at the agent in :agents first.";

/// What the engine hasn't answered.
#[derive(Debug)]
pub(super) struct AskedPush {
    ask: u64,
    session: Uuid,
    /// The number by which its form waits.
    form: u64,
    /// Whether it pushes. Otherwise it only looks.
    sends: bool,
}

impl App {
    /// For the key, on this session or on none.
    pub(super) fn begin_push(&mut self, session: Option<Uuid>) -> Vec<Effect> {
        let Some(id) = session else {
            self.messages.inform(NOTHING);
            return Vec::new();
        };
        if let Some((problem, _)) = self.why_not_push(id) {
            self.messages.inform(problem);
            return Vec::new();
        }
        if self.engine != Engine::Connected {
            self.note = Some(Note::NoEngine);
            return Vec::new();
        }
        let form = push::open(id, clean(&self.panes.name_of(id)));
        let mut effects = self.show_form(form, None);
        effects.extend(self.ask_agent_for_form(AgentRequest::LookAtPush(id)));
        effects
    }

    pub(super) fn why_not_push(&self, id: Uuid) -> Option<Problem> {
        let named = self.panes.session_name(id);
        let has_ended = named.is_some_and(|(_, state)| state.is_over());
        let is_asked = self
            .agents
            .pushes
            .iter()
            .any(|x| x.session == id && x.sends);
        match self.agent(id) {
            None => Some(IS_SHELL),
            Some(_) if !has_ended => Some(STILL_WORKS),
            Some(_) if is_asked => Some(ON_ITS_WAY),
            Some(_) => None,
        }
    }

    /// The form waits for the answer.
    pub(super) fn ask_agent_for_form(&mut self, request: AgentRequest) -> Vec<Effect> {
        let (session, sends) = match &request {
            AgentRequest::LookAtPush(session) => (*session, false),
            AgentRequest::Push(order) => (order.session, true),
            _ => return Vec::new(),
        };
        if self.engine != Engine::Connected {
            self.note = Some(Note::NoEngine);
            return Vec::new();
        }
        let effect = self.send_to_agents(request);
        self.last_id += 1;
        let id = self.last_id;
        if let Some(form) = self.form() {
            form.waits_for = Some(id);
        }
        self.agents.pushes.push(AskedPush {
            ask: self.last_ask,
            session,
            form: id,
            sends,
        });
        vec![effect]
    }

    /// Whether this form only waits to learn something. Then nothing goes on without it.
    pub(super) fn only_looks(&self, form: u64) -> bool {
        let mut pushes = self.agents.pushes.iter();
        pushes.any(|asked| asked.form == form && !asked.sends)
    }

    /// `false` if it answers something else.
    pub(super) fn on_push_answer(&mut self, ask: u64, answer: &AgentAnswer) -> bool {
        let mut pushes = self.agents.pushes.iter();
        let Some(place) = pushes.position(|asked| asked.ask == ask) else {
            return false;
        };
        let AskedPush { form, sends, .. } = self.agents.pushes.remove(place);
        match answer {
            AgentAnswer::ToPush(facts) => {
                for open in self.all_forms().filter(|open| open.waits_for == Some(form)) {
                    open.form.on_to_push(facts);
                    open.follow_question();
                }
                self.reopen_form(form);
            }
            AgentAnswer::Pushed { branch, commits } => {
                self.drop_form(form);
                let commits = count(*commits, "commit", "commits");
                self.messages.inform(&format!(
                    "Pushed {commits} to {}. To open a pull request, use :pr on the story.",
                    clean(branch)
                ));
            }
            AgentAnswer::Failed(why) if sends => {
                self.reopen_form(form);
                self.messages.fail(why);
            }
            // Whoever has closed the page doesn't want to know any more.
            AgentAnswer::Failed(why) if self.awaits(form) => {
                self.drop_form(form);
                self.messages.fail(why);
            }
            _ => self.drop_form(form),
        }
        true
    }

    fn awaits(&mut self, form: u64) -> bool {
        self.all_forms().any(|open| open.waits_for == Some(form))
    }

    /// Nobody will answer any more.
    pub(super) fn lose_push_answers(&mut self) {
        for asked in std::mem::take(&mut self.agents.pushes) {
            if asked.sends {
                self.messages.fail(UNCLEAR);
            } else {
                self.drop_form(asked.form);
            }
        }
    }
}
