//! What the chosen agent can't do, and what it needs first. One that can do all shows nothing.

use super::AgentSheet;
use crate::domain::{AgentNote, ByItself, Price};
use crate::ui::text::clean;

const NO_WAY_BACK: &str = "Once it has ended, its conversation can't go on.";
pub(super) const HOW: &str = "Start it, and cruisectl shows the command for that.";

/// How much is told. It only informs, so in a small window it gives way to the start.
#[derive(Clone, Copy)]
pub(super) enum Detail {
    Whole,
    /// The first sentence of each.
    Short,
    /// Only what the user has to get.
    Needs,
    Nothing,
}

struct Noted<'a> {
    name: String,
    note: &'a AgentNote,
    /// It comes second, after the work is pushed.
    reviews: bool,
}

impl AgentSheet {
    /// How far it goes before it asks, such as `4 hours or $20`, and what doesn't count there.
    pub(super) fn limits(&self, limits: ByItself) -> (String, String) {
        let ByItself {
            hours,
            dollars,
            million_tokens,
        } = limits;
        let hours = match hours {
            1 => "1 hour".into(),
            hours => format!("{hours} hours"),
        };
        let both = self.notes();
        let named = |price: Price| {
            let mut names: Vec<&str> = Vec::new();
            for Noted { name, note, .. } in &both {
                if note.price == price && !names.contains(&&**name) {
                    names.push(name);
                }
            }
            names
        };
        let untold = named(Price::Untold);
        if !both.is_empty() && both.iter().all(|noted| noted.note.price == Price::Untold) {
            let who = match &untold[..] {
                [one] => format!("{one} doesn't say what it costs"),
                more => format!("{} don't say what they cost", more.join(" and ")),
            };
            return (
                format!("{hours} or {million_tokens} million tokens"),
                format!("{who}, so there is no limit in dollars."),
            );
        }
        let untold = untold
            .into_iter()
            .map(|name| format!("{name} doesn't say what it costs, so tokens count too."));
        let some = named(Price::TellsSome)
            .into_iter()
            .map(|name| format!("{name} only knows some prices. Without one, tokens count too."));
        let uncounted: Vec<String> = untold.chain(some).collect();
        let all = if uncounted.is_empty() {
            format!("{hours} or ${dollars}")
        } else {
            format!("{hours}, ${dollars} or {million_tokens} million tokens")
        };
        (all, uncounted.join(" "))
    }

    /// What the user has to get first, and what won't be possible later.
    pub(super) fn about_agent(&self, detail: Detail) -> Vec<String> {
        let both = self.notes();
        let mut texts: Vec<String> = Vec::new();
        texts.extend(self.opened(detail));
        texts.extend(self.since_main(detail));
        texts.extend(self.passed_over(detail));
        for (at, noted) in both.iter().enumerate() {
            let Some(needs) = noted.note.needs.as_ref() else {
                continue;
            };
            // Both can need the same.
            let is_told = both[..at]
                .iter()
                .any(|other| other.note.needs.as_ref() == Some(needs));
            // Its command is below, and the user may have run it already.
            if is_told || self.has_command_for(needs) {
                continue;
            }
            let needs = clean(needs);
            texts.push(match detail {
                Detail::Whole if noted.reviews => format!(
                    "{needs} Without it, the work stops before the review. To get the command, \
                     start {} in a terminal.",
                    noted.name
                ),
                Detail::Whole => format!("{needs} {HOW}"),
                Detail::Short | Detail::Needs => first_sentence(&needs).into(),
                Detail::Nothing => continue,
            });
        }
        let ends = !self.is_alone && both.iter().any(|noted| !noted.note.goes_on);
        if ends && matches!(detail, Detail::Whole) {
            texts.push(NO_WAY_BACK.into());
        }
        texts
    }

    /// The user agrees to this, so some of it is there in each window.
    fn opened(&self, detail: Detail) -> Option<String> {
        let told = clean(self.repo()?.opened.as_deref()?);
        match detail {
            Detail::Whole => Some(told),
            Detail::Short | Detail::Needs | Detail::Nothing => Some(first_sentence(&told).into()),
        }
    }

    /// An agent that works by itself always begins a new branch, or asks.
    fn since_main(&self, detail: Detail) -> Option<String> {
        let told = self.repo()?.since_main.as_deref();
        let told = clean(told.filter(|_| !self.is_alone)?);
        match detail {
            Detail::Whole => Some(told),
            Detail::Short | Detail::Needs => Some(first_sentence(&told).into()),
            Detail::Nothing => None,
        }
    }

    /// Why the form begins with another agent than the settings name. Whoever has chosen one
    /// doesn't need it.
    fn passed_over(&self, detail: Detail) -> Option<String> {
        let why = self.repo()?.passed_over.as_deref();
        let why = clean(why.filter(|_| self.agent == 0)?);
        match detail {
            Detail::Whole => Some(why),
            Detail::Short => Some(first_sentence(&why).into()),
            Detail::Needs | Detail::Nothing => None,
        }
    }

    /// Whether the form shows the command that gets the user what an agent needs.
    fn has_command_for(&self, needs: &str) -> bool {
        let command = self.problem.as_ref().and_then(|x| x.command.as_ref());
        command.is_some_and(|command| command.gets.as_deref() == Some(needs))
    }

    /// About the agent and, if it works by itself, the one that reviews.
    fn notes(&self) -> Vec<Noted<'_>> {
        let noted = |id: &str, name: &str, model: &Option<String>, reviews| {
            let note = self.offer.note(id, model.as_deref())?;
            Some(Noted {
                name: clean(name),
                note,
                reviews,
            })
        };
        let Some(agent) = self.agent() else {
            return Vec::new();
        };
        let both = match self.alone() {
            Some(alone) => {
                let second = &alone.reviewer;
                [
                    noted(&agent.id, &agent.name, &alone.model, false),
                    noted(&second.id, &second.name, &second.model, true),
                ]
            }
            // It can't work by itself, and the form says why.
            None if self.is_alone => [None, None],
            None => [noted(&agent.id, &agent.name, &agent.model, false), None],
        };
        both.into_iter().flatten().collect()
    }
}

fn first_sentence(text: &str) -> &str {
    text.find(". ").map_or(text, |end| &text[..=end])
}
