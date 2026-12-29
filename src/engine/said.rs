//! What an AI said to the user about pull requests.

use std::mem;

use super::state::State;
use super::trouble::Source;
use crate::domain::replies::Replies;
use crate::domain::{AboutPr, Person, PrId, ProposedSplit, ReviewHints};
use crate::store::{Said, SavedSaid, Store};

/// Of so many pull requests, for each kind.
const KEPT: usize = 100;

/// One kind of it.
pub struct SaidByAi<T> {
    /// Oldest first.
    known: Vec<SavedSaid<T>>,
    /// What the disk may lack, `None` for those that have to go.
    unsaved: Vec<(PrId, Option<SavedSaid<T>>)>,
    /// All that the disk had before has to go first.
    is_emptied: bool,
}

/// A kind that the engine keeps.
pub trait KeptSaid: Said {
    const SOURCE: Source;

    fn of(state: &State) -> &SaidByAi<Self>;
    fn of_mut(state: &mut State) -> &mut SaidByAi<Self>;
}

impl KeptSaid for ReviewHints {
    const SOURCE: Source = Source::SavedHints;

    fn of(state: &State) -> &SaidByAi<Self> {
        &state.hints
    }

    fn of_mut(state: &mut State) -> &mut SaidByAi<Self> {
        &mut state.hints
    }
}

impl KeptSaid for Replies {
    const SOURCE: Source = Source::SavedReplies;

    fn of(state: &State) -> &SaidByAi<Self> {
        &state.replies
    }

    fn of_mut(state: &mut State) -> &mut SaidByAi<Self> {
        &mut state.replies
    }
}

impl KeptSaid for ProposedSplit {
    const SOURCE: Source = Source::SavedSplits;

    fn of(state: &State) -> &SaidByAi<Self> {
        &state.splits
    }

    fn of_mut(state: &mut State) -> &mut SaidByAi<Self> {
        &mut state.splits
    }
}

impl<T> Default for SaidByAi<T> {
    fn default() -> Self {
        Self {
            known: Vec::new(),
            unsaved: Vec::new(),
            is_emptied: false,
        }
    }
}

impl<T: Said> SaidByAi<T> {
    fn change(&mut self, pr: &PrId, said: Option<SavedSaid<T>>) {
        self.known.retain(|known| known.told.pr != *pr);
        self.known.extend(said.clone());
        self.is_unsaved(pr, said);
    }

    /// It stays as old as it is.
    fn replace(&mut self, said: SavedSaid<T>) {
        let pr = said.told.pr.clone();
        for known in &mut self.known {
            if known.told.pr == pr {
                *known = said.clone();
            }
        }
        self.is_unsaved(&pr, Some(said));
    }

    fn is_unsaved(&mut self, pr: &PrId, said: Option<SavedSaid<T>>) {
        self.unsaved.retain(|(known, _)| known != pr);
        self.unsaved.push((pr.clone(), said));
    }

    fn drop_all(&mut self, prs: Vec<PrId>) {
        for pr in prs {
            self.change(&pr, None);
        }
    }

    pub fn are_saved(&mut self) {
        self.unsaved.clear();
        self.is_emptied = false;
    }
}

impl State {
    /// `None` also if it was for somebody else, such as after an upgrade, until GitHub
    /// has said who is logged in.
    pub fn said_about<T: KeptSaid>(&self, pr: &PrId) -> Option<&SavedSaid<T>> {
        let mut known = T::of(self).known.iter();
        let said = known.find(|known| known.told.pr == *pr)?;
        (said.whose.as_deref() == self.github_id()).then_some(said)
    }

    pub fn github_id(&self) -> Option<&str> {
        self.github.data.me.as_ref().map(|me| me.id.as_str())
    }

    pub fn load_said(&mut self) {
        self.load_kind::<ReviewHints>();
        self.load_kind::<Replies>();
        self.load_kind::<ProposedSplit>();
    }

    fn load_kind<T: KeptSaid>(&mut self) {
        // The disk still has those of somebody else.
        if T::of(self).is_emptied {
            return;
        }
        let mut known = self.loaded(T::SOURCE, self.store.said::<T>());
        known.sort_by_key(|said| said.told.at);
        T::of_mut(self).known = known;
    }

