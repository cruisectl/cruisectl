//! What the state does with the answers of GitHub, and with the user's own ones.

use jiff::Timestamp;

use super::State;
use crate::domain::{OwnAnswer, Person, Pr, PrId, RemarkId, Repo, Story};
use crate::engine::deeds::is_told;
use crate::engine::hub::Hub;
use crate::engine::linking::LinkStories;
use crate::engine::trouble::Source;
use crate::ports::{GitHubAsk, GitHubData, GitHubFetched, PortError};
use crate::store::{OldGitHub, RemarkAnswer, SavedDeed, Store, StoreError};

/// What the user said to a remark, `None` if that has to go from the disk.
pub(super) type UnsavedAnswer = ((PrId, RemarkId), Option<RemarkAnswer>);

impl State {
    pub(super) fn load_github(&mut self) {
        let old = self.store.old_github();
        if old.is_some() {
            self.finish_github_logout();
        }
        if old == Some(OldGitHub::All) {
            self.empty_said();
            self.empty_rules();
        } else {
            self.github = Hub::of_saved(GitHubData {
                me: self.loaded(Source::SavedPrs, self.store.load()).pop(),
                repos: self.loaded_repos(),
                prs: self.loaded(Source::SavedPrs, self.store.load()),
                runs: self.loaded(Source::SavedPrs, self.store.load()),
            });
        }
        let answers = self.loaded(Source::SavedAnswers, self.store.answers());
        let own = |saved: RemarkAnswer| {
            let answer = OwnAnswer {
                answer: saved.answer,
                at: saved.at,
                edited: saved.edited,
                by_agent: saved.by_agent,
            };
            (saved.pr, saved.remark, answer)
        };
        self.github.load_answers(answers.into_iter().map(own));
        let links = self.loaded(Source::SavedLinks, self.store.links());
        self.links.load(links);
    }

    /// The pull requests with the user's own answers and with their stories, which
    /// can change with the news of either side.
    pub(in crate::engine) fn linked_prs(&self, stories: &[Story]) -> Vec<Pr> {
        let keys = stories.iter().map(|story| story.key.clone());
        let keys = LinkStories::of(self.service(), keys);
        let prs = self.github.shown_prs().into_iter();
        let linked = prs.map(|pr| {
            let own = self.own_story(&pr.id);
            self.links.linked_with(pr, &keys, own)
        });
        linked.collect()
    }

    fn loaded_repos(&mut self) -> Vec<Repo> {
        let repos: Vec<Repo> = self.loaded(Source::SavedPrs, self.store.load());
        // What a yes is enough for comes from the settings, never from old data.
        let asking = repos.into_iter().map(|repo| Repo {
            quick_environments: Vec::new(),
            ..repo
        });
        asking.collect()
    }

    /// Takes the answer to this question. `doubtful` is what of
    /// [`Known::doubtful_turns`](crate::engine::deeds::Known::doubtful_turns) there was
    /// when it was asked.
    pub fn take_github(
        &mut self,
        ask: &GitHubAsk,
        answer: Result<GitHubFetched, PortError>,
        doubtful: &[SavedDeed],
    ) {
        let was_read = |deed: &&SavedDeed| answer.as_ref().is_ok_and(|new| is_told(new, deed));
        let doubtful: Vec<SavedDeed> = doubtful.iter().filter(was_read).cloned().collect();
        let old = without_ages(&self.github.data);
        let was_other = |me: &Person| old.me.as_ref().is_none_or(|old| old.id != me.id);
        let answer = answer.and_then(|new| self.github.take(ask, new, Timestamp::now()));
        let Some(problems) = self.trouble.accept(Source::GitHub, "GitHub", answer) else {
            return;
        };
        self.trouble.add(Source::GitHub, problems);
        if let Some(me) = self.github.data.me.clone().filter(was_other) {
            self.keep_only_said_to(&me);
            self.keep_only_comments_of(&me);
            self.keep_only_rules_of(&me);
            self.delete_github_of_others(me);
        } else if self.trouble.is_in(Source::OldGitHub) && !self.store.waits(Source::OldGitHub) {
            // One that waits does more than this, so it keeps its place.
            self.finish_github_logout();
        }
        self.drop_old_said();
        let is_new = old != without_ages(&self.github.data);
        if is_new || self.trouble.is_in(Source::SavedPrs) {
            self.save_github();
        }
        self.move_folder_notes();
        self.settle_turns(&doubtful);
    }

    pub fn save_github(&mut self) {
        let data = self.github.data.clone();
        let save = move |store: &mut Store| {
            store.save_github(data.me.as_slice(), &data.repos, &data.prs, &data.runs)
        };
        self.store.save(Source::SavedPrs, "the pull requests", save);
    }

    /// The user logged out, so nothing of the login may stay, also not in the
    /// database and in the copies of it from before an upgrade.
    pub fn empty_github(&mut self) {
        self.github.empty();
        self.empty_said();
        self.empty_comments();
        self.empty_rules();
        self.trouble.forget(Source::GitHub);
        self.delete_old_github(Store::forget_github);
        // Otherwise a save that still waits would bring it back.
        self.save_github();
    }

    /// This person is new here. That can also be the same one as before an upgrade.
    /// The caller has to save the new data then.
    fn delete_github_of_others(&mut self, me: Person) {
        if self.store.lacks(Source::OldGitHub) {
            // This takes the place of a logout that the disk didn't get to yet.
            self.delete_old_github(Store::forget_github);
        } else {
            self.delete_old_github(move |store| store.forget_github_of_others(&me));
        }
    }

    fn finish_github_logout(&mut self) {
        self.delete_old_github(Store::finish_github_logout);
    }

    fn delete_old_github(
        &mut self,
        delete: impl Fn(&mut Store) -> Result<(), StoreError> + Send + 'static,
    ) {
        let name = "that the old pull requests are gone";
        self.store.save(Source::OldGitHub, name, delete);
    }

    /// Keeps what the user said to this remark. With `None`, they take it back.
    pub fn keep_answer(&mut self, pr: PrId, remark: RemarkId, answer: Option<OwnAnswer>) {
        match &answer {
            Some(answer) => {
                let said = (pr.clone(), remark.clone(), answer.clone());
                self.github.load_answers([said]);
            }
            None => self.github.forget_answer(&pr, &remark),
        }
        let saved = answer.map(|own| RemarkAnswer {
            pr: pr.clone(),
            remark: remark.clone(),
            answer: own.answer,
            at: own.at,
            edited: own.edited,
            by_agent: own.by_agent,
        });
        self.unsaved_answers.push(((pr, remark), saved));
        self.save_answers();
    }

    /// Saves all answers that aren't on the disk yet.
    pub fn save_answers(&mut self) {
        // A new save replaces one that still waits, so it needs all of them.
        let all = self.unsaved_answers.clone();
        let save = move |store: &mut Store| {
            all.iter()
                .try_for_each(|((pr, remark), answer)| match answer {
                    Some(answer) => store.save_answer(answer),
                    None => store.forget_answer(pr, remark),
                })
        };
        self.store.save(Source::SavedAnswers, "your answer", save);
    }
}

/// The ages change with every answer, which is no reason to save anything.
fn without_ages(data: &GitHubData) -> GitHubData {
    let repos = data.repos.iter().map(|repo| Repo {
        synced_at: None,
        ..repo.clone()
    });
    GitHubData {
        repos: repos.collect(),
        ..data.clone()
    }
}
