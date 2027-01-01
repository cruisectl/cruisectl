//! What can follow a deed that was done, such as deleting the branch after a merge. Each
//! is a question of its own, and none is asked before it makes sense.

use super::{Asked, DeedPart, OpenForm};
use crate::domain::work::WorkId;
use crate::domain::{
    Action, Column, Deed, Pr, PrId, Sha, Snapshot, Story, StoryKey, StoryService, in_quotes,
    is_done,
};
use crate::ui::app::questions::{Answer, Question};
use crate::ui::app::{Effect, Engine};
use crate::ui::forms::After;
use crate::ui::text::clean;

#[derive(Debug)]
pub(in crate::ui::app) struct Offer {
    what: After,
    /// The GitHub login of the deed before.
    me: Option<String>,
    /// The merge that has to be in the snapshot first.
    merged: Option<(PrId, Sha)>,
}

#[derive(Debug, PartialEq, Eq)]
enum When {
    Now,
    Later,
    Never,
}

impl Offer {
    pub fn is_about_story(&self) -> bool {
        matches!(self.what, After::Finish(_) | After::GoBack(_))
    }

    fn when(&self, s: &Snapshot) -> When {
        let me = s.github_me.as_ref().map(|me| &me.id);
        if matches!(self.what, After::Deed(_) | After::DraftAgain(_)) && me != self.me.as_ref() {
            return When::Never;
        }
        let Some((id, head)) = &self.merged else {
            return When::Now;
        };
        match s.prs.iter().find(|pr| pr.id == *id) {
            // It can wait in a queue for a long time.
            Some(pr) if pr.is_open() => When::Later,
            Some(pr) if pr.is_merged() && pr.head == *head => When::Now,
            _ if s.is_cut => When::Later,
            _ => When::Never,
        }
    }
}

impl DeedPart<'_> {
    /// The deed of the form was done.
    pub fn finish_form(&mut self, id: u64, asked: &Asked) {
        let is_its = |form: &&OpenForm| form.waits_for == Some(id);
        let aside = self.mine.aside.iter().find(is_its);
        let open = self
            .around
            .front
            .dialogs
            .iter()
            .find_map(|dialog| match dialog {
                super::Dialog::Form(form) => Some(&**form).filter(is_its),
                _ => None,
            });
        let after = aside.or(open).map(|form| form.form.after());
        self.keep_offers(
            after.unwrap_or_default(),
            asked.me.as_ref(),
            Some(&asked.errand.deed),
        );
        self.drop_form(id);
    }

    /// The same for a form whose deed took longer.
    pub fn finish_aside(&mut self, form: &OpenForm) {
        if let Some(deed) = &form.sent {
            self.keep_offers(form.form.after(), form.me.as_ref(), Some(deed));
        }
    }

    fn keep_offers(&mut self, after: Vec<After>, me: Option<&String>, deed: Option<&Deed>) {
        let merged = match deed {
            Some(Deed::Merge { pr, head, .. }) => Some((pr.clone(), head.clone())),
            _ => None,
        };
        self.mine.offers.extend(after.into_iter().map(|what| Offer {
            what,
            me: me.cloned(),
            merged: merged.clone(),
        }));
    }

    /// The agent goes on with what the team has. So the pull request can be a draft again, and
    /// the story go back to where the board has the work.
    pub fn offer_way_back(&mut self, work: WorkId) {
        let Some(s) = self.around.snapshot else {
            return;
        };
        let mut works = s.works.iter().flatten();
        let Some(work) = works.find(|its| its.id == work) else {
            return;
        };
        let draft = work.pr.clone().map(After::DraftAgain);
        let is_here = s.is_same_site(work.account.as_ref());
        let story = is_here.then(|| After::GoBack(work.story.clone()));
        let after = draft.into_iter().chain(story).collect();
        let me = s.github_me.as_ref().map(|me| me.id.clone());
        self.keep_offers(after, me.as_ref(), None);
    }

    /// The next question, if one makes sense now.
    pub fn make_offer(&mut self) -> Vec<Effect> {
        let front = &*self.around.front;
        let is_busy = !front.dialogs.is_empty() || !self.mine.asked.is_empty();
        let Some(snapshot) = self.around.snapshot else {
            return Vec::new();
        };
        if is_busy || front.engine != Engine::Connected {
            return Vec::new();
        }
        self.mine
            .offers
            .retain(|offer| offer.when(snapshot) != When::Never);
        let is_due = |offer: &Offer| offer.when(snapshot) == When::Now;
        let Some(place) = self.mine.offers.iter().position(is_due) else {
            return Vec::new();
        };
        let Offer { what, me, merged } = self.mine.offers.remove(place);
        match what {
            // The engine has its own question about it.
            After::Deed(deed) => self.send_new(me, deed.into()),
            After::Finish(key) => {
                let question = merged.and_then(|(pr, _)| finish(&key, &pr, snapshot));
                if let Some(question) = question {
                    self.around.front.ask_later(question);
                }
                Vec::new()
            }
            After::DraftAgain(pr) => {
                let deed = draft_again(&pr, snapshot);
                deed.map(|deed| self.send_new(me, deed.into()))
                    .unwrap_or_default()
            }
            After::GoBack(key) => {
                let question = go_back(&key, snapshot);
                self.around.front.dialogs.extend(question.map(Into::into));
                Vec::new()
            }
        }
    }
}