    pub fn keep_said<T: KeptSaid>(&mut self, said: SavedSaid<T>) {
        let pr = said.told.pr.clone();
        let all = T::of_mut(self);
        all.change(&pr, Some(said));
        let extra = all.known.len().saturating_sub(KEPT);
        let old = all.known[..extra].iter();
        let old = old.map(|old| old.told.pr.clone()).collect();
        all.drop_all(old);
        self.save_said::<T>();
    }

    /// Changes what the user may see of it, in its place. `false` if there is nothing, or if
    /// `change` says that it found nothing to change.
    pub fn edit_said<T: KeptSaid>(
        &mut self,
        pr: &PrId,
        change: impl FnOnce(&mut AboutPr<T>) -> bool,
    ) -> bool {
        let Some(mut said) = self.said_about::<T>(pr).cloned() else {
            return false;
        };
        if !change(&mut said.told) {
            return false;
        }
        T::of_mut(self).replace(said);
        self.save_said::<T>();
        true
    }

    /// Nobody asks about a pull request any more that is merged, closed or gone.
    pub fn drop_old_said(&mut self) {
        self.drop_old_kind::<ReviewHints>();
        self.drop_old_kind::<Replies>();
        self.drop_old_kind::<ProposedSplit>();
    }

    fn drop_old_kind<T: KeptSaid>(&mut self) {
        let data = &self.github.data;
        let is_over = |pr: &PrId| match data.prs.iter().find(|known| known.id == *pr) {
            Some(known) => !known.is_open(),
            None => {
                let repo = data.repos.iter().find(|repo| repo.id == pr.repo);
                repo.is_none_or(|repo| repo.knows_prs)
            }
        };
        let known = T::of(self).known.iter().map(|said| &said.told.pr);
        let over: Vec<PrId> = known.filter(|pr| is_over(pr)).cloned().collect();
        if !over.is_empty() {
            T::of_mut(self).drop_all(over);
            self.save_said::<T>();
        }
    }

    /// The user logged out of GitHub or Jira. Hints have words of both, and one rule for
    /// all that an AI said is easier to know than two.
    pub fn empty_said(&mut self) {
        self.empty_kind::<ReviewHints>();
        self.empty_kind::<Replies>();
        self.empty_kind::<ProposedSplit>();
    }

    fn empty_kind<T: KeptSaid>(&mut self) {
        *T::of_mut(self) = SaidByAi {
            is_emptied: true,
            ..SaidByAi::default()
        };
        // Otherwise a save that still waits would bring them back.
        self.save_said::<T>();
    }

    /// This person is new here. The disk can lose all of it together with what GitHub told
    /// to others, so it gets what is theirs again.
    pub fn keep_only_said_to(&mut self, me: &Person) {
        self.keep_only_kind::<ReviewHints>(me);
        self.keep_only_kind::<Replies>(me);
        self.keep_only_kind::<ProposedSplit>(me);
    }

    fn keep_only_kind<T: KeptSaid>(&mut self, me: &Person) {
        let all = T::of_mut(self);
        let mut known = mem::take(&mut all.known);
        known.retain(|said| said.whose.as_ref() == Some(&me.id));
        let again = |said: &SavedSaid<T>| (said.told.pr.clone(), Some(said.clone()));
        *all = SaidByAi {
            unsaved: known.iter().map(again).collect(),
            known,
            is_emptied: true,
        };
        self.save_said::<T>();
    }

    fn save_said<T: KeptSaid>(&mut self) {
        // A new save replaces one that still waits, so it needs all that is unsaved.
        let all = T::of(self).unsaved.clone();
        let is_emptied = T::of(self).is_emptied;
        let save = move |store: &mut Store| {
            if is_emptied {
                store.forget_all_said::<T>()?;
            }
            all.iter().try_for_each(|(pr, said)| match said {
                Some(said) => store.save_said(said),
                None => store.forget_said::<T>(pr),
            })
        };
        let what = "what an AI said about a pull request";
        self.store.save(T::SOURCE, what, save);
    }
}
