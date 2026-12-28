//! The place where the cause of a reason is to be seen.

use super::pager::Pager;
use super::subject::Subject;
use super::{Detail, Tab, checks, review, work};
use crate::domain::Snapshot;
use crate::domain::stuck::{StuckBy, StuckPlace, StuckReason};

impl Detail {
    /// Goes to the tab with the cause, and there to its rows if they can be found.
    pub(in crate::ui) fn show_cause(&mut self, reason: &StuckReason, s: &Snapshot) {
        let Some(subject) = Subject::find(&self.item, s) else {
            return;
        };
        let (tab, part) = match &reason.opens {
            StuckPlace::Story => (Tab::Overview, Some("state".into())),
            StuckPlace::Session(id) => {
                // The newest one has its question at the end, where the tab begins anyway.
                let newest = subject.newest_session().map(|session| session.id);
                let is_at_end = subject.works.is_empty() && newest == Some(*id);
                let part = (!is_at_end).then(|| format!("session {id}"));
                (Tab::Agent, part)
            }
            StuckPlace::Work(id) => (Tab::Agent, Some(work::part(*id))),
            StuckPlace::Pr => {
                let pr = reason.pr.as_ref();
                (Tab::Overview, pr.map(|id| format!("pr {id}")))
            }
            StuckPlace::Checks => {
                let never_started = matches!(reason.why, StuckBy::Check { state: None, .. });
                let part = if never_started { "missing" } else { "others" };
                (Tab::Checks, Some(part.into()))
            }
            StuckPlace::Run { run, .. } => (Tab::Checks, Some(checks::part(*run))),
            StuckPlace::Web(_) => (Tab::Checks, Some("others".into())),
            StuckPlace::Talk(remark) => {
                let part = remark.as_ref().map(review::part_of_id);
                (Tab::Review, part)
            }
        };
        self.picked.end_selection();
        if let Some(pr) = reason.pr.clone().filter(|pr| Some(pr) != self.pr.as_ref()) {
            self.go_to_pr(pr);
        }
        self.tab = tab;
        self.pagers[tab.index()] = part.map(Pager::at_part).unwrap_or_default();
    }
}
