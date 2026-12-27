//! Who sees the code if an agent works with a model on this computer.

use super::AgentSheet;
use super::draw::named;
use crate::domain::LocalNote;
use crate::ui::text::clean;

const ONE_HERE: &str = "As far as Ollama says, the model runs on this computer, so cruisectl sends \
    your code to no AI service.";
const BOTH_HERE: &str = "As far as Ollama says, both models run on this computer, so cruisectl \
    sends your code to no AI service.";

impl AgentSheet {
    /// Nothing if the agent uses a service, since its name says so. A model on this computer
    /// is only good news if nobody else gets the code afterwards.
    pub(super) fn about_local(&self) -> Vec<String> {
        let Some((repo, agent)) = self.repo().zip(self.agent()) else {
            return Vec::new();
        };
        let alone = agent.by_itself.as_ref().ok().filter(|_| self.is_alone);
        if self.is_alone && alone.is_none() {
            return Vec::new();
        }
        let model = alone.map_or(&agent.model, |alone| &alone.model);
        let writer = self.offer.local(&agent.id, model.as_deref());
        let reviewer = alone.map(|alone| &alone.reviewer);
        let second =
            reviewer.and_then(|second| self.offer.local(&second.id, second.model.as_deref()));

        let is_here = |note: Option<&LocalNote>| note.is_some_and(|note| note.is_here);
        let mut others = Vec::new();
        if let Some(reviewer) = reviewer.filter(|_| !is_here(second)) {
            others.push(named(&reviewer.name, reviewer.model.as_deref()));
        }
        if alone.is_some() && repo.asks_copilot {
            others.push("Copilot".into());
        }
        let mut texts = Vec::new();
        if is_here(writer) {
            texts.push(match &others[..] {
                [] if second.is_some_and(|second| Some(second) != writer) => BOTH_HERE.into(),
                [] => ONE_HERE.into(),
                others => format!(
                    "The model of the agent runs on this computer, but your code also goes to {}.",
                    others.join(" and to ")
                ),
            });
        }
        let second = second.filter(|second| Some(*second) != writer);
        let warnings = [writer, second].into_iter().flatten();
        texts.extend(warnings.filter_map(|note| note.warning.as_deref().map(clean)));
        texts
    }
}
