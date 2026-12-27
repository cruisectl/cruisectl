//! What the chosen agent can't do, and what it needs first. One that can do all shows nothing.

use super::AgentSheet;
use crate::domain::{AgentNote, ByItself, Price};
use crate::ui::text::clean;

const NO_WAY_BACK: &str = "Once it has ended, its conversation can't go on.";
const HOW: &str = "Start it, and cruisectl shows the command for that.";

impl AgentSheet {
    /// How far it goes before it asks, such as `4 hours or $20`, and what doesn't count there.
    pub(super) fn limits(&self, limits: ByItself) -> (String, String) {
        let ByItself { hours, dollars } = limits;
        let hours = match hours {
            1 => "1 hour".into(),
            hours => format!("{hours} hours"),
        };
        let both = self.notes();
        let named = |price: Price| {
            let mut names: Vec<&str> = Vec::new();
            for (name, note) in &both {
                if note.price == price && !names.contains(&&**name) {
                    names.push(name);
                }
            }
            names
        };
        let untold = named(Price::Untold);
        if !both.is_empty() && both.iter().all(|(_, note)| note.price == Price::Untold) {
            let who = match &untold[..] {
                [one] => format!("{one} doesn't say what it costs"),
                more => format!("{} don't say what they cost", more.join(" and ")),
            };
            return (hours, format!("{who}, so there is no limit in dollars."));
        }
        let untold = untold
            .into_iter()
            .map(|name| format!("{name} doesn't say what it costs, so that doesn't count."));
        let some = named(Price::TellsSome)
            .into_iter()
            .map(|name| format!("What {name} costs only counts if it knows the price."));
        let uncounted: Vec<String> = untold.chain(some).collect();
        (format!("{hours} or ${dollars}"), uncounted.join(" "))
    }

    /// What the user has to get first, and what won't be possible later.
    pub(super) fn about_agent(&self) -> Vec<String> {
        let both = self.notes();
        let mut texts: Vec<String> = Vec::new();
        for needs in both.iter().filter_map(|(_, note)| note.needs.as_ref()) {
            let text = format!("{} {HOW}", clean(needs));
            // Both can be the same program.
            if !texts.contains(&text) {
                texts.push(text);
            }
        }
        if !self.is_alone && both.iter().any(|(_, note)| !note.goes_on) {
            texts.push(NO_WAY_BACK.into());
        }
        texts
    }

    /// About the agent and, if it works by itself, the one that reviews, with their names.
    fn notes(&self) -> Vec<(String, &AgentNote)> {
        let note = |id: &str, name: &str, model: &Option<String>| {
            let note = self.offer.note(id, model.as_deref())?;
            Some((clean(name), note))
        };
        let Some(agent) = self.agent() else {
            return Vec::new();
        };
        let both = match self.alone() {
            Some(alone) => {
                let second = &alone.reviewer;
                [
                    note(&agent.id, &agent.name, &alone.model),
                    note(&second.id, &second.name, &second.model),
                ]
            }
            // It can't work by itself, and the form says why.
            None if self.is_alone => [None, None],
            None => [note(&agent.id, &agent.name, &agent.model), None],
        };
        both.into_iter().flatten().collect()
    }
}
