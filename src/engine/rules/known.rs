//! What an AI has suggested as rules for each repo, and what the user didn't want.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::mem;

use jiff::Timestamp;

use crate::domain::rule::{
    CommentHand, KeptComment, RepoRules, RuleComment, RuleSuggestion, RulesPage, how_many_new,
};
use crate::domain::{Person, StoryKey};
use crate::engine::Engine;
use crate::engine::state::State;
use crate::engine::trouble::Source;
use crate::store::{SavedRules, Store, StoreError, UnreadRules};

const NO_PERSON: &str = "GitHub hasn't said yet who you are. Sync, then look again.";
const NOT_LOADED: &str = "What an AI suggested as rules before couldn't be read when the engine \
                          started, so no AI looks for rules now. End the engine with `cruisectl \
                          stop`, then start cruisectl again.";
const NO_ANSWER: &str = "Nobody has asked an AI for rules for this repo yet, so nothing was \
                         changed. Ask one first.";
const NOT_NEWEST: &str = "There are newer suggestions for this repo, so nothing was changed. Look \
                          at them first.";

/// What cruisectl has of the comments in a repo.
pub(in crate::engine) struct KnownComments {
    /// Those that may count, each with the time when it was kept.
    pub comments: Vec<(KeptComment, Timestamp)>,
    /// Nobody knows what their pull requests name.
    others: Vec<KeptComment>,
    /// The pull requests of which that will never be known. They are under the problems.
    damaged: BTreeSet<u32>,
    /// What each of the pull requests has named so far, by its number, if anybody knows it.
    named: BTreeMap<u32, Vec<StoryKey>>,
    pub problems: Vec<String>,
}

/// Of each repo, one for each login.
#[derive(Default)]
pub struct RulesOfRepos {
    known: Vec<SavedRules>,
    /// On the disk, but nobody can read them. No answer may take their place, or what the user
    /// has declined would come back without a word.
    unread: Vec<UnreadRules>,
    /// The disk didn't even say which ones there are.
    are_unknown: bool,
    /// What the disk may lack.
    unsaved: Vec<SavedRules>,
    /// All that the disk had before has to go first.
    is_emptied: bool,
    by_itself: LooksByItself,
}

/// What came of the looks for rules that nobody asked for, by the repo in lowercase.
#[derive(Default)]
struct LooksByItself {
    /// When the last one began, also if the disk can't have that.
    began: HashMap<String, Timestamp>,
    /// Why there was none.
    hindered: HashMap<String, String>,
}

impl KnownComments {
    pub fn told(&self, has_say: impl Fn(&CommentHand) -> bool) -> Vec<RuleComment> {
        let all = self.comments.iter();
        all.map(|(comment, kept)| comment.as_told(*kept, &has_say))
            .collect()
    }

    /// Those that can lead to a rule.
    pub fn of_use(&self) -> impl Iterator<Item = &KeptComment> {
        let all = self.comments.iter().map(|(comment, _)| comment);
        all.filter(|comment| !comment.is_rejected)
    }

    /// How many others would count, if somebody knew what their pull requests name. Those of
    /// a damaged one never will.
    pub fn unnamed(&self) -> usize {
        let of_use = self.others.iter().filter(|comment| {
            !comment.is_rejected && !self.damaged.contains(&comment.from.pr.number)
        });
        of_use.count()
    }

    /// All that these pull requests name, each once.
    pub fn named_by(&self, prs: &BTreeSet<u32>) -> Vec<StoryKey> {
        let named = prs.iter().filter_map(|pr| self.named.get(pr));
        let keys: BTreeSet<&StoryKey> = named.flatten().collect();
        keys.into_iter().cloned().collect()
    }

