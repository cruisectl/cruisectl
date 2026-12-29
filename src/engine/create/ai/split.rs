//! How the changes of a pull request could become several ones. It is about the commit that
//! the user sees or not asked at all.

use std::num::NonZeroU32;

use super::about_pr::{Question, Wish};
use super::consent::Purpose;
use super::hints::Material;
use super::inquiry::{Asked, Logins};
use super::suggest::LookKind;
use super::{Account, Engine, in_background};
use crate::ai::{BadSplit, SplitFacts, ToSplit, read_split, split_job};
use crate::domain::{Most, PrId, ProposedSplit, Sha};
use crate::engine::review_story::in_time;
use crate::ports::PortError;

const NOTHING_TO_SPLIT: &str = "Only files that a program wrote have changed in this pull request, \
                                or an AI may not see the others. There is nothing to split, so \
                                nothing was sent.";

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
        let most_lines = Most::of(most.map_err(|why| unread(&why))?).limit();
        let (named, keys_now) = (material.named.clone(), material.keys_now.clone());
        let asked = in_background(move || {
            let job = split_job(&to_split(&material, most_lines))?;
            let now = SplitFacts::of(&to_split(&material, most_lines));
            let read = move |value: &_| {
                let about = to_split(&material, most_lines);
                read_split(value, &about).map_err(|bad| bad.to_string())
            };
            let asked = Asked::new(job, read);
            Some(asked.renewed_by(move |split| now.renew(split)))
        });
        Ok(Question {
            named,
            keys_now,
            head: head.clone(),
            asked: asked.await?.ok_or(NOTHING_TO_SPLIT)?,
        })
    }
}

fn to_split(material: &Material, most_lines: Option<NonZeroU32>) -> ToSplit<'_> {
    ToSplit {
        change: material.about(),
        most_lines,
    }
}

/// The AI would take another number for what the user wants.
fn unread(why: &PortError) -> String {
    format!(
        "cruisectl couldn't read in your settings how big a pull request may be, so nothing was \
         sent. {why}"
    )
}
