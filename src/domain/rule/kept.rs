//! Comments as they are kept until somebody asks which of them keep coming back.
//!
//! Who may change the repo can be somebody else by then, and each person takes a request. So
//! here it only says whose words can be in a comment, and whoever asks finds out what these
//! people have to say. If nobody knows them all, the comment never counts.

use std::collections::HashSet;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{CommentSource, CommentSourceId, CommentSpeaker, RuleComment};
use crate::domain::pr_text::{code_without_secrets, without_secrets};
use crate::domain::review::{About, AiFinding, Decision, FindingState, PlaceFound, Reply, Said};
use crate::domain::{Answered, FilePlace, Person, PrId, Remark, StoryKey, Talk, ThreadKind};

/// A comment about code that somebody may make a rule of later.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptComment {
    pub from: CommentSource,
    pub words: Said,
    pub place: Option<FilePlace>,
    /// When it was written.
    pub at: Timestamp,
    pub is_rejected: bool,
    pub hands: CommentHands,
}

/// What cruisectl knows about a pull request with such comments.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentedPr {
    pub pr: PrId,
    /// All that looked like the key of a story in it, whenever somebody read it. `None` if
    /// nobody knows. Then its comments must not go to an AI, since the settings or a promise
    /// can be about its story.
    pub named: Option<Vec<StoryKey>>,
    /// The stories whose code goes to no AI service, as the user was told. It stays true once
    /// cruisectl has forgotten their works.
    pub stays_here: Vec<StoryKey>,
}

/// Whose words can be in a comment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommentHands {
    OwnReviewer,
    Known {
        author: CommentHand,
        /// Who has changed it, and for one of a bot also everybody whom it can repeat.
        others: Vec<CommentHand>,
    },
    /// Somebody that nobody has read can be among them.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentHand {
    pub who: Person,
    /// Whether GitHub calls it a bot. A person can have the name of one.
    pub is_bot: bool,
}

/// The comments of a pull request that are about its code. `author` is who wants to merge it,
/// if that is known, and `hide` takes out the logins that cruisectl knows.
///
/// Only what begins a thread is one: the rest is mostly "Done", and nobody can read it alone.
pub fn comments_to_keep(
    pr: &PrId,
    author: Option<&Person>,
    talk: &Talk,
    hide: impl Fn(&str) -> String,
) -> Vec<KeptComment> {
    let of_code = talk.threads.iter();
    let of_code = of_code.filter(|thread| thread.kind == ThreadKind::Lines);
    let kept = of_code.filter_map(|thread| {
        let remark = thread.remarks.first()?;
        // The first look also takes out what nobody sees, which could stand in a login.
        let text = hide(&without_secrets(&remark.text));
        Some(KeptComment {
            from: CommentSource {
                pr: pr.clone(),
                id: CommentSourceId::Remark(remark.id.clone()),
            },
            words: Said::of_comment(&text, remark.is_cut)?,
            place: thread.place.as_ref().map(|place| FilePlace {
                path: safe_path(&place.path, &hide),
                line: place.line,
            }),
            at: remark.at,
            is_rejected: matches!(remark.answer, Some(Answered::Rejected(_))),
            hands: hands_in(remark, author, talk),
        })
    });
    kept.collect()
}

/// The same for a finding of our own reviewer in the pull request of its work. It doesn't say
/// when it was found, so `at` is when that work was last known to go on.
pub fn finding_to_keep(
    pr: &PrId,
    finding: &AiFinding,
    at: Timestamp,
    hide: impl Fn(&str) -> String,
) -> Option<KeptComment> {
    // What one story asks for is no rule of its repo, and it can repeat words of Jira.
    if finding.about != About::Code || finding.criterion.is_some() {
        return None;
    }
    let place = finding.place.as_ref();
    let place = place.filter(|place| place.found == PlaceFound::Yes);
    // What the user says counts more.
    let is_rejected = match (&finding.decision, &finding.state) {
        (Some(decision), _) => matches!(decision, Decision::Rejects(_)),
        (None, FindingState::Rejected { reply, .. }) => *reply == Reply::Agrees,
        (None, _) => false,
    };
    Some(KeptComment {
        from: CommentSource {
            pr: pr.clone(),
            id: CommentSourceId::Finding(finding.id.clone()),
        },
        words: Said::of(&hide(&without_secrets(finding.words.as_str())))?,
        place: place.map(|place| FilePlace {
            path: safe_path(&place.path, &hide),
            line: place.line,
        }),
        at,
        is_rejected,
        hands: CommentHands::OwnReviewer,
    })
}

/// Whoever names a file can put anything into its name.
fn safe_path(path: &str, hide: impl Fn(&str) -> String) -> String {
    hide(&code_without_secrets(path))
}

