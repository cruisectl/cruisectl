//! Answers to the comments of colleagues in a pull request of the user. They are drafts
//! that only the user sees.

use super::about_pr::{Question, Wish, not_open};
use super::consent::Purpose;
use super::inquiry::{Asked, Logins};
use super::suggest::LookKind;
use super::{Account, Engine, in_background};
use crate::domain::replies::{Proposal, PutReplyAway, Replies};
use crate::domain::{AboutPr, Content, Person, PrId, Sha, StoryAnswer, Subject};
use crate::engine::linking::NamedByPr;
use crate::engine::text::REPORT;
use crate::replies::{BadReplies, NoQuestion, ToAnswer, read_replies, replies_question};

const OTHER_ANSWERS: &str = "These answers have changed meanwhile. Look at them again.";

pub(super) struct ForAuthor {
    pub pr: PrId,
}

impl Wish for ForAuthor {
    type Said = Replies;
    const PURPOSE: Purpose = Purpose::Replies;
    const KIND: LookKind = LookKind::Replies;
    const DOES: &str = "prepare answers in a pull request";

    fn pr(&self) -> &PrId {
        &self.pr
    }

    fn unreadable() -> String {
        BadReplies.to_string()
    }

    fn done(&self, program: &str) -> String {
        format!("{program} has prepared answers in {}.", self.pr)
    }

    async fn question(
        &self,
        engine: &Engine,
        _: &Account,
        logins: &Logins,
    ) -> Result<Question<Replies>, String> {
        let pr = &self.pr;
        // The commit is older than the comments or as old. Too old only means that the user
        // is told once too often that there is a newer one.
        let (named, head, author) = engine.own_pr(pr)?;
        // As the user sees them, with what they said to them here.
        let Content::Talk(talk) = *engine.look_at(Subject::Talk(pr.clone())).await? else {
            return Err(REPORT.into());
        };
        let texts = engine.texts_of_pr(logins, pr).await?;
        let keys_now = engine.story_keys_now(pr, &named).await?;
        let asked = in_background(move || {
            let question = replies_question(&ToAnswer {
                title: &texts.title,
                text: &texts.body,
                author: &author,
                talk: &talk,
            })?;
            let (about, now) = (question.asked.clone(), question.asked);
            let read = move |value: &_| read_replies(value, &about).map_err(|bad| bad.to_string());
            let asked = Asked::new(question.job, read);
            Ok(asked.renewed_by(move |replies| now.renew(replies)))
        });
        let nothing = |why| match why {
            NoQuestion::NobodyWaits => {
                format!("No comment of a colleague waits for you in {pr}, so nothing was sent.")
            }
            NoQuestion::Unread => format!(
                "cruisectl couldn't read all comments in {pr}, so nothing was sent. Look at them \
                 on GitHub."
            ),
        };
        Ok(Question {
            named,
            keys_now,
            head,
            asked: asked.await?.map_err(nothing)?,
        })
    }
}

impl Engine {
    pub(super) fn put_reply_away(&self, wish: &PutReplyAway) -> Result<StoryAnswer, String> {
        let change = |known: &mut AboutPr<Replies>| {
            let mut proposals = known.said.proposals.iter_mut();
            let is_it = |one: &&mut Proposal| *one.thread() == wish.thread && one.what == wish.what;
            proposals.find(is_it).is_some_and(|one| {
                one.is_away = wish.is_away;
                true
            })
        };
        if self.lock().edit_said(&wish.pr, change) {
            Ok(StoryAnswer::Done(String::new()))
        } else {
            Err(OTHER_ANSWERS.into())
        }
    }

    /// What it says about its story, its newest commit and who opened it, if that is the user.
    fn own_pr(&self, pr: &PrId) -> Result<(NamedByPr, Sha, Person), String> {
        let state = self.lock();
        let not_open = || not_open(pr);
        let named = state.named_by_pr(pr).ok_or_else(not_open)?;
        let mut prs = state.github.data.prs.iter();
        let known = prs.find(|known| known.id == *pr).ok_or_else(not_open)?;
        if state.github_id() != Some(&known.author.id) {
            return Err(format!(
                "{pr} isn't your pull request, so its comments don't wait for you."
            ));
        }
        Ok((named, known.head.clone(), known.author.clone()))
    }
}
