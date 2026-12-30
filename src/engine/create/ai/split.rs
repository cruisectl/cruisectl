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
use crate::domain::{
    KnownSplit, Most, NotKept, PrId, ProposedPart, ProposedSplit, Sha, SplitChange, StoryAnswer,
};
use crate::engine::review_story::in_time;
use crate::ports::PortError;

const NOTHING_TO_SPLIT: &str = "Only files that a program wrote have changed in this pull request, \
                                or an AI may not see the others. There is nothing to split, so \
                                nothing was sent.";

const PARTS_KEPT: &str = "Your parts are kept. Only you see them.";
const OTHER_PARTS: &str = "These parts have changed meanwhile, so nothing was kept. Close this and look \
                           at them again.";
const PARTS_STAY: &str = "You have changed the parts of this split, so they stay as they are. If you \
                          don't need them any more, use :split again.";
const NO_PARTS: &str = "This pull request can't be split like that. Nothing was kept.";

pub(super) struct ForSplit {
    pub pr: PrId,
    /// The commit that the user sees.
    pub head: Sha,
    /// The parts of the user that a new proposal may replace.
    pub gives_up: Option<Vec<ProposedPart>>,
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

    fn may_replace(&self, known: &ProposedSplit) -> Result<(), String> {
        let is_changed = known.by_ai.is_some();
        if is_changed && self.gives_up.as_ref() != Some(&known.parts) {
            return Err(PARTS_STAY.into());
        }
        Ok(())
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

impl Engine {
    pub(super) fn change_split(&self, change: SplitChange) -> Result<StoryAnswer, String> {
        let SplitChange {
            pr,
            head,
            seen,
            parts,
        } = change;
        let mut kept = Err(NotKept::Others);
        self.lock().edit_said(&pr, |known: &mut KnownSplit| {
            if known.head == head {
                kept = known.said.keep(&seen, parts);
            }
            kept.is_ok()
        });
        match kept {
            Ok(()) => Ok(StoryAnswer::Done(PARTS_KEPT.into())),
            Err(NotKept::Others) => Err(OTHER_PARTS.into()),
            Err(NotKept::Impossible) => Err(NO_PARTS.into()),
        }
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