fn hands_in(remark: &Remark, author: Option<&Person>, talk: &Talk) -> CommentHands {
    let mut others: Vec<CommentHand> = remark.edited_by.iter().map(CommentHand::editor).collect();
    if remark.from_ai || remark.is_bot {
        // An AI says what the change, its description and the others tell it to.
        let is_whole = !talk.is_cut && talk.threads.iter().all(|thread| thread.unread == 0);
        let Some(author) = author.filter(|_| is_whole) else {
            return CommentHands::Unknown;
        };
        others.push(CommentHand {
            who: author.clone(),
            is_bot: false,
        });
        let written = remark
            .edited
            .map_or(remark.at, |edited| edited.max(remark.at));
        let all = talk.threads.iter().flat_map(|thread| &thread.remarks);
        let of_people = all.filter(|one| !one.is_bot && one.id != remark.id && one.at <= written);
        for one in of_people {
            others.push(CommentHand::author(one));
            others.extend(one.edited_by.iter().map(CommentHand::editor));
        }
    }
    CommentHands::Known {
        author: CommentHand::author(remark),
        others: each_once(others),
    }
}

impl CommentedPr {
    pub fn new(pr: PrId, named: Option<Vec<StoryKey>>) -> Self {
        Self {
            pr,
            named,
            stays_here: Vec::new(),
        }
    }

    /// GitHub doesn't tell `shop/pay` from `Shop/Pay`.
    pub fn is_of(&self, pr: &PrId) -> bool {
        self.pr.number == pr.number && self.pr.repo.eq_ignore_ascii_case(&pr.repo)
    }

    pub fn names(&self, story: &StoryKey) -> bool {
        has_key(self.named.as_deref().unwrap_or_default(), story)
    }

    /// Together with what somebody has read now.
    #[must_use]
    pub fn with(mut self, now: Self) -> Self {
        if let Some(new) = now.named {
            let named = self.named.get_or_insert_default();
            for key in new {
                if !has_key(named, &key) {
                    named.push(key);
                }
            }
        }
        for story in now.stays_here {
            self = self.promised(&story);
        }
        self
    }

    #[must_use]
    pub fn promised(mut self, story: &StoryKey) -> Self {
        if !has_key(&self.stays_here, story) {
            self.stays_here.push(story.clone());
        }
        self
    }
}

/// The repo of an issue can be written in another way.
fn has_key(keys: &[StoryKey], key: &StoryKey) -> bool {
    keys.iter()
        .any(|known| known.0.eq_ignore_ascii_case(&key.0))
}

fn each_once(mut hands: Vec<CommentHand>) -> Vec<CommentHand> {
    let mut known = HashSet::new();
    hands.retain(|hand| known.insert(hand.who.id.clone()));
    hands
}

impl CommentHand {
    fn author(of: &Remark) -> Self {
        Self {
            who: of.author.clone(),
            is_bot: of.is_bot,
        }
    }

    fn editor(who: &Person) -> Self {
        Self {
            who: who.clone(),
            // See `Remark::edited_by`.
            is_bot: who.name.ends_with("[bot]"),
        }
    }
}

impl KeptComment {
    /// The same words can still be of whoever was known to be in them. The comment that a bot
    /// has repeated can be deleted since, or its pull request is gone from the list.
    #[must_use]
    pub fn with_hands_of(self, before: Self) -> Self {
        if before.words != self.words {
            return self;
        }
        let hands = match (self.hands, before.hands) {
            (
                CommentHands::Known { author, mut others },
                CommentHands::Known { others: known, .. },
            ) => {
                others.extend(known);
                CommentHands::Known {
                    author,
                    others: each_once(others),
                }
            }
            // For a person's account, nobody knows whether it already counted as one of an AI,
            // and so whether those before it are among the hands.
            (CommentHands::Unknown, CommentHands::Known { author, others }) if author.is_bot => {
                CommentHands::Known { author, others }
            }
            (now, _) => now,
        };
        Self { hands, ..self }
    }

    /// `has_say` tells whether somebody may change the repo, or whether the user trusts a bot.
    pub fn as_told(&self, kept: Timestamp, has_say: impl Fn(&CommentHand) -> bool) -> RuleComment {
        let speaker = match &self.hands {
            CommentHands::OwnReviewer => CommentSpeaker::Reviewer,
            CommentHands::Known { author, others }
                if [author].into_iter().chain(others).all(has_say) =>
            {
                if author.is_bot {
                    CommentSpeaker::Reviewer
                } else {
                    CommentSpeaker::Colleague
                }
            }
            CommentHands::Known { .. } | CommentHands::Unknown => CommentSpeaker::Stranger,
        };
        RuleComment {
            from: self.from.clone(),
            speaker,
            words: self.words.clone(),
            place: self.place.clone(),
            at: self.at,
            kept,
            is_rejected: self.is_rejected,
        }
    }
}

#[cfg(test)]
mod tests;
