//! What is new in the changes since the user last looked at them.

use std::collections::BTreeMap;

use jiff::Timestamp;

use super::{Detail, Prepared, Tab};
use crate::domain::{self, Changes, LastLook, PrId, SeenCommit, Sha, Since, Snapshot};

const FIRST_LOOK: &str = "You see this pull request for the first time, so all of it is new.";
const NO_PR: &str = "Only the changes of a pull request can be compared with what you saw before.";
const NOT_READ: &str = "The changes aren't here yet. Try again in a moment.";

#[derive(Default)]
pub(super) struct New {
    /// What the engine was told. Its own answer can take a moment.
    told: BTreeMap<PrId, LastLook>,
    /// Where only what came after this commit is shown. It stays the same while the user
    /// reads, whatever comes.
    only: BTreeMap<PrId, SeenCommit>,
}

/// The changes of the tab, and what they are.
pub(super) enum Shown<'a> {
    All(&'a Changes),
    /// All of them, because nobody can tell what is new.
    AllSince(&'a Changes, &'a SeenCommit, Lost),
    Only {
        new: &'a Changes,
        /// Those of the whole pull request.
        all: &'a Changes,
        since: &'a SeenCommit,
    },
    /// What is new isn't here yet.
    Missing(&'a SeenCommit),
}

/// Why nobody can tell what is new.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Lost {
    Rewritten,
    Gone,
}

impl<'a> Shown<'a> {
    pub fn changes(&self) -> Option<&'a Changes> {
        match self {
            Self::All(changes) | Self::AllSince(changes, ..) | Self::Only { new: changes, .. } => {
                Some(changes)
            }
            Self::Missing(_) => None,
        }
    }

    /// The new changes can have files from elsewhere, such as from a merge.
    pub fn has(&self, path: &str) -> bool {
        match self {
            Self::Only { all, .. } => all.is_cut || all.files.iter().any(|file| file.path == path),
            _ => true,
        }
    }
}

impl Detail {
    /// The user does something while these changes are in front of them. Returns their commit
    /// for the engine, if that is new to it.
    pub fn sees(&mut self, s: &Snapshot, now: Timestamp) -> Option<(PrId, Sha)> {
        let pr = self.pr.clone().filter(|_| self.tab == Tab::Changes)?;
        if !self.prepared.has_doc() {
            return None;
        }
        // Without them, there is only an error or a word that they come.
        self.shown_changes()?.changes()?;
        let commit = self.looks.changes(&pr)?.head.clone();
        let read_at = self.looks.read_at(&domain::Subject::Changes(pr.clone()))?;
        // Another window has gone on since, so this can be an older commit.
        if self
            .last_look(&pr, s)
            .is_some_and(|look| look.newest.at > read_at && look.newest.commit != commit)
        {
            return None;
        }
        let look = LastLook::after(self.last_look(&pr, s), &pr, SeenCommit { commit, at: now })?;
        let commit = look.newest.commit.clone();
        self.new.told.insert(pr.clone(), look);
        // It says when that was.
        self.prepared = Prepared::default();
        Some((pr, commit))
    }

    /// Another window can have told the engine more.
    fn last_look<'a>(&'a self, pr: &PrId, s: &'a Snapshot) -> Option<&'a LastLook> {
        let own = self.new.told.get(pr);
        let mut others = s.last_looks.iter().filter(|look| look.pr == *pr);
        let other = others.next();
        match (own, other) {
            (Some(own), Some(other)) if other.newest.at > own.newest.at => Some(other),
            (own, other) => own.or(other),
        }
    }

    /// The commit after which something is new, if the user has seen an older one.
    pub(super) fn seen_before<'a>(&'a self, s: &'a Snapshot) -> Option<&'a SeenCommit> {
        let pr = self.pr.as_ref()?;
        if let Some(from) = self.new.only.get(pr) {
            return Some(from);
        }
        let head = &self.looks.changes(pr)?.head;
        self.last_look(pr, s)?.before(head)
    }

    /// What to ask GitHub for besides the changes.
    pub(super) fn wants_since(&self) -> Option<domain::Subject> {
        let pr = self.pr.as_ref()?;
        let from = self.new.only.get(pr)?;
        let to = &self.looks.changes(pr)?.head;
        (from.commit != *to).then(|| domain::Subject::Since {
            pr: pr.clone(),
            from: from.commit.clone(),
            to: to.clone(),
        })
    }

    /// `None` as long as nothing is here.
    pub(super) fn shown_changes(&self) -> Option<Shown<'_>> {
        let Some(pr) = self.pr.as_ref() else {
            return self.changes_in_folder().map(Shown::All);
        };
        let all = self.looks.changes(pr)?;
        let Some(since) = self.new.only.get(pr) else {
            return Some(Shown::All(all));
        };
        let Some(at) = self.wants_since() else {
            return Some(Shown::All(all));
        };
        Some(match self.looks.since(&at) {
            Some(Since::Added(new)) => Shown::Only { new, all, since },
            Some(Since::Rewritten) => Shown::AllSince(all, since, Lost::Rewritten),
            Some(Since::Gone) => Shown::AllSince(all, since, Lost::Gone),
            None => Shown::Missing(since),
        })
    }

    /// Why the key that shows only what is new does nothing here.
    pub(super) fn why_nothing_new(&self, s: &Snapshot) -> Option<&'static str> {
        if self.tab != Tab::Changes {
            return Some("Use this in the Changes tab.");
        }
        let Some(pr) = &self.pr else {
            return Some(NO_PR);
        };
        if self.looks.changes(pr).is_none() {
            return Some(NOT_READ);
        }
        self.seen_before(s).is_none().then_some(FIRST_LOOK)
    }

    /// What the key does now, for a hint. `None` if that is nothing.
    pub fn name_of_new(&self, s: &Snapshot) -> Option<&'static str> {
        if self.why_nothing_new(s).is_some() {
            return None;
        }
        let is_on = self
            .pr
            .as_ref()
            .is_some_and(|pr| self.new.only.contains_key(pr));
        Some(if is_on { "All changes" } else { "Only new" })
    }

    /// Goes from all changes to the new ones, or back.
    pub(super) fn turn_new(&mut self, s: &Snapshot) {
        let from = self.seen_before(s).cloned();
        let (Some(pr), Some(from)) = (self.pr.clone(), from) else {
            return;
        };
        if self.new.only.remove(&pr).is_none() {
            self.new.only.insert(pr, from);
        }
        self.picked.end_selection();
        self.prepared = Prepared::default();
    }
}
