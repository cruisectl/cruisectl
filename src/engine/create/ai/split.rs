//! How the changes of a pull request could become several ones. It is about the commit that
//! the user sees or not asked at all.

use std::num::NonZeroU32;

use super::about_pr::{Asked, Logins, Question, Wish};
use super::consent::Purpose;
use super::hints::{Material, NOTHING_TO_SEE};
use super::suggest::LookKind;
use super::{Account, Engine, in_background};
use crate::ai::{BadSplit, ToSplit, read_split, split_job};
use crate::domain::{Most, PrId, ProposedSplit, Sha};
use crate::engine::review_story::in_time;

pub(super) struct ForSplit {
    pub pr: PrId,
    /// The commit that the user sees.
    pub head: Sha,
}

impl Wish for ForSplit {
    type Said = ProposedSplit;
    const PURPOSE: Purpose = Purpose::Split;
    const KIND: LookKind = LookKind::Split;
    const DOES: &str = "look at how to split a pull request";

    fn pr(&self) -> &PrId {
        &self.pr
    }

    fn unreadable() -> String {
        BadSplit.to_string()
    }

    fn done(&self, program: &str) -> String {
        format!("{program} has looked at how to split {}.", self.pr)
    }

    async fn question(
        &self,
        engine: &Engine,
        account: &Account,
        logins: &Logins,
    ) -> Result<Question<ProposedSplit>, String> {
        let (pr, head) = (&self.pr, &self.head);
        let material = engine.material_of(account, logins, pr, head).await?;
        let (settings, repo) = (engine.ports().github.clone(), pr.repo.clone());
        let most = in_time(move || settings.most_lines(&repo)).await;
        let most_lines = most.map_or(Most::Unread, Most::of).limit();
        let keys = material.keys.clone();
        let asked = in_background(move || {
            let job = split_job(&to_split(&material, most_lines))?;
            let read = move |value: &_| {
                let about = to_split(&material, most_lines);
                read_split(value, &about).map_err(|bad| bad.to_string())
            };
            Some(Asked::new(job, read))
        });
        Ok(Question {
            keys,
            head: head.clone(),
            asked: asked.await?.ok_or(NOTHING_TO_SEE)?,
        })
    }
}

fn to_split(material: &Material, most_lines: Option<NonZeroU32>) -> ToSplit<'_> {
    ToSplit {
        change: material.about(),
        most_lines,
    }
}
