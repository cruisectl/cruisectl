//! What an AI has suggested as rules for each repo, and what the user didn't want.

use std::collections::HashSet;
use std::mem;

use jiff::Timestamp;

use crate::domain::Person;
use crate::domain::rule::{KeptComment, RepoRules, RuleSuggestion, RulesPage};
use crate::engine::Engine;
use crate::engine::state::State;
use crate::engine::trouble::Source;
use crate::store::{Loaded, SavedRules, Store};

const NO_PERSON: &str = "GitHub hasn't said yet who you are. Sync, then look again.";
const NOT_NEWEST: &str = "There are newer suggestions for this repo, so nothing was changed. Look \
                          at them first.";

/// Of each repo, one for each login.
#[derive(Default)]
pub struct RulesOfRepos {
    known: Vec<SavedRules>,
    /// What the disk may lack.
    unsaved: Vec<SavedRules>,
    /// All that the disk had before has to go first.
    is_emptied: bool,
}

impl RulesOfRepos {
    pub fn are_saved(&mut self) {
        self.unsaved.clear();
        self.is_emptied = false;
    }

    fn keep(&mut self, now: &SavedRules) {
        for all in [&mut self.known, &mut self.unsaved] {
            all.retain(|old| old.whose != now.whose || !old.is_of(&now.repo));
            all.push(now.clone());
        }
    }
}

impl Engine {
    /// What the user can decide about in this repo, and the comments behind it.
    pub(in crate::engine) async fn rules_page(&self, repo: &str) -> Result<RulesPage, String> {
        let (me, rules) = {
            let state = self.lock();
            let me = state.github_id().ok_or(NO_PERSON)?.to_string();
            let rules = state.rules_of(repo).map(|known| known.rules.clone());
            (me, rules.unwrap_or_default())
        };
        let known = self.review_comments(&me, repo).await?.items.into_iter();
        let sources: HashSet<_> = rules.sources().cloned().collect();
        let known = known.map(|(comment, _)| comment);
        let comments = known.filter(|comment| sources.contains(&comment.from));
        Ok(RulesPage {
            comments: comments.collect(),
            rules,
        })
    }

    /// See [`StoreBook::review_comments`](crate::engine::works::StoreBook::review_comments).
    pub(in crate::engine) async fn review_comments(
        &self,
        whose: &str,
        repo: &str,
    ) -> Result<Loaded<(KeptComment, Timestamp)>, String> {
        let read = self.book().review_comments(whose, repo).await;
        read.map_err(|error| format!("The comments of reviews in {repo} couldn't be read: {error}"))
    }

    /// The user doesn't want to see this again, or takes that back.
    pub(in crate::engine) fn decide_about_rule(
        &self,
        repo: &str,
        about: &RuleSuggestion,
        is_unwanted: bool,
    ) -> Result<(), String> {
        let mut state = self.lock();
        let Some(mut known) = state.rules_of(repo).cloned() else {
            return Err(NOT_NEWEST.into());
        };
        if !is_unwanted {
            known.rules.take_back(about);
        } else if !known.rules.decline(about) {
            return Err(NOT_NEWEST.into());
        }
        state.keep_rules(&known);
        // No snapshot has them.
        self.save(&state.store);
        Ok(())
    }
}

impl State {
    /// `None` also if they are of somebody else, or until GitHub has said who is logged in.
    pub fn rules_of(&self, repo: &str) -> Option<&SavedRules> {
        let me = self.github_id()?;
        let mut known = self.rules.known.iter();
        known.find(|known| known.whose == me && known.is_of(repo))
    }

    /// The newest answer takes the place of the one before. What the user didn't want is taken
    /// as it is now, since they can have decided about more while the AI was at work.
    pub fn keep_answer_about_rules(&mut self, new: SavedRules) {
        let declined = self.rules_of(&new.repo).map(|known| &known.rules.declined);
        let rules = RepoRules {
            declined: declined.cloned().unwrap_or_default(),
            ..new.rules
        };
        self.keep_rules(&SavedRules { rules, ..new });
    }

    fn keep_rules(&mut self, now: &SavedRules) {
        self.rules.keep(now);
        self.save_rules();
    }

    pub fn load_rules(&mut self) {
        // The disk still has those of somebody else.
        if !self.rules.is_emptied {
            self.rules.known = self.loaded(Source::SavedRules, self.store.rules());
        }
    }

    /// The user logged out of GitHub. The rules have words of it.
    pub fn empty_rules(&mut self) {
        self.rules = RulesOfRepos {
            is_emptied: true,
            ..RulesOfRepos::default()
        };
        // Otherwise a save that still waits would bring them back.
        self.save_rules();
    }

    /// This person is new here. The disk can lose all of it together with what GitHub told
    /// to others, so it gets what is theirs again.
    pub fn keep_only_rules_of(&mut self, me: &Person) {
        let mut known = mem::take(&mut self.rules.known);
        known.retain(|saved| saved.whose == me.id);
        self.rules = RulesOfRepos {
            unsaved: known.clone(),
            known,
            is_emptied: true,
        };
        self.save_rules();
    }

    fn save_rules(&mut self) {
        // A new save replaces one that still waits, so it needs all that is unsaved.
        let all = self.rules.unsaved.clone();
        let is_emptied = self.rules.is_emptied;
        let save = move |store: &mut Store| {
            if is_emptied {
                store.forget_all_rules()?;
            }
            all.iter().try_for_each(|saved| store.save_rules(saved))
        };
        let what = "what an AI suggested as rules";
        self.store.save(Source::SavedRules, what, save);
    }
}
