//! What people still did to a pull request after cruisectl had called it clean.

use std::collections::{HashMap, HashSet};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::Corrected;
use crate::domain::copilot_review::can_hide_corrections;
use crate::domain::{Evidence, Pr, PrState, RemarkHead, RemarkKind, Review, Sha, Verdict};

/// When cruisectl called a pull request clean for the first time, and with which commit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanPoint {
    pub commit: Sha,
    pub at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrCommit {
    pub sha: Sha,
    pub parents: Vec<Sha>,
    pub is_by_bot: bool,
    /// Whether it changes no file.
    pub is_empty: bool,
}

/// The commits of a pull request, without those that its base has too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrCommits {
    pub commits: Vec<PrCommit>,
    pub is_all: bool,
}

/// The commits that a work has made itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkCommits {
    pub ours: HashSet<Sha>,
    /// Those with something that either the user or the agent has written, and nobody can tell
    /// who.
    pub unclear: HashSet<Sha>,
}

/// How many there are, and whether these are all.
type Count = (u32, bool);

impl CleanPoint {
    /// What GitHub shows now. Without the commits, or without `ours`, nobody could read them.
    /// They only matter if the pull request has another commit by now.
    pub fn corrected(
        &self,
        (pr, evidence): (&Pr, &Evidence),
        commits: Option<&PrCommits>,
        ours: Option<&WorkCommits>,
    ) -> Corrected {
        let (conversations, are_all_read) = self.conversations(pr, evidence);
        let (commits, are_all_known) = if evidence.head == self.commit {
            (0, true)
        } else {
            let both = commits.zip(ours);
            both.map_or((0, false), |(commits, ours)| {
                self.commits(commits, ours, &evidence.head)
            })
        };
        Corrected::Known {
            commits,
            conversations,
            sent_back: 0,
            is_all: are_all_read && are_all_known,
        }
    }

    /// Those that people have begun about lines, and their reviews that ask for changes. A
    /// general comment can also be praise, and nothing tells the two apart. What they say after
    /// the merge can't correct it any more.
    fn conversations(&self, pr: &Pr, evidence: &Evidence) -> Count {
        let merged = match pr.state {
            PrState::Merged(at) => Some(at),
            PrState::Open | PrState::Closed(_) => None,
        };
        let is_in_time = |at: Timestamp| at > self.at && merged.is_none_or(|merged| at <= merged);
        let is_later_word =
            |head: &RemarkHead| !head.from_ai && !head.is_bot && is_in_time(head.shown_at());
        let remarks = pr.remarks.as_deref();
        let is_cut = remarks.is_none() || evidence.gaps.iter().any(can_hide_corrections);
        let remarks = remarks.unwrap_or_default();
        let mut threads = HashSet::new();
        let on_lines = remarks
            .iter()
            .filter_map(|head| Some((&head.thread.as_ref()?.id, head)));
        // The first one in a thread has begun it.
        let begun = on_lines
            .filter(|(id, _)| threads.insert(*id))
            .filter(|(_, head)| is_later_word(head))
            .count();

        let is_refusal = |head: &&RemarkHead| head.kind == RemarkKind::ChangesRequested;
        let refusals = remarks.iter().filter(is_refusal);
        let with_text = refusals.filter(|head| is_later_word(head));
        let authors: HashSet<&str> = (with_text.clone())
            .map(|head| head.author.id.as_str())
            .collect();
        // Those without a text are only in this list.
        let without_text = pr.reviewers.iter().filter(|review| {
            let is_of_person = review.ai.is_none() && !authors.contains(review.person.id.as_str());
            is_of_person && review.verdict == Verdict::ChangesRequested
        });
        let is_later = |review: &&Review| review.asked.is_some_and(is_in_time);
        let has_undated = without_text.clone().any(|review| review.asked.is_none());
        // GitHub doesn't say whether it had asked for changes.
        let has_dismissed = pr.reviewers.iter().any(|review| {
            let is_of_person = review.ai.is_none();
            let is_dismissed = review.verdict == Verdict::Dismissed;
            is_of_person && is_dismissed && review.asked.is_none_or(is_in_time)
        });
        let count = begun + with_text.count() + without_text.filter(is_later).count();
        (number(count), !is_cut && !has_undated && !has_dismissed)
    }

    /// Those that the clean commit doesn't have. If it isn't in the list any more, somebody
    /// has rewritten the branch, and nothing tells the new commits from the old ones.
    fn commits(&self, list: &PrCommits, ours: &WorkCommits, head: &Sha) -> Count {
        let known: HashMap<&Sha, &PrCommit> = (list.commits.iter())
            .map(|commit| (&commit.sha, commit))
            .collect();
        if !known.contains_key(&self.commit) {
            return (0, false);
        }
        let mut before = HashSet::new();
        let mut open = vec![&self.commit];
        while let Some(sha) = open.pop() {
            // A parent that isn't in the list belongs to the main branch.
            if let Some(commit) = known.get(sha)
                && before.insert(sha)
            {
                open.extend(&commit.parents);
            }
        }
        // A merge only brings in what others have done elsewhere. An empty commit is made to
        // start the checks again.
        let is_correction = |commit: &&PrCommit| {
            let is_ours = ours.ours.contains(&commit.sha);
            let has_change = commit.parents.len() <= 1 && !commit.is_empty;
            !before.contains(&commit.sha) && !is_ours && has_change && !commit.is_by_bot
        };
        let corrections = list.commits.iter().filter(is_correction);
        let (unclear, theirs): (Vec<&PrCommit>, Vec<_>) =
            corrections.partition(|commit| ours.unclear.contains(&commit.sha));
        // The list can be from another moment than the rest.
        let is_all = list.is_all && known.contains_key(head) && unclear.is_empty();
        (number(theirs.len()), is_all)
    }
}

impl Corrected {
    /// With what the next look has shown. What was seen once still counts if it is gone by now.
    #[must_use]
    pub fn and_now(self, now: Self) -> Self {
        match (self, now) {
            (
                Self::Known {
                    commits,
                    conversations,
                    sent_back,
                    ..
                },
                Self::Known {
                    commits: commits_now,
                    conversations: conversations_now,
                    is_all,
                    ..
                },
            ) => Self::Known {
                commits: commits.max(commits_now),
                conversations: conversations.max(conversations_now),
                sent_back,
                is_all,
            },
            (Self::Known { .. }, _) => self.unwatched(),
            _ => now,
        }
    }

    /// The user has given the agent something to change.
    #[must_use]
    pub fn sent_back(self) -> Self {
        match self {
            Self::NeverClean => self,
            Self::Unknown => Self::Known {
                commits: 0,
                conversations: 0,
                sent_back: 1,
                is_all: false,
            },
            Self::Known {
                commits,
                conversations,
                sent_back,
                is_all,
            } => Self::Known {
                commits,
                conversations,
                sent_back: sent_back.saturating_add(1),
                is_all,
            },
        }
    }

    /// Nobody looks any more, so there may be more.
    #[must_use]
    pub fn unwatched(self) -> Self {
        match self {
            Self::Known {
                commits,
                conversations,
                sent_back,
                ..
            } => Self::Known {
                commits,
                conversations,
                sent_back,
                is_all: false,
            },
            _ => self,
        }
    }
}

fn number(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests;
