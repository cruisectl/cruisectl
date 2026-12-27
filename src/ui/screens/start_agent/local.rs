//! Who sees the code if an agent works with a model on this computer.

use super::AgentSheet;
use super::draw::named;
use crate::domain::{Alone, LocalNote, Reviewer};
use crate::ui::text::clean;

const NOBODY_ELSE: &str = "As far as Ollama says, cruisectl sends your code to no AI service.";

/// Who gets the code of an agent whose model runs on this computer.
#[derive(Debug, PartialEq, Eq)]
enum Seen {
    /// That isn't sure, or its name says that a service gets it.
    Unknown,
    OnlyHere,
    /// These get it afterwards.
    AlsoBy(Vec<String>),
}

impl AgentSheet {
    /// Whether the form says that only models on this computer get the code.
    pub(super) fn is_only_here(&self) -> bool {
        self.seen() == Seen::OnlyHere
    }

    /// Nothing if the agent uses a service. A model on this computer is only good news if
    /// nobody else gets the code afterwards.
    pub(super) fn about_local(&self) -> Vec<String> {
        let who = match self.seen() {
            Seen::Unknown => None,
            Seen::OnlyHere => Some(NOBODY_ELSE.into()),
            Seen::AlsoBy(others) => Some(format!(
                "As far as Ollama says, the agent's model runs on this computer, but your code \
                 also goes to {}.",
                others.join(" and to ")
            )),
        };
        let mut warnings: Vec<&str> = Vec::new();
        let notes = self.local_notes();
        let notes = || notes.iter().flatten();
        let what = notes().filter_map(|note| note.warning.as_deref());
        // Two models often need the same.
        for text in what.chain(notes().filter_map(|note| note.advice.as_deref())) {
            if !warnings.contains(&text) {
                warnings.push(text);
            }
        }
        let warnings = Some(clean(&warnings.join(" "))).filter(|text| !text.is_empty());
        who.into_iter().chain(warnings).collect()
    }

    fn seen(&self) -> Seen {
        let is_here = |note: Option<&LocalNote>| note.is_some_and(|note| note.is_here);
        let [writer, second] = self.local_notes();
        if !is_here(writer) {
            return Seen::Unknown;
        }
        let mut others = Vec::new();
        if let Some(alone) = self.alone().filter(|_| !is_here(second)) {
            let Reviewer { id, name, model } = &alone.reviewer;
            // The review is described above, with the model. Only the same program needs it here.
            let is_same = self.agent().is_some_and(|agent| agent.id == *id);
            others.push(named(name, model.as_deref().filter(|_| is_same)));
        }
        if self.is_alone && self.repo().is_some_and(|repo| repo.asks_copilot) {
            others.push("Copilot".into());
        }
        if others.is_empty() {
            Seen::OnlyHere
        } else {
            Seen::AlsoBy(others)
        }
    }

    /// About the model of the agent, and about the one of its reviewer.
    fn local_notes(&self) -> [Option<&LocalNote>; 2] {
        let Some(agent) = self.agent() else {
            return [None, None];
        };
        let note = |id: &str, model: &Option<String>| self.offer.local(id, model.as_deref());
        match self.alone() {
            _ if !self.is_alone => [note(&agent.id, &agent.model), None],
            Some(Alone { model, reviewer }) => {
                [note(&agent.id, model), note(&reviewer.id, &reviewer.model)]
            }
            None => [None, None],
        }
    }

    /// How the agent works by itself, if the user has chosen that and it can.
    fn alone(&self) -> Option<&Alone> {
        let agent = self.agent().filter(|_| self.is_alone)?;
        agent.by_itself.as_ref().ok()
    }
}
