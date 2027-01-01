//! Pushing the branch of an agent that has ended, after the user has seen what goes to GitHub.

use uuid::Uuid;

use super::deeds::DeedPart;
use super::start_agent::{AgentPart, Agents};
use super::{App, Effect};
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
    pub form: u64,
    /// Whether it pushes. Otherwise it only looks.
    pub sends: bool,
}

impl App {
    /// For the key, on this session or on none.
    pub(super) fn begin_push(&mut self, session: Option<Uuid>) -> Vec<Effect> {
        let Some(id) = session else {
            self.front.messages.inform(NOTHING);
            return Vec::new();
        };
        if let Some((problem, _)) = self.why_not_push(id) {
            self.front.messages.inform(problem);
            return Vec::new();
        }
        if !self.front.finds_engine() {
            return Vec::new();
        }
        let form = push::open(id, clean(&self.panes.name_of(id)));
        let mut effects = self.show_form(form, None);
        effects.extend(self.agent_part().ask_for_form(AgentRequest::LookAtPush(id)));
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
}

impl Agents {
    /// The push or the look before it that this answers.
    pub fn take_push(&mut self, ask: u64) -> Option<AskedPush> {
        let place = self.pushes.iter().position(|asked| asked.ask == ask)?;
        Some(self.pushes.remove(place))
    }
}

impl AgentPart<'_> {
    /// The open form waits for the answer.
    pub fn ask_for_form(&mut self, request: AgentRequest) -> Vec<Effect> {
        let (session, sends) = match &request {
            AgentRequest::LookAtPush(session) => (*session, false),
            AgentRequest::Push(order) => (order.session, true),
            _ => return Vec::new(),
        };
        if !self.around.front.finds_engine() {
            return Vec::new();
        }
        let effect = self.send(request);
        let front = &mut *self.around.front;
        let id = front.next_id();
        if let Some(form) = front.form() {
            form.waits_for = Some(id);
        }
        self.agents.pushes.push(AskedPush {
            ask: front.last_ask,
            session,
            form: id,
            sends,
        });
        vec![effect]
    }
}

impl DeedPart<'_> {
    pub fn on_push(&mut self, asked: &AskedPush, answer: &AgentAnswer) {
        let AskedPush { form, sends, .. } = *asked;
        match answer {
            AgentAnswer::ToPush(facts) => {
                for open in self.waiting(form) {
                    open.form.on_to_push(facts);
                    open.follow_question();
                }
                self.reopen(form);
            }
            AgentAnswer::Pushed { branch, commits } => {
                self.drop_form(form);
                let commits = count(*commits, "commit", "commits");
                self.around.front.messages.inform(&format!(
                    "Pushed {commits} to {}. To open a pull request, use :pr on the story.",
                    clean(branch)
                ));
            }
            AgentAnswer::Failed(why) if sends => {
                self.reopen(form);
                self.around.front.messages.fail(why);
            }
            // Whoever has closed the page doesn't want to know any more.
            AgentAnswer::Failed(why) if self.waiting(form).next().is_some() => {
                self.drop_form(form);
                self.around.front.messages.fail(why);
            }
            _ => self.drop_form(form),
        }
    }

    /// Nobody will answer any more.
    pub fn lose_pushes(&mut self, pushes: Vec<AskedPush>) {
        for asked in pushes {
            if asked.sends {
                self.around.front.messages.fail(UNCLEAR);
            } else {
                self.drop_form(asked.form);
            }
        }
    }
}
