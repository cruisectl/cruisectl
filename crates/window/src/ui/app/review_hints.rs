//! `:hints` and `:split`: an AI looks at the changes in front of the user, and only they see
//! what it says.

use uuid::Uuid;

use super::{App, Effect};
use crate::domain::{AiRequest, Pr, PrId, ProposedPart, PutAway, Sha, Subject};
use crate::ui::command::Cmd;
use crate::ui::hits::Target;
use crate::ui::notices::{
    CHANGES_NOT_HERE, PR_IS_OVER, WHY_NO_PR, WHY_ONLY_IN_CHANGES, WHY_PR_IS_OVER,
};
use crate::ui::screens::detail::Detail;

/// What an AI can say about changes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Advice {
    /// Where to look closely.
    Hints,
    /// How they could become several pull requests.
    Split,
}

impl Advice {
    const ALL: [Self; 2] = [Self::Hints, Self::Split];

    fn cmd(self) -> Cmd {
        match self {
            Self::Hints => Cmd::Hints,
            Self::Split => Cmd::ProposeSplit,
        }
    }

    fn request(self, pr: PrId, head: Sha, gives_up: Option<Vec<ProposedPart>>) -> AiRequest {
        let (id, agreed) = (Uuid::new_v4(), None);
        match self {
            Self::Hints => AiRequest::Hints {
                id,
                pr,
                head,
                agreed,
            },
            Self::Split => AiRequest::Split {
                id,
                pr,
                head,
                agreed,
                gives_up,
            },
        }
    }

    /// For the menu that a right click opens.
    fn entry(self, is_under_way: bool) -> &'static str {
        match (self, is_under_way) {
            (Self::Hints, false) => "Get hints from an AI (:hints)",
            (Self::Hints, true) => "Stop getting hints (:hints)",
            (Self::Split, false) => "Ask an AI how to split it (:split)",
            (Self::Split, true) => "Stop asking how to split it (:split)",
        }
    }
}

/// Why there is nothing that an AI could look at.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum NoAdvice {
    NoPr,
    OtherTab,
    Closed,
    NotRead,
}

impl NoAdvice {
    pub(super) fn message(self) -> &'static str {
        match self {
            Self::NoPr | Self::OtherTab => "Open the Changes tab of a pull request first.",
            Self::Closed => PR_IS_OVER,
            Self::NotRead => CHANGES_NOT_HERE,
        }
    }

    pub(super) fn short(self) -> &'static str {
        match self {
            Self::NoPr => WHY_NO_PR,
            Self::OtherTab => WHY_ONLY_IN_CHANGES,
            Self::Closed => WHY_PR_IS_OVER,
            Self::NotRead => "the changes aren't here yet",
        }
    }
}

impl App {
    /// The same command again stops it.
    pub(super) fn run_advice(&mut self, advice: Advice) -> Vec<Effect> {
        self.run_advice_without(advice, None)
    }

    /// The same if the user gives up these parts of a split for it.
    pub(super) fn run_advice_without(
        &mut self,
        advice: Advice,
        parts: Option<Vec<ProposedPart>>,
    ) -> Vec<Effect> {
        // Also once the pull request is closed: it goes on, and costs usage.
        if let Some(id) = self.advice_under_way(advice) {
            return self.story_part().stop_ai(id);
        }
        let (pr, head) = match self.pr_for_advice() {
            Ok(both) => both,
            Err(why) => {
                self.front.messages.inform(why.message());
                return Vec::new();
            }
        };
        let account = self.account();
        self.send_to_ai(account, advice.request(pr, head, parts))
    }

    /// Puts the hint under the cursor away, or brings it back. `None` if there is none.
    pub(super) fn turn_hint(&mut self, cmd: Cmd) -> Option<Vec<Effect>> {
        let wish = self.hint_to_turn(cmd)?;
        let at = Subject::Hints(wish.pr.clone());
        let request = AiRequest::PutAway(Box::new(wish));
        Some(self.story_part().ask_about_said(at, request, "The hint"))
    }

    /// Whether the command is about the hint under the cursor.
    pub(super) fn hint_to_turn(&self, cmd: Cmd) -> Option<PutAway> {
        if cmd != Cmd::Stop {
            return None;
        }
        self.detail.as_ref()?.hint_to_turn(self.snapshot.as_ref()?)
    }

    /// For the menus. On a hint, the key doesn't ask for changes.
    pub(super) fn hint_entry(&self, cmd: Cmd) -> Option<(String, Target)> {
        let what = if self.hint_to_turn(cmd)?.is_away {
            "Put the hint away"
        } else {
            "Bring the hint back"
        };
        let keys = self.keys_for(cmd);
        let label = keys.map_or_else(|| what.into(), |keys| format!("{what} ({keys})"));
        Some((label, Target::Cmd(cmd)))
    }

    /// Why there is nothing to look at, for the menu with all actions.
    pub(super) fn no_advice(&self) -> Option<&'static str> {
        self.pr_for_advice().err().map(NoAdvice::short)
    }

    /// The pull request whose changes are in front, and their commit. What the AI says has to
    /// be about what the user sees.
    pub(super) fn pr_for_advice(&self) -> Result<(PrId, Sha), NoAdvice> {
        let (detail, pr) = self.pr_in_changes()?;
        if !pr.is_open() {
            return Err(NoAdvice::Closed);
        }
        let changes = detail.looks().changes(&pr.id).ok_or(NoAdvice::NotRead)?;
        Ok((pr.id.clone(), changes.head.clone()))
    }

    fn pr_in_changes(&self) -> Result<(&Detail, &Pr), NoAdvice> {
        let both = self.detail.as_ref().zip(self.snapshot.as_ref());
        let (detail, snapshot) = both.ok_or(NoAdvice::NoPr)?;
        // The page of a story is no pull request, but one can be in another tab.
        let page = detail
            .page(snapshot)
            .filter(|(_, is_in_changes)| *is_in_changes);
        let (pr, _) = page.ok_or(NoAdvice::OtherTab)?;
        Ok((detail, pr))
    }

    /// For the pull request in front.
    pub(super) fn advice_under_way(&self, advice: Advice) -> Option<Uuid> {
        let (_, of) = self.pr_in_changes().ok()?;
        let ai = &self.new_stories.ai;
        ai.under_way(self.snapshot.as_ref(), |wanted| match (advice, wanted) {
            (Advice::Hints, AiRequest::Hints { id, pr, .. })
            | (Advice::Split, AiRequest::Split { id, pr, .. })
                if *pr == of.id =>
            {
                Some(*id)
            }
            _ => None,
        })
    }

    /// The last row has no room for them.
    pub(super) fn advice_entries(&self) -> impl Iterator<Item = (String, Target)> {
        let entry = |advice: Advice| {
            let is_under_way = self.advice_under_way(advice).is_some();
            let is_possible = is_under_way || self.pr_for_advice().is_ok();
            let entry = (advice.entry(is_under_way).into(), Target::Cmd(advice.cmd()));
            (is_possible && !self.shows_no_item()).then_some(entry)
        };
        Advice::ALL.into_iter().filter_map(entry)
    }

    /// What an AI said is on the way to the screen, which would only ask for it again later.
    pub(super) fn on_said(&mut self, at: &Subject, text: &str) {
        self.read_in_all(at);
        let place = match at {
            Subject::Replies(_) => "Its answers stand below the comments.",
            Subject::Split(_) => "Its proposal stands above the files.",
            Subject::Rules(_) => ":rules shows what it suggests.",
            _ => "Its hints stand above the files.",
        };
        self.front.messages.inform(&format!("{text} {place}"));
    }
}
