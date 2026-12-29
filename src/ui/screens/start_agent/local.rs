//! Who gets the code from an agent, and what to know about a model on this computer.

use super::AgentSheet;
use super::draw::named;
use crate::domain::{Alone, LocalNote, Reviewer};
use crate::ui::text::clean;

const NOBODY_ELSE: &str = "As far as Ollama says, cruisectl sends your code to no AI service.";
const A_SERVICE: &str = "Your code goes to";

/// Who gets the code.
#[derive(Debug, PartialEq, Eq)]
enum Seen {
    /// Nobody can say it of the agent's model, and the warning about that says why. These get
    /// it anyway.
    Unknown(Vec<String>),
    /// Only models on this computer.
    OnlyHere,
    /// The agent's model runs on this computer, but these get it afterwards.
    AlsoBy(Vec<String>),
    /// The first one runs the agent's model.
    Services(Vec<String>),
}

impl AgentSheet {
    /// Whether the form says that only models on this computer get the code.
    pub(super) fn is_only_here(&self) -> bool {
        self.seen() == Seen::OnlyHere
    }

    /// A model on this computer is only good news if nobody else gets the code afterwards.
    pub(super) fn who_gets_code(&self) -> Option<String> {
        match self.seen() {
            Seen::Unknown(others) if others.is_empty() => None,
            Seen::Unknown(others) => Some(format!(
                "For the review, your code goes to {}.",
                others.join(" and to ")
            )),
            Seen::OnlyHere => Some(NOBODY_ELSE.into()),
            Seen::AlsoBy(others) => Some(format!(
                "As far as Ollama says, the agent's model runs on this computer, but your code \
                 also goes to {}.",
                others.join(" and to ")
            )),
            Seen::Services(all) => Some(format!("{A_SERVICE} {}.", all.join(" and to "))),
        }
    }

    /// The warnings about models on this computer, with advice.
    pub(super) fn about_models(&self) -> Vec<String> {
        if self.is_asked() {
            // A small window has no room for them beside the question. The user has read them
            // before they started this agent, and the question goes away when they choose another
            // one.
            return Vec::new();
        }
        // One without advice can end with a command, so nothing may follow it in its row.
        let mut alone: Vec<&str> = Vec::new();
        let (mut weak, mut advice) = (Vec::new(), Vec::new());
        for note in self.local_notes().into_iter().flatten() {
            let to = if note.advice.is_some() {
                &mut weak
            } else {
                &mut alone
            };
            // Two models often need the same.
            for (texts, text) in [(to, &note.warning), (&mut advice, &note.advice)] {
                texts.extend(text.as_deref().filter(|text| !texts.contains(text)));
            }
        }
        let weak = [weak, advice].concat().join(" ");
        let warnings = alone.into_iter().chain([&*weak]).map(clean);
        warnings.filter(|text| !text.is_empty()).collect()
    }

    fn seen(&self) -> Seen {
        let is_here = |note: Option<&LocalNote>| note.is_some_and(|note| note.is_here);
        let [writer, second] = self.local_notes();
        let [of_writer, of_second] = self.receivers();
        let is_known = is_here(writer) || of_writer.is_some();
        let mut all: Vec<String> = of_writer.filter(|_| !is_here(writer)).into_iter().collect();
        let alone = self.alone();
        if let Some(alone) = alone.filter(|_| !is_here(second)) {
            let Reviewer { id, name, model } = &alone.reviewer;
            // The review is described above, with the model. Only the same program needs it here.
            let is_same = self.agent().is_some_and(|agent| agent.id == *id);
            let by_name = || named(name, model.as_deref().filter(|_| is_same));
            // Without a service, a warning says why nobody knows where its model runs.
            let who = of_second.or_else(|| is_known.then(by_name));
            all.extend(who.filter(|who| !all.contains(who)));
        }
        if alone.is_some() && self.repo().is_some_and(|repo| repo.asks_copilot) {
            all.push("Copilot".into());
        }
        if !is_known {
            Seen::Unknown(all)
        } else if !is_here(writer) {
            Seen::Services(all)
        } else if all.is_empty() {
            Seen::OnlyHere
        } else {
            Seen::AlsoBy(all)
        }
    }

    /// About the model of the agent, and about the one of its reviewer.
    fn local_notes(&self) -> [Option<&LocalNote>; 2] {
        self.of_both(|id, model| self.offer.local(id, model))
    }

    /// The services that run these two models.
    fn receivers(&self) -> [Option<String>; 2] {
        self.of_both(|id, model| self.offer.note(id, model)?.receiver.as_deref().map(clean))
    }

    /// What is known about the program and the model of the agent, and about those of its
    /// reviewer.
    fn of_both<T>(&self, of: impl Fn(&str, Option<&str>) -> Option<T>) -> [Option<T>; 2] {
        let Some(agent) = self.agent() else {
            return [None, None];
        };
        match self.alone() {
            _ if !self.is_alone => [of(&agent.id, agent.model.as_deref()), None],
            Some(Alone { model, reviewer }) => [
                of(&agent.id, model.as_deref()),
                of(&reviewer.id, reviewer.model.as_deref()),
            ],
            None => [None, None],
        }
    }

    /// How the agent works by itself, if the user has chosen that and it can.
    pub(super) fn alone(&self) -> Option<&Alone> {
        let agent = self.agent().filter(|_| self.is_alone)?;
        agent.by_itself.as_ref().ok()
    }
}
