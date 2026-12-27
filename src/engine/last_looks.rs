//! Up to which commit the user has seen each pull request.

use jiff::Timestamp;

use super::Engine;
use super::state::State;
use super::trouble::Source;
use crate::domain::{LastLook, PrId, SeenCommit, Sha};
use crate::store::Store;

/// Of so many pull requests. Older ones count as never seen.
const KEPT: usize = 500;

#[derive(Default)]
pub struct LastLooks {
    /// Oldest first.
    known: Vec<LastLook>,
    /// What the disk may lack, `None` for those that have to go.
    unsaved: Vec<(PrId, Option<LastLook>)>,
}

impl LastLooks {
    fn of(&self, pr: &PrId) -> Option<&LastLook> {
        self.known.iter().find(|look| look.pr == *pr)
    }

    /// Those of these pull requests.
    pub fn among(&self, is_shown: impl Fn(&PrId) -> bool) -> Vec<LastLook> {
        let known = self.known.iter().filter(|look| is_shown(&look.pr));
        known.cloned().collect()
    }

    fn change(&mut self, pr: &PrId, look: Option<LastLook>) {
        self.known.retain(|known| known.pr != *pr);
        self.known.extend(look.clone());
        self.unsaved.retain(|(known, _)| known != pr);
        self.unsaved.push((pr.clone(), look));
    }

    pub fn are_saved(&mut self) {
        self.unsaved.clear();
    }
}

impl Engine {
    /// The changes up to this commit are in front of the user.
    pub fn has_seen(&self, pr: &PrId, commit: Sha) {
        let at = Timestamp::now();
        self.saw(pr, SeenCommit { commit, at });
    }

    pub fn saw(&self, pr: &PrId, seen: SeenCommit) {
        let mut state = self.lock();
        if state.stop.is_on {
            return;
        }
        if state.has_seen(pr, seen) {
            self.publish(&mut state);
        }
    }
}

impl State {
    pub fn load_last_looks(&mut self) {
        let mut known = self.loaded(Source::SavedLooks, self.store.last_looks());
        known.sort_by_key(|look| look.newest.at);
        self.last_looks.known = known;
    }

    /// `false` if that is nothing new.
    fn has_seen(&mut self, pr: &PrId, seen: SeenCommit) -> bool {
        let Some(look) = LastLook::after(self.last_looks.of(pr), pr, seen) else {
            return false;
        };
        self.last_looks.change(pr, Some(look));
        let extra = self.last_looks.known.len().saturating_sub(KEPT);
        let old: Vec<_> = self.last_looks.known[..extra].to_vec();
        for look in old {
            self.last_looks.change(&look.pr, None);
        }
        // A new save replaces one that still waits, so it needs all that is unsaved.
        let all = self.last_looks.unsaved.clone();
        let save = move |store: &mut Store| {
            all.iter().try_for_each(|(pr, look)| match look {
                Some(look) => store.save_last_look(look),
                None => store.forget_last_look(pr),
            })
        };
        let what = "which commits you have seen";
        self.store.save(Source::SavedLooks, what, save);
        true
    }
}
