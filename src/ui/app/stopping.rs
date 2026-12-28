//! Ending a program in a terminal. The user hears first what an agent has not saved.

use uuid::Uuid;

use super::dialogs::Dialog;
use super::questions::{Answer, Question};
use super::{App, Effect, Engine, Note};
use crate::domain::{AgentAnswer, AgentRequest, OpenWork};
use crate::protocol::ToEngine;
use crate::ui::text::clean;

const HAS_ENDED: &str = "This has ended already.";

/// What a stop would leave neither committed nor pushed, as far as anybody knows.
#[derive(Debug, Clone)]
pub(super) enum Unsaved {
    /// Of a shell, whose folder is the user's own business.
    NotAsked,
    /// The engine will answer this.
    Looking(u64),
    Is(OpenWork),
    Unknown(String),
}

impl Unsaved {
    fn say(&self) -> Vec<String> {
        match self {
            Self::NotAsked => Vec::new(),
            Self::Looking(_) => {
                vec!["Looking whether its work is committed and pushed...".into()]
            }
            Self::Is(open) => about_open(*open),
            Self::Unknown(why) => vec![format!(
                "Nobody knows whether its work is committed and pushed. {}",
                clean(why)
            )],
        }
    }
}

fn about_open(open: OpenWork) -> Vec<String> {
    let count = |count: usize, what: &str| match count {
        0 => None,
        1 => Some(format!("1 {what}")),
        many => Some(format!("{many} {what}s")),
    };
    let files = count(open.files, "change");
    let commits = count(open.commits, "commit");
    let more = "It also has commits on other branches or in a stash.";
    let repos = "It has further worktrees or submodules. Nobody has looked into them, and they \
                 only stay if they are in its work folder.";
    let mut lines: Vec<String> = [
        files.map(|files| format!("Not committed: {files}.")),
        commits.map(|commits| format!("Not pushed: {commits}.")),
        open.has_more.then(|| more.into()),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !lines.is_empty() {
        lines.push("This stays in its work folder.".into());
    }
    if open.has_repos {
        lines.push(repos.into());
    }
    if lines.is_empty() {
        lines.push("Nothing is left to commit or push. Files that Git ignores don't count.".into());
    }
    lines
}

pub(super) fn about_stop(name: &str, unsaved: &Unsaved) -> Vec<String> {
    let mut paragraphs = vec![
        format!("Stop {name}?"),
        "Everything that it has started ends as well.".into(),
    ];
    let more = unsaved.say();
    if !more.is_empty() {
        paragraphs.push(String::new());
        paragraphs.extend(more);
    }
    paragraphs
}

impl App {
    /// Asks before a program ends that still runs.
    pub(super) fn ask_to_stop(&mut self) -> Vec<Effect> {
        let session = self.current_session();
        let named = session.and_then(|id| Some((id, self.panes.session_name(id)?)));
        let (id, name) = match named {
            Some((_, (_, state))) if state.is_over() => {
                self.messages.inform(HAS_ENDED);
                return Vec::new();
            }
            Some((id, (name, _))) => (id, name),
            None => {
                self.messages.inform("There is nothing to stop.");
                return Vec::new();
            }
        };
        if self.engine != Engine::Connected {
            self.note = Some(Note::NoEngine);
            return Vec::new();
        }
        let is_agent = self.agent(id).is_some();
        let (unsaved, effects) = if is_agent {
            let effect = self.send_to_agents(AgentRequest::OpenWork(id));
            (Unsaved::Looking(self.last_ask), vec![effect])
        } else {
            (Unsaved::NotAsked, Vec::new())
        };
        let question = Question::new(about_stop(&name, &unsaved), Answer::Stop(id, unsaved));
        // What isn't saved has to be seen.
        let question = question.needs_reading(is_agent);
        self.dialogs.push_back(question.into());
        effects
    }

    pub(super) fn stop_session(&mut self, session: Uuid) -> Vec<Effect> {
        self.messages.inform("Stopping...");
        vec![Effect::Send(ToEngine::StopSession { session })]
    }

    /// The engine has looked at the work folder. `false` if no question waits for that.
    pub(super) fn on_open_work(&mut self, ask: u64, answer: &AgentAnswer) -> bool {
        let unsaved = match answer {
            AgentAnswer::OpenWork(open) => Unsaved::Is(*open),
            AgentAnswer::Failed(why) => Unsaved::Unknown(why.clone()),
            _ => return false,
        };
        let is_it = |dialog: &Dialog| {
            let Dialog::Question(question) = dialog else {
                return None;
            };
            match question.yes {
                Answer::Stop(id, Unsaved::Looking(its)) if its == ask => Some(id),
                _ => None,
            }
        };
        let Some(id) = self.dialogs.iter().find_map(is_it) else {
            return false;
        };
        let paragraphs = about_stop(&self.panes.name_of(id), &unsaved);
        let mut dialogs = self.dialogs.iter_mut();
        if let Some(Dialog::Question(question)) = dialogs.find(|x| is_it(x).is_some()) {
            question.yes = Answer::Stop(id, unsaved);
            question.say(paragraphs);
            // A key on its way was meant for what stood there before.
            question.show_again();
        }
        true
    }

    /// After a snapshot: nobody has to decide about what has ended by itself.
    pub(super) fn close_old_stops(&mut self) {
        let mut dialogs = std::mem::take(&mut self.dialogs);
        dialogs.retain(|dialog| {
            let id = match dialog {
                Dialog::Question(question) => match &question.yes {
                    Answer::Stop(id, _) => *id,
                    _ => return true,
                },
                _ => return true,
            };
            let ended = self.panes.session_name(id);
            let ended = ended.filter(|(_, state)| state.is_over()).map(|x| x.0);
            if let Some(name) = &ended {
                self.messages.inform(&format!("{name} has ended."));
            }
            ended.is_none()
        });
        self.dialogs = dialogs;
    }
}
