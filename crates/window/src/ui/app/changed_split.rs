//! `:split change`: the user changes the parts that an AI has proposed.

use super::questions::{Answer, Question};
use super::review_hints::{Advice, NoAdvice};
use super::{App, Effect};
use crate::domain::{AiRequest, KnownSplit, SplitChange, StoryAnswer, Subject};
use crate::ui::command::Cmd;
use crate::ui::forms;
use crate::ui::hits::Target;

const ENTRY: &str = "Change the parts (:split change)";
const ANEW: &str = "You have changed the parts of this split. If the AI proposes it anew, your \
                    changes are gone. Ask it anyway?";

/// Why there are no parts that the user could change.
#[derive(Clone, Copy, PartialEq, Eq)]
enum NoParts {
    Page(NoAdvice),
    NotHere,
    NotRead,
    NotAsked,
    OneWhole,
    Older,
}

impl NoParts {
    fn message(self) -> &'static str {
        match self {
            Self::Page(why) => why.message(),
            Self::NotHere => "How to split this isn't here yet. Try again in a moment.",
            Self::NotRead => "cruisectl couldn't read how to split this. It tries again by itself.",
            Self::NotAsked => "Nobody has said yet how to split this. :split asks an AI.",
            Self::OneWhole => "The AI would leave this as one pull request, so there are no parts.",
            Self::Older => "These parts are about an older commit. :split asks again.",
        }
    }

    fn short(self) -> &'static str {
        match self {
            Self::Page(why) => why.short(),
            Self::NotHere => "how to split it isn't here yet",
            Self::NotRead => "how to split it couldn't be read",
            Self::NotAsked => "ask an AI with :split first",
            Self::OneWhole => "the AI would leave it as one",
            Self::Older => "it's about an older commit",
        }
    }
}

impl App {
    /// The changes of the user are nowhere else, so they go only after a yes.
    pub(super) fn propose_split(&mut self) -> Vec<Effect> {
        let known = self.known_split().ok();
        let changed = known.filter(|known| known.said.by_ai.is_some());
        let parts = changed.map(|known| known.said.parts.clone());
        if let Some(parts) = parts
            && self.advice_under_way(Advice::Split).is_none()
        {
            let question = Question::new(vec![ANEW.into()], Answer::SplitAnew(parts));
            self.front.dialogs.push_front(question.into());
            return Vec::new();
        }
        self.run_advice(Advice::Split)
    }

    pub(super) fn change_split(&mut self) -> Vec<Effect> {
        match self.parts_to_change() {
            Ok(known) => {
                let form = forms::split::open(known);
                self.show_form(form, None)
            }
            Err(why) => {
                self.front.messages.inform(why.message());
                Vec::new()
            }
        }
    }

    pub(super) fn no_parts(&self) -> Option<&'static str> {
        self.parts_to_change().err().map(NoParts::short)
    }

    /// The last row has no room for it.
    pub(super) fn parts_entry(&self) -> Option<(String, Target)> {
        let is_possible = self.parts_to_change().is_ok() && !self.shows_no_item();
        is_possible.then(|| (ENTRY.into(), Target::Cmd(Cmd::ChangeSplit)))
    }

    fn parts_to_change(&self) -> Result<&KnownSplit, NoParts> {
        let (_, head) = self.pr_for_advice().map_err(NoParts::Page)?;
        let known = self.known_split()?;
        if known.head != head {
            return Err(NoParts::Older);
        }
        if known.said.is_one_whole() {
            return Err(NoParts::OneWhole);
        }
        Ok(known)
    }

    /// Also one about an older commit.
    fn known_split(&self) -> Result<&KnownSplit, NoParts> {
        let (pr, _) = self.pr_for_advice().map_err(NoParts::Page)?;
        let detail = self.detail.as_ref();
        let looks = detail.ok_or(NoParts::NotHere)?.looks();
        looks.split(&pr).ok_or_else(|| {
            let at = Subject::Split(pr);
            if looks.read_at(&at).is_some() {
                NoParts::NotAsked
            } else if looks.has_failed(&[at]) {
                NoParts::NotRead
            } else {
                NoParts::NotHere
            }
        })
    }

    pub(super) fn keep_split(&mut self, change: SplitChange) -> Vec<Effect> {
        let at = Subject::Split(change.pr.clone());
        let request = AiRequest::ChangeSplit(Box::new(change));
        let effects = self.story_part().ask_about_said(at, request, "The split");
        let ask = (!effects.is_empty()).then_some(self.front.last_ask);
        if let Some(form) = self.front.form() {
            form.split_ask = ask;
        }
        effects
    }

    /// The form stays with all that the user has done in it if the engine didn't take it.
    pub(super) fn settle_split(&mut self, ask: u64, answer: &StoryAnswer) {
        let Some(form) = self.front.form().filter(|form| form.split_ask == Some(ask)) else {
            return;
        };
        form.split_ask = None;
        if matches!(answer, StoryAnswer::Done(_)) {
            self.front.close_form();
        }
    }
}
