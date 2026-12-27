//! What a work hears, and what the user reads, when its pull request goes to the team.

use super::Order;
use crate::domain::work::{Told, WorkId};
use crate::domain::{Content, Owners, PrId, Subject, ToTeam, told_to};
use crate::engine::Engine;
use crate::engine::look::LOGIN_CHANGED;
use crate::protocol::ActionOutcome;

impl Engine {
    /// The work on the pull request, and what the user has agreed to leave as it is. `None`
    /// if there is none, or if the user hasn't agreed now.
    pub(super) fn listener(&self, order: &Order, has_agreed: bool) -> Option<(WorkId, Told)> {
        has_agreed.then(|| told_to(&order.errand, &self.updates().borrow()))?
    }

    /// Tells the work if the team has it now. Otherwise it learns that from GitHub, and asks
    /// about all that is left.
    pub(super) async fn tell_work(&self, listener: (WorkId, Told), outcome: &ActionOutcome) {
        let (work, told) = listener;
        if let ActionOutcome::Made { .. } = outcome
            && let Err(why) = self.work_was_sent(work, told).await
        {
            tracing::warn!("a work didn't hear that the team has it: {why}");
        }
    }

    /// Without an answer of GitHub, the user has to know that, but can still send it. The
    /// error is for the user.
    pub(in crate::engine) async fn notes_for_team(&self, pr: PrId) -> Result<ToTeam, String> {
        let github = self.ports().github.clone();
        let login = *self.github_logins().borrow();
        let at = Subject::ToTeam(pr.clone());
        let ask = async move { github.look(&at).await };
        let owners = self.ask_github_for_user(login, ask);
        let (work, owners) = tokio::join!(self.left_as_it_is(&pr), owners);
        let owners = match owners {
            Ok(Content::ToTeam(team)) => team.owners,
            Ok(_) => unread("GitHub's answer can't be read."),
            Err(why) if why == LOGIN_CHANGED => return Err(why),
            Err(why) => unread(&why),
        };
        Ok(ToTeam { owners, work })
    }
}

fn unread(why: &str) -> Owners {
    Owners {
        names: Vec::new(),
        unread: Some(why.into()),
    }
}
