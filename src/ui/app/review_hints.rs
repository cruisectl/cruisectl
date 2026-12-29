//! `:hints`: an AI looks at the changes that the user reviews, and only they see what it says.

use uuid::Uuid;

use super::{App, Effect};
use crate::domain::{AiRequest, Pr, PrId, PutAway, Sha, Subject};
use crate::ui::command::Cmd;
use crate::ui::hits::Target;
use crate::ui::screens::detail::Detail;

/// For the menu that a right click opens.
const GET: &str = "Get hints from an AI (:hints)";
const STOP: &str = "Stop getting hints (:hints)";

/// Why there is nothing that an AI could look at.
#[derive(Clone, Copy, PartialEq, Eq)]
enum NoHints {
    NoPr,
    OtherTab,
    Closed,
    NotRead,
}

impl NoHints {
    fn message(self) -> &'static str {
        match self {
            Self::NoPr | Self::OtherTab => "Open the Changes tab of a pull request first.",
            Self::Closed => "This pull request isn't open any more.",
            Self::NotRead => "The changes aren't here yet. Try again in a moment.",
        }
    }

    fn short(self) -> &'static str {
        match self {
            Self::NoPr => "open a pull request first",
            Self::OtherTab => "only in the Changes tab",
            Self::Closed => "it isn't open any more",
            Self::NotRead => "the changes aren't here yet",
        }
    }
}

impl App {
    /// The same command again stops it.
    pub(super) fn run_hints(&mut self) -> Vec<Effect> {
        // Also once the pull request is closed: it goes on, and costs usage.
        if let Some(id) = self.hints_under_way() {
            return self.stop_ai(id);
        }
        let (pr, head) = match self.pr_for_hints() {
            Ok(both) => both,
            Err(why) => {
                self.messages.inform(why.message());
                return Vec::new();
            }
        };
        let request = AiRequest::Hints {
            id: Uuid::new_v4(),
            pr,
            head,
            agreed: None,
        };
        let account = self.account();
        self.send_to_ai(account, request)
    }

    /// Puts the hint under the cursor away, or brings it back. `None` if there is none.
    pub(super) fn turn_hint(&mut self, cmd: Cmd) -> Option<Vec<Effect>> {
        let wish = self.hint_to_turn(cmd)?;
        let at = Subject::Hints(wish.pr.clone());
        let request = AiRequest::PutAway(Box::new(wish));
        Some(self.ask_about_said(at, request, "The hint"))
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
    pub(super) fn no_hints(&self) -> Option<&'static str> {
        self.pr_for_hints().err().map(NoHints::short)
    }

    /// The pull request whose changes are in front, and their commit. The hints have to be
    /// about what the user sees.
    fn pr_for_hints(&self) -> Result<(PrId, Sha), NoHints> {
        let (detail, pr) = self.pr_in_changes()?;
        if !pr.is_open() {
            return Err(NoHints::Closed);
        }
        let changes = detail.looks().changes(&pr.id).ok_or(NoHints::NotRead)?;
        Ok((pr.id.clone(), changes.head.clone()))
    }

    fn pr_in_changes(&self) -> Result<(&Detail, &Pr), NoHints> {
        let both = self.detail.as_ref().zip(self.snapshot.as_ref());
        let (detail, snapshot) = both.ok_or(NoHints::NoPr)?;
        // The page of a story is no pull request, but one can be in another tab.
        let page = detail
            .page(snapshot)
            .filter(|(_, is_in_changes)| *is_in_changes);
        let (pr, _) = page.ok_or(NoHints::OtherTab)?;
        Ok((detail, pr))
    }

    /// For the pull request in front.
    fn hints_under_way(&self) -> Option<Uuid> {
        let (_, of) = self.pr_in_changes().ok()?;
        self.request_under_way(|wanted| match wanted {
            AiRequest::Hints { id, pr, .. } if *pr == of.id => Some(*id),
            _ => None,
        })
    }

    /// The hints have no room for it.
    pub(super) fn hints_entry(&self) -> Option<(String, Target)> {
        if self.shows_no_item() {
            return None;
        }
        let text = if self.hints_under_way().is_some() {
            STOP
        } else {
            self.pr_for_hints().ok()?;
            GET
        };
        Some((text.into(), Target::Cmd(Cmd::Hints)))
    }

    /// What an AI said is on the way to the screen, which would only ask for it again later.
    pub(super) fn on_said(&mut self, at: &Subject, text: &str) {
        self.read_in_all(at);
        let place = match at {
            Subject::Replies(_) => "Its answers stand below the comments.",
            _ => "Its hints stand above the files.",
        };
        self.messages.inform(&format!("{text} {place}"));
    }
}
