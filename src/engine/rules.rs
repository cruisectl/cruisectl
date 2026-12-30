//! Keeps what reviewers say about code, so that rules for a repo can come from it later.
//!
//! It takes only what somebody reads anyway: the user, or a work. So it asks GitHub for
//! nothing.

mod known;

use std::mem;

use jiff::Timestamp;

use super::Engine;
use super::state::State;
use super::trouble::Source;
use crate::domain::rule::comments_to_keep;
use crate::domain::{Content, Person, PrId, Subject, Talk};
use crate::secrets::Hidden;
use crate::store::{CommentsOfPr, Store};

pub(in crate::engine) use known::KnownComments;
pub use known::RulesOfRepos;

#[derive(Default)]
pub struct ReviewComments {
    /// The logins that must not be in them.
    hidden: Hidden,
    /// What the disk may lack, oldest first.
    unsaved: Vec<CommentsOfPr>,
    /// An open page reads the same again and again.
    last: Option<CommentsOfPr>,
}

impl ReviewComments {
    pub fn are_saved(&mut self) {
        self.unsaved.clear();
    }

    #[cfg(test)]
    pub fn waiting(&self) -> &[CommentsOfPr] {
        &self.unsaved
    }

    /// Whole ones take the place of what was read before. While the disk fails, an open page
    /// would add the same again and again.
    fn add(&mut self, mut read: CommentsOfPr) {
        self.last = Some(read.clone());
        self.unsaved.retain(|old| {
            let is_same = !old.is_whole && old.comments == read.comments;
            let is_replaced = read.is_whole || is_same;
            let goes = old.pr == read.pr && old.whose == read.whose && is_replaced;
            if goes && let Some(named) = &old.named {
                // The pull request can have left the list since.
                let now = read.named.get_or_insert_default();
                let new = named.iter().filter(|key| !now.contains(key));
                now.extend(new.cloned().collect::<Vec<_>>());
            }
            !goes
        });
        self.unsaved.push(read);
    }

    fn has_just_read(&self, read: &CommentsOfPr) -> bool {
        self.last.as_ref().is_some_and(|last| {
            let CommentsOfPr {
                whose,
                pr,
                comments,
                is_whole,
                named,
                read_at: _,
            } = last;
            let now = (&read.whose, &read.pr, &read.comments, &read.is_whole);
            (whose, pr, comments, is_whole) == now && *named == read.named
        })
    }
}

impl Engine {
    /// `hidden` has the logins that must not be in any comment that is kept.
    pub(super) fn hide_in_comments(&self, hidden: Hidden) {
        self.lock().comments.hidden = hidden;
    }

    pub(super) fn hidden_in_comments(&self) -> Hidden {
        self.lock().comments.hidden.clone()
    }

    /// Somebody has read this with the login of that number.
    pub(super) fn keep_comments(&self, login: u64, pr: &PrId, talk: &Talk) {
        let mut state = self.lock();
        // Nothing of an old login may come back after a logout.
        let is_same_login = *self.github_logins().borrow() == login;
        if is_same_login && !state.stop.is_on && state.keep_comments(pr, talk) {
            // No window shows them.
            self.save(&state.store);
        }
    }
}

impl State {
    /// Returns whether there is something to save.
    fn keep_comments(&mut self, pr: &PrId, talk: &Talk) -> bool {
        // Until GitHub has said who that is, nobody knows whose they are.
        let Some(whose) = self.github_id().map(str::to_owned) else {
            return false;
        };
        let talk = Content::Talk(talk.clone());
        let Content::Talk(talk) = self.github.with_answers(&Subject::Talk(pr.clone()), talk) else {
            return false;
        };
        let mut prs = self.github.data.prs.iter();
        let author = prs.find(|known| known.id == *pr).map(|pr| &pr.author);
        let hide = |text: &str| self.comments.hidden.redact(text);
        let read = CommentsOfPr {
            whose,
            comments: comments_to_keep(pr, author, &talk, hide),
            pr: pr.clone(),
            is_whole: !talk.is_cut && !talk.is_refused,
            named: self.keys_in_pr(pr),
            read_at: Timestamp::now(),
        };
        let has_failed = self.trouble.is_in(Source::SavedComments);
        if self.comments.has_just_read(&read) && !has_failed {
            return false;
        }
        self.comments.add(read);
        self.save_comments();
        true
    }

    /// The user logged out of GitHub, so what waits must not come after that.
    pub fn empty_comments(&mut self) {
        let hidden = mem::take(&mut self.comments.hidden);
        self.comments = ReviewComments {
            hidden,
            ..ReviewComments::default()
        };
        self.save_comments();
    }

    /// This person is new here, and the disk loses what others have read.
    pub fn keep_only_comments_of(&mut self, me: &Person) {
        self.comments.unsaved.retain(|read| read.whose == me.id);
        self.comments.last = None;
        self.save_comments();
    }

    /// Also deletes the old ones, so it is worth a call without a new one.
    pub fn save_comments(&mut self) {
        // A new save replaces one that still waits, so it needs all that is unsaved.
        let all = self.comments.unsaved.clone();
        let save = move |store: &mut Store| {
            store.forget_old_comments(Timestamp::now())?;
            all.iter().try_for_each(|read| store.keep_comments(read))
        };
        let what = "the comments of reviews";
        self.store.save(Source::SavedComments, what, save);
    }
}