    /// How many are new since then. Those of people who can surely not change the repo don't
    /// count. About all others, only GitHub knows.
    fn how_many_new(&self, asked: Option<Timestamp>) -> usize {
        how_many_new(&self.told(|_| true), asked)
    }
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
        let (me, rules, hindered) = {
            let state = self.lock();
            let me = state.github_id().ok_or(NO_PERSON)?.to_string();
            let rules = state.rules_of(repo).map(|known| known.rules.clone());
            let hindered = &state.rules.by_itself.hindered;
            let hindered = hindered.get(&repo.to_lowercase()).cloned();
            (me, rules.unwrap_or_default(), hindered)
        };
        let unread = self.has_readable_rules(repo).err();
        // Without the setting, nobody expects one.
        let hindered = match hindered {
            Some(why) if self.may_look_by_itself(repo).await => Some(why),
            _ => None,
        };
        let known = self.known_comments(&me, repo).await?;
        let new_comments = known.how_many_new(rules.asked_last());
        let (unnamed, problems) = (known.unnamed(), known.problems);
        let sources: HashSet<_> = rules.sources().cloned().collect();
        let of_use = known.comments.into_iter().map(|(comment, _)| comment);
        let known = of_use.chain(known.others);
        let comments = known.filter(|comment| sources.contains(&comment.from));
        Ok(RulesPage {
            comments: comments.collect(),
            rules,
            unread,
            new_comments,
            unnamed,
            hindered,
            problems,
            site: self.ports().github.site(),
        })
    }

    /// Those of the comments that this person has read.
    pub(in crate::engine) async fn known_comments(
        &self,
        whose: &str,
        repo: &str,
    ) -> Result<KnownComments, String> {
        let kept = self.book().review_comments(whose, repo).await;
        let kept = kept.map_err(|error| cannot_read(repo, &error))?;
        let prs = self.book().commented_prs(whose, repo).await;
        let prs = prs.map_err(|error| cannot_read(repo, &error))?;
        let mut named: BTreeMap<u32, Vec<StoryKey>> = BTreeMap::new();
        for known in prs.items {
            if let Some(keys) = known.named {
                named.entry(known.pr.number).or_default().extend(keys);
            }
        }
        // It can name more since somebody has read its comments.
        let of_comments: BTreeSet<_> = kept.items.iter().map(|(it, _)| &it.from.pr).collect();
        let state = self.lock();
        for pr in of_comments {
            if let Some(keys) = state.keys_in_pr(pr) {
                named.entry(pr.number).or_default().extend(keys);
            }
        }
        drop(state);
        named.retain(|number, _| !prs.damaged.contains(number));
        let (comments, others): (Vec<_>, Vec<_>) = kept
            .items
            .into_iter()
            .partition(|(comment, _)| named.contains_key(&comment.from.pr.number));
        Ok(KnownComments {
            comments,
            others: others.into_iter().map(|(comment, _)| comment).collect(),
            damaged: prs.damaged,
            named,
            problems: kept.problems.into_iter().chain(prs.problems).collect(),
        })
    }

    /// Fails if what is known about the rules for this repo can't be read.
    pub(in crate::engine) fn has_readable_rules(&self, repo: &str) -> Result<(), String> {
        self.lock().has_readable_rules(repo)
    }

    /// How many of the user's comments in this repo can be new. `None` if nobody knows.
    pub(in crate::engine) async fn new_comments(&self, repo: &str) -> Option<usize> {
        let me = self.lock().github_id()?.to_string();
        let known = self.known_comments(&me, repo).await.ok()?;
        Some(known.how_many_new(self.asked_for_rules(repo)))
    }

    pub(in crate::engine) fn asked_for_rules(&self, repo: &str) -> Option<Timestamp> {
        self.lock().rules_of(repo)?.rules.asked_last()
    }

    /// The user doesn't want to see this again, or takes that back.
    pub(in crate::engine) fn decide_about_rule(
        &self,
        repo: &str,
        about: &RuleSuggestion,
        is_unwanted: bool,
    ) -> Result<(), String> {
        self.has_readable_rules(repo)?;
        let mut state = self.lock();
        // A look that failed leaves no answer.
        let known = state.rules_of(repo).cloned();
        let Some(mut known) = known.filter(|known| known.rules.answer.is_some()) else {
            return Err(NO_ANSWER.into());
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

fn cannot_read(repo: &str, error: &StoreError) -> String {
    format!("The comments of reviews in {repo} couldn't be read: {error}")
}

fn unreadable(repo: &str) -> String {
    format!(
        "What an AI suggested for {repo}, and what you declined there, can't be read any more, so \
         no AI looks for rules for it. If you have used a newer cruisectl before, update. To begin \
         anew, log out of GitHub with `cruisectl logout github`, which also deletes the saved \
         review comments."
    )
}

impl State {
    fn has_readable_rules(&self, repo: &str) -> Result<(), String> {
        if self.rules.are_unknown {
            return Err(NOT_LOADED.into());
        }
        let mut unread = self.rules.unread.iter();
        let is_it = |it: &UnreadRules| {
            self.github_id() == Some(&it.whose) && it.repo.eq_ignore_ascii_case(repo)
        };
        if unread.any(is_it) {
            return Err(unreadable(repo));
        }
        Ok(())
    }

    /// When cruisectl looked there last without being asked.
    pub fn looked_for_rules(&self, repo: &str) -> Option<Timestamp> {
        let began = self.rules.by_itself.began.get(&repo.to_lowercase());
        let known = self.rules_of(repo).and_then(|known| known.rules.looked);
        began.copied().max(known)
    }

    /// A look begins now, or the last one was none.
    pub fn set_look_for_rules(&mut self, repo: &str, at: Option<Timestamp>) {
        let began = &mut self.rules.by_itself.began;
        match at {
            Some(at) => began.insert(repo.to_lowercase(), at),
            None => began.remove(&repo.to_lowercase()),
        };
        self.change_rules(repo, |rules| rules.looked = at);
    }

    /// `None` if nothing did.
    pub fn hinder_rules(&mut self, repo: &str, why: Option<String>) {
        let hindered = &mut self.rules.by_itself.hindered;
        let repo = repo.to_lowercase();
        match why {
            Some(why) => hindered.insert(repo, why),
            None => hindered.remove(&repo),
        };
    }

    /// An AI begins now, without being asked by the user. It gets the comments of that time.
    pub fn try_for_rules(&mut self, repo: &str, read_at: Timestamp) {
        self.change_rules(repo, |rules| rules.tried = Some(read_at));
    }

    fn change_rules(&mut self, repo: &str, change: impl FnOnce(&mut RepoRules)) {
        // What nobody can read stays as it is.
        if self.has_readable_rules(repo).is_err() {
            return;
        }
        let Some(me) = self.github_id().map(String::from) else {
            return;
        };
        let known = self.rules_of(repo).cloned();
        let mut known = known.unwrap_or_else(|| SavedRules {
            whose: me,
            repo: repo.into(),
            asked: None,
            rules: RepoRules::default(),
        });
        change(&mut known.rules);
        self.keep_rules(&known);
    }

    /// `None` also if they are of somebody else, or until GitHub has said who is logged in.
    pub fn rules_of(&self, repo: &str) -> Option<&SavedRules> {
        let me = self.github_id()?;
        let mut known = self.rules.known.iter();
        known.find(|known| known.whose == me && known.is_of(repo))
    }

    /// The newest answer takes the place of the one before. What the user didn't want is taken
    /// as it is now, since they can have decided about more while the AI was at work.
    pub fn keep_answer_about_rules(&mut self, new: SavedRules) {
        let known = self.rules_of(&new.repo).map(|known| known.rules.clone());
        let rules = RepoRules {
            answer: new.rules.answer,
            ..known.unwrap_or_default()
        };
        self.hinder_rules(&new.repo, None);
        self.keep_rules(&SavedRules { rules, ..new });
    }

    fn keep_rules(&mut self, now: &SavedRules) {
        self.rules.keep(now);
        self.save_rules();
    }

    pub fn load_rules(&mut self) {
        // The disk still has those of somebody else.
        if !self.rules.is_emptied {
            let (known, unread) = (self.store.rules(), self.store.unread_rules());
            self.rules.are_unknown = known.is_err() || unread.is_err();
            self.rules.known = self.loaded(Source::SavedRules, known);
            self.rules.unread = unread.unwrap_or_default();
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
        let mut unread = mem::take(&mut self.rules.unread);
        unread.retain(|of| of.whose == me.id);
        self.rules = RulesOfRepos {
            unread,
            are_unknown: false,
            unsaved: known.clone(),
            known,
            is_emptied: true,
            by_itself: LooksByItself::default(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::samples::repo_rules;

    fn of(whose: &str, repo: &str, asked: &str) -> SavedRules {
        SavedRules {
            whose: whose.into(),
            repo: repo.into(),
            asked: Some(asked.into()),
            rules: repo_rules(),
        }
    }

    #[test]
    fn a_new_answer_takes_only_the_place_of_the_same_login_and_repo() {
        let mut rules = RulesOfRepos::default();
        let [other_login, other_repo] = [of("b2", "shop/pay", "1"), of("a1", "shop/web", "1")];
        for saved in [&other_login, &other_repo, &of("a1", "shop/pay", "1")] {
            rules.keep(saved);
        }
        let new = of("a1", "Shop/Pay", "2");

        rules.keep(&new);

        let left = [other_login, other_repo, new];
        assert_eq!((rules.known, rules.unsaved), (left.to_vec(), left.to_vec()));
    }
}
