//! What a work hears, and what the user reads, when its pull request goes to the team.

use super::words::End;
use super::{Order, is_sure};
use crate::domain::work::{Told, Wish, WorkId};
use crate::domain::{Content, HowBig, Most, Owners, PrId, Subject, ToTeam, told_to};
use crate::engine::Engine;
use crate::engine::look::LOGIN_CHANGED;
use crate::engine::review_story::in_time;

impl Engine {
    /// The work on the pull request, and what the question says about it now.
    pub(super) fn listener(&self, order: &Order) -> Option<(WorkId, Told)> {
        told_to(&order.errand, &self.updates().borrow())
    }

    /// The same, once the work does nothing any more that others could see. Only then is
    /// what the user agrees to also what the team gets. An error is for the user.
    pub(super) async fn still_listener(
        &self,
        order: &Order,
    ) -> Result<Option<(WorkId, Told)>, String> {
        let Some((work, _)) = self.listener(order) else {
            return Ok(None);
        };
        self.stand_still(work).await?;
        Ok(self.listener(order).or(Some((work, Told::default()))))
    }

    /// Tells the work what became of its pull request. `None` if nothing went out.
    pub(super) async fn tell_work(&self, listener: Option<(WorkId, Told)>, end: Option<&End>) {
        let Some((work, told)) = listener else {
            return;
        };
        let wish = match end {
            Some(End::Made(made) | End::OneOf(made)) if is_sure(made) => Wish::Sent(told),
            None | Some(End::Not(_) | End::Absent(_)) => Wish::NotSent,
            Some(_) => Wish::MaybeSent,
        };
        self.end_of_sending(work, wish).await;
    }

    /// Without an answer of GitHub, the user has to know that, but can still send it. The
    /// error is for the user.
    pub(in crate::engine) async fn notes_for_team(&self, pr: PrId) -> Result<ToTeam, String> {
        let github = self.ports().github.clone();
        let login = *self.github_logins().borrow();
        let at = Subject::ToTeam(pr.clone());
        let id = pr.clone();
        let settings = github.clone();
        let ask = async move { github.look(&at).await };
        let known = self.ask_github_for_user(login, ask);
        let most = in_time(move || settings.most_lines(&pr.repo));
        let (work, known, most) = tokio::join!(self.left_as_it_is(&id), known, most);
        let known = match known {
            Ok(Content::ToTeam(team)) => *team,
            Ok(_) => unread("GitHub's answer can't be read."),
            Err(why) if why == LOGIN_CHANGED => return Err(why),
            Err(why) => unread(&why),
        };
        let most = most.map_or(Most::Unread, Most::of);
        let size = known.size.with_most(most);
        Ok(ToTeam {
            size,
            // Only the GitHub of the demo knows it, whose works are made up.
            work: work.or(known.work),
            owners: known.owners,
        })
    }
}

fn unread(why: &str) -> ToTeam {
    ToTeam {
        owners: Owners {
            names: Vec::new(),
            unread: Some(why.into()),
        },
        size: HowBig::Unread,
        work: None,
    }
}
