//! What a reviewer should look at in the pull request of a colleague. It is about the
//! commit that the user sees or not asked at all.

use std::fmt::Write as _;

use super::about_pr::{Asked, Logins, Question, Wish};
use super::consent::Purpose;
use super::suggest::LookKind;
use super::{Account, Engine, in_background};
use crate::ai::{BadHints, ToReviewWithHints, hints_job, read_hints};
use crate::domain::{Changes, Content, PrId, ReviewHints, Sha, StoryDetails, StoryKey, Subject};
use crate::engine::linking::StoryOfPr;
use crate::engine::text::REPORT;
use crate::ports::PrTexts;

const NOTHING_TO_SEE: &str = "This pull request has no changed line that an AI may see, so \
                              nothing was sent.";

pub(super) struct ForReviewer {
    pub pr: PrId,
    /// The commit that the user sees.
    pub head: Sha,
}

/// All that a question needs, as it was just read.
struct Material {
    texts: PrTexts,
    story: Option<StoryDetails>,
    changes: Changes,
}

impl Material {
    fn about(&self) -> ToReviewWithHints<'_> {
        ToReviewWithHints {
            title: &self.texts.title,
            text: &self.texts.body,
            story: self.story.as_ref(),
            changes: &self.changes,
        }
    }
}

impl Wish for ForReviewer {
    type Said = ReviewHints;
    const PURPOSE: Purpose = Purpose::Hints;
    const KIND: LookKind = LookKind::Hints;
    const DOES: &str = "look at a pull request";

    fn pr(&self) -> &PrId {
        &self.pr
    }

    fn unreadable() -> String {
        BadHints.to_string()
    }

    fn done(&self, program: &str) -> String {
        format!("{program} has looked at {}.", self.pr)
    }

    async fn question(
        &self,
        engine: &Engine,
        account: &Account,
        logins: Logins,
    ) -> Result<Question<ReviewHints>, String> {
        let pr = &self.pr;
        let story = engine.lock().story_of_pr(pr);
        let story = story.ok_or_else(|| format!("{pr} isn't among the open pull requests."))?;
        let changes = engine.changes_now(logins, self).await?;
        let texts = engine.texts_of_pr(logins, pr).await?;
        let story = match story {
            StoryOfPr::None => None,
            StoryOfPr::Known(key) => Some(engine.story_for_hints(account, pr, key, "").await?),
            StoryOfPr::Elsewhere(key) => {
                let but = " If it isn't its story, link the pull request to another one or to \
                           none.";
                Some(engine.story_for_hints(account, pr, key, but).await?)
            }
        };
        let key = story.as_ref().map(|story| story.key.clone());
        let material = Material {
            texts,
            story,
            changes,
        };
        let asked = in_background(move || {
            let job = hints_job(&material.about())?;
            let read = move |value: &_| {
                read_hints(value, &material.about()).map_err(|bad| bad.to_string())
            };
            Some(Asked::new(job, read))
        });
        Ok(Question {
            story: key,
            head: self.head.clone(),
            asked: asked.await?.ok_or(NOTHING_TO_SEE)?,
        })
    }
}

impl Engine {
    pub(super) async fn texts_of_pr(&self, logins: Logins, pr: &PrId) -> Result<PrTexts, String> {
        let (github, pr) = (self.ports().github.clone(), pr.clone());
        let texts = async move { github.pr_texts(&pr).await };
        self.ask_github_for_user(logins.github, texts).await
    }

    /// The changes, if they still lead to the commit that the user sees.
    async fn changes_now(&self, logins: Logins, wanted: &ForReviewer) -> Result<Changes, String> {
        let github = self.ports().github.clone();
        let at = Subject::Changes(wanted.pr.clone());
        let look = async move { github.look(&at).await };
        let Content::Changes(changes) = self.ask_github_for_user(logins.github, look).await? else {
            return Err(REPORT.into());
        };
        if changes.head != wanted.head {
            return Err(format!(
                "{} has new commits, so nothing was sent. Look at them first, then ask again.",
                wanted.pr
            ));
        }
        Ok(changes)
    }

    async fn story_for_hints(
        &self,
        account: &Account,
        pr: &PrId,
        key: StoryKey,
        but: &str,
    ) -> Result<StoryDetails, String> {
        let asked = key.clone();
        let read = self.ask_jira(account, async move |jira| jira.details(&asked, None).await);
        read.await.map_err(|why| {
            let mut text = format!(
                "{key}, the story of {pr}, couldn't be read, so nothing was sent to an AI: {why}"
            );
            let _ = write!(text, "{but}");
            text
        })
    }
}
