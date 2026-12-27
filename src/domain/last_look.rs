//! Up to which commit the user has seen a pull request.

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use super::{PrId, Sha};

/// Whoever has seen a commit for a shorter time than this may have seen only a part of it.
const GLANCE: SignedDuration = SignedDuration::from_mins(10);

/// Only this computer knows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastLook {
    pub pr: PrId,
    /// The newest commit whose changes the user had in front of them.
    pub newest: SeenCommit,
    /// An earlier one, so that the difference is still there once they have opened it.
    pub before: Option<SeenCommit>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenCommit {
    pub commit: Sha,
    /// When it was first in front of them.
    pub at: Timestamp,
}

impl LastLook {
    /// The same after the user has seen this commit. `None` if that is nothing new.
    pub fn after(known: Option<&Self>, pr: &PrId, seen: SeenCommit) -> Option<Self> {
        if known.is_some_and(|known| known.newest.commit == seen.commit) {
            return None;
        }
        Some(Self {
            pr: pr.clone(),
            before: known.map(|known| known.read(seen.at).clone()),
            newest: seen,
        })
    }

    /// The newest commit that they had time to read. If commits come one after the other
    /// while they read, that is the one before all of these.
    fn read(&self, now: Timestamp) -> &SeenCommit {
        let was_long = now.duration_since(self.newest.at) >= GLANCE;
        let before = self.before.as_ref().filter(|_| !was_long);
        before.unwrap_or(&self.newest)
    }

    /// What the user had seen before the commit that is in front of them now.
    pub fn before(&self, head: &Sha) -> Option<&SeenCommit> {
        if self.newest.commit == *head {
            self.before.as_ref()
        } else {
            Some(&self.newest)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::samples::{at, pr_id};

    fn seen(commit: &str, minute: i64) -> SeenCommit {
        SeenCommit {
            commit: Sha(commit.into()),
            at: at(minute * 60),
        }
    }

    #[test]
    fn the_commit_before_stays_until_there_is_a_newer_one() {
        let first = LastLook::after(None, &pr_id(), seen("a", 1)).expect("new");
        assert_eq!(first.before(&Sha("a".into())), None);
        assert_eq!(first.before(&Sha("b".into())), Some(&seen("a", 1)));

        let second = LastLook::after(Some(&first), &pr_id(), seen("b", 2)).expect("new");
        assert_eq!(second.before(&Sha("b".into())), Some(&seen("a", 1)));
        assert_eq!(second.before(&Sha("c".into())), Some(&seen("b", 2)));

        let again = LastLook::after(Some(&second), &pr_id(), seen("b", 30));
        assert_eq!(again, None, "nothing has changed");
    }

    #[test]
    fn a_commit_that_was_there_for_a_moment_does_not_count_as_read() {
        let first = LastLook::after(None, &pr_id(), seen("a", 1)).expect("new");
        let second = LastLook::after(Some(&first), &pr_id(), seen("b", 20)).expect("new");

        let soon = LastLook::after(Some(&second), &pr_id(), seen("c", 29)).expect("new");
        assert_eq!(soon.before(&Sha("c".into())), Some(&seen("a", 1)));
        let later = LastLook::after(Some(&second), &pr_id(), seen("c", 30)).expect("new");
        assert_eq!(later.before(&Sha("c".into())), Some(&seen("b", 20)));
    }
}
