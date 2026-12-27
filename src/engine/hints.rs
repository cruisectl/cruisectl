//! What an AI said to the user about the pull requests that they review.

use super::state::State;
use super::trouble::Source;
use crate::domain::PrId;
use crate::store::{SavedHints, Store};

/// Of so many pull requests.
const KEPT: usize = 100;

#[derive(Default)]
pub struct Hints {
    /// Oldest first.
    known: Vec<SavedHints>,
    /// What the disk may lack, `None` for those that have to go.
    unsaved: Vec<(PrId, Option<SavedHints>)>,
    /// All that the disk had before has to go first.
    is_emptied: bool,
}

impl Hints {
    pub fn of(&self, pr: &PrId) -> Option<&SavedHints> {
        self.known.iter().find(|known| known.told.pr == *pr)
    }

    fn change(&mut self, pr: &PrId, hints: Option<SavedHints>) {
        self.known.retain(|known| known.told.pr != *pr);
        self.known.extend(hints.clone());
        self.unsaved.retain(|(known, _)| known != pr);
        self.unsaved.push((pr.clone(), hints));
    }

    pub fn are_saved(&mut self) {
        self.unsaved.clear();
        self.is_emptied = false;
    }
}

impl State {
    pub fn load_hints(&mut self) {
        // The disk still has those of somebody else.
        if self.hints.is_emptied {
            return;
        }
        let mut known = self.loaded(Source::SavedHints, self.store.hints());
        known.sort_by_key(|hints| hints.told.at);
        self.hints.known = known;
    }

    pub fn keep_hints(&mut self, hints: SavedHints) {
        let pr = hints.told.pr.clone();
        self.hints.change(&pr, Some(hints));
        let extra = self.hints.known.len().saturating_sub(KEPT);
        let old = self.hints.known[..extra].iter();
        self.drop_hints(old.map(|old| old.told.pr.clone()).collect());
        self.save_hints();
    }

    /// Nobody reviews a pull request any more that is merged, closed or gone.
    pub fn drop_old_hints(&mut self) {
        let data = &self.github.data;
        let is_over = |pr: &PrId| match data.prs.iter().find(|known| known.id == *pr) {
            Some(known) => !known.is_open(),
            None => {
                let repo = data.repos.iter().find(|repo| repo.id == pr.repo);
                repo.is_none_or(|repo| repo.knows_prs)
            }
        };
        let known = self.hints.known.iter().map(|hints| &hints.told.pr);
        let over: Vec<PrId> = known.filter(|pr| is_over(pr)).cloned().collect();
        if !over.is_empty() {
            self.drop_hints(over);
            self.save_hints();
        }
    }

    fn drop_hints(&mut self, prs: Vec<PrId>) {
        for pr in prs {
            self.hints.change(&pr, None);
        }
    }

    /// The user logged out of GitHub or Jira, and they have words of both.
    pub fn empty_hints(&mut self) {
        self.hints = Hints {
            is_emptied: true,
            ..Hints::default()
        };
        // Otherwise a save that still waits would bring them back.
        self.save_hints();
    }

    fn save_hints(&mut self) {
        // A new save replaces one that still waits, so it needs all that is unsaved.
        let all = self.hints.unsaved.clone();
        let is_emptied = self.hints.is_emptied;
        let save = move |store: &mut Store| {
            if is_emptied {
                store.forget_all_hints()?;
            }
            all.iter().try_for_each(|(pr, hints)| match hints {
                Some(hints) => store.save_hints(hints),
                None => store.forget_hints(pr),
            })
        };
        let what = "what an AI said about a pull request";
        self.store.save(Source::SavedHints, what, save);
    }
}