/// Whether the work on the story surely ends with this merge.
fn ends_with(key: &StoryKey, merged: &PrId, s: &Snapshot) -> bool {
    let Some(pr) = s.prs.iter().find(|pr| pr.id == *merged) else {
        return false;
    };
    let is_its = |pr: &Pr| pr.story.as_ref() == Some(key);
    let is_sure = is_its(pr) && pr.link.is_sure();
    let repo = s.repos.iter().find(|repo| repo.id == merged.repo);
    let default = repo.and_then(|repo| repo.default_branch.as_ref());
    let has_other = s.prs.iter().any(|pr| pr.is_open() && is_its(pr));
    is_sure && default == Some(&pr.base) && !has_other
}

/// With its newest commit, which the agent can have pushed just now. `None` if it is over
/// or a draft already.
fn draft_again(id: &PrId, s: &Snapshot) -> Option<Deed> {
    let pr = s.prs.iter().find(|pr| pr.id == *id)?;
    (pr.is_open() && !pr.draft).then(|| Deed::SetDraft {
        pr: pr.id.clone(),
        head: pr.head.clone(),
        draft: true,
    })
}

/// `None` if the story isn't behind the column of the work, or if nobody knows which that is.
fn go_back(key: &StoryKey, s: &Snapshot) -> Option<Question> {
    let story = s.stories.iter().find(|story| story.key == *key)?;
    let to = s.column_of_work()?;
    if is_done(s, story) || s.column_of(story)? <= to {
        return None;
    }
    let column = s.columns.get(to)?;
    let action = Action::move_story(key.clone(), column.statuses.first()?.clone());
    let text = vec![
        format!("The agent works on {} again.", clean(&key.0)),
        way(story, column),
    ];
    Some(Question::new(text, Answer::Move(Box::new(action))))
}

fn way(story: &Story, column: &Column) -> String {
    format!(
        "Move the story from {} to {}?",
        in_quotes(&story.status.name),
        in_quotes(&column.name)
    )
}

/// `None` if the story is done by now or its work goes on, or if nobody knows where it
/// would go. Not for issues, since GitHub closes them itself with a merge that names them.
fn finish(key: &StoryKey, merged: &PrId, s: &Snapshot) -> Option<Question> {
    let story = s.stories.iter().find(|story| story.key == *key)?;
    if s.service == StoryService::GitHub || is_done(s, story) || !ends_with(key, merged, s) {
        return None;
    }
    let column = s.columns.get(s.done_column()?)?;
    let action = Action::move_story(key.clone(), column.statuses.first()?.clone());
    let text = vec![
        format!("The pull request of {} is merged.", clean(&key.0)),
        way(story, column),
    ];
    Some(Question::new(text, Answer::Move(Box::new(action))))
}
