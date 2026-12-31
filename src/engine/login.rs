//! What a new login or another account means for the engine.
//!
//! Every login has a number. A fetch that began under an older one is not
//! waited for, and its answer is dropped. Calls to Jira hold on to the login
//! that counted when the engine decided to make them, so nothing that is about
//! one account ever goes to another.

use std::collections::HashMap;
use std::mem;
use std::sync::Arc;

use tokio::sync::watch;

use super::core::Engine;
use super::order::Orders;
use super::recent::Recent;
use super::state::State;
use super::sync::Feed;
use super::text::{ACCOUNT_CHANGED, ACCOUNT_CHANGED_MEANWHILE, service_of};
use super::wish::Unsent;
use crate::domain::{JiraAccount, LogEntry, Story, StoryService};
use crate::ports::{AccountNow, Fetched, Jira, PortError};
use crate::protocol::ActionOutcome;
use crate::service::Service;
use crate::store::Copies;

/// Whose data the state holds.
#[derive(Default)]
pub struct Whose {
    /// `None` also if nobody knows it.
    pub account: Option<JiraAccount>,
    /// Whether the user has logged out or changed the account, so not even the
    /// copies from before an upgrade may stay.
    pub left_for_good: bool,
    /// The repos of [`crate::ports::Current`] at the last look.
    pub repos: Option<Vec<String>>,
    /// From where the stories came at the last look.
    service: StoryService,
    /// How the changes ended that ran when the account changed, until their
    /// callers ask.
    ended: HashMap<u64, ActionOutcome>,
}

impl State {
    /// The service that has the stories.
    pub fn service(&self) -> StoryService {
        self.whose.service
    }

    /// Whether the data belongs to someone else. Who can't be told is nobody
    /// else: a typing mistake in the settings must not empty the board.
    pub fn is_foreign(&self, now: &AccountNow) -> bool {
        match now {
            AccountNow::Unknown => false,
            AccountNow::Nobody => self.whose.account.is_some(),
            AccountNow::Unnamed { site, user, board } => match &self.whose.account {
                Some(old) => {
                    let is_user = |user: &String| user.eq_ignore_ascii_case(&old.email);
                    old.site != *site || old.board != *board || !user.iter().all(is_user)
                }
                // Such a board is from before anybody noted whose it is.
                None => self.synced_at().is_some(),
            },
            AccountNow::Known(account) => self.whose.account.as_ref() != Some(account),
        }
    }

    /// If the data is foreign: whether the user has surely left its account. Without a name,
    /// only the settings can have said that it's another one.
    pub fn has_left_for(&self, now: &AccountNow) -> bool {
        self.whose.account.is_some() && matches!(now, AccountNow::Unnamed { .. })
    }

    /// Remembers which service has the stories. Before anybody is logged in, the settings
    /// say it.
    pub fn note_service(&mut self, now: &AccountNow) {
        self.whose.service = match now {
            AccountNow::Known(account) => StoryService::of(Some(account)),
            AccountNow::Unnamed { board, .. } => board.service(),
            AccountNow::Unknown | AccountNow::Nobody => {
                StoryService::of(self.whose.account.as_ref())
            }
        };
    }

    /// Takes the stories of all other repos from the board, if the settings name others than
    /// before. GitHub may have no answer for a long time, and what the user took out must not
    /// stay until then. Returns whether one was there.
    ///
    /// While the settings stay, the board is as GitHub told it: it finds a repo by an old
    /// name too, and its issues have the new one.
    pub fn keep_repos(&mut self, repos: Option<Vec<String>>) -> bool {
        if self.whose.repos == repos {
            return false;
        }
        self.whose.repos.clone_from(&repos);
        self.forget_answer();
        let Some(repos) = repos else {
            return false;
        };
        let is_in_one = |story: &Story| {
            let home = story.key.project();
            home.is_some_and(|home| repos.iter().any(|repo| repo.eq_ignore_ascii_case(home)))
        };
        let count = self.board.stories.len();
        self.board.stories.retain(is_in_one);
        if self.board.stories.len() == count {
            return false;
        }
        self.save_board();
        true
    }

    /// Whether another person logged in with the same settings.
    fn is_of_other_person(&self, answer: &Result<Fetched, PortError>) -> bool {
        let data = answer.as_ref().ok().and_then(|x| x.data.as_ref());
        let me = &self.board.me.id;
        !me.is_empty() && data.is_some_and(|data| data.me.id != *me)
    }

    /// Ends all changes and forgets everything from Jira. Only the log stays. A
    /// board of an unknown account, such as after an upgrade, is no proof that
    /// the user has left it, unless `for_good` says so.
    pub fn change_account(&mut self, now: Option<JiraAccount>, for_good: bool) {
        self.end_changes();
        self.empty_board();
        self.empty_said();
        self.questions.clear();
        self.settled.clear();
        self.orders = Orders::default();
        self.recent = Recent::default();
        self.undo.clear();
        self.edits.undo.clear();
        let is_another = self.whose.account.is_some() && now.is_some();
        self.whose.left_for_good |= for_good || (is_another && self.whose.account != now);
        self.whose.account = now;
        self.delete_board(if self.whose.left_for_good {
            Copies::Delete
        } else {
            Copies::KeepLog
        });
        self.save_board();
    }

    fn end_changes(&mut self) {
        let waiting = mem::take(&mut self.wishes);
        let why = Unsent {
            change: |keys| service_of(keys).says(ACCOUNT_CHANGED),
            undo: |keys| service_of(keys).says(ACCOUNT_CHANGED),
        };
        self.end_unsent(waiting, why);
        for change in mem::take(&mut self.changes) {
            let why = if change.is_untouched() {
                ACCOUNT_CHANGED
            } else {
                ACCOUNT_CHANGED_MEANWHILE
            };
            let why = service_of(&change.keys).says(why);
            self.log_end(change.id, &change.label, &why);
            let outcome = ActionOutcome::Failed(why);
            self.whose.ended.insert(change.id, outcome);
        }
    }

    /// How the change ended, if that was because the account changed. The
    /// caller hears it only once.
    pub fn ended(&mut self, id: u64) -> Option<ActionOutcome> {
        self.whose.ended.remove(&id)
    }

    /// The log for the user. Only other sites than the one of now are named.
    pub fn shown_log(&self) -> Vec<LogEntry> {
        let site = self.whose.account.as_ref().map(|account| &account.site);
        let shown = |entry: &LogEntry| LogEntry {
            site: entry.site.clone().filter(|other| Some(other) != site),
            ..entry.clone()
        };
        self.log.lines().iter().map(shown).collect()
    }
}

impl Engine {
    /// The login for a call to Jira. Before anyone uses it, all that belongs to
    /// another account goes. Takes the locked state, so that this and the
    /// decision to call are one step.
    pub(super) fn jira_now(&self, state: &mut State) -> Arc<dyn Jira> {
        let jira = &self.ports().jira;
        let now = jira.current();
        if state.is_foreign(&now.account) && !state.stop.is_on {
            let for_good = state.has_left_for(&now.account);
            self.start_over(state, now.account.known(), for_good);
        }
        state.note_service(&now.account);
        if !state.stop.is_on && state.keep_repos(now.repos) {
            self.publish(state);
        }
        now.jira.unwrap_or_else(|| jira.clone())
    }

    fn start_over(&self, state: &mut State, account: Option<JiraAccount>, for_good: bool) {
        state.change_account(account, for_good);
        self.sources().forget_account(Feed::Jira);
        self.count_login();
        self.publish(state);
    }

    /// From here on, answers to older questions are dropped. Call this only
    /// with the state locked.
    fn count_login(&self) {
        self.logins().send_modify(|number| *number += 1);
    }

    /// The user logged in or out while the engine runs. If the account is still
    /// the same, its data and the changes stay.
    ///
    /// Returns what has to be asked again because of it.
    pub(super) fn login_changed(&self, service: Service) -> &'static [Feed] {
        match service {
            Service::Jira => {
                self.jira_login_changed();
                &[Feed::Jira]
            }
            Service::Github => {
                let mut state = self.lock();
                let has_issues = self.github_login_changed(&mut state);
                feeds_of_github(has_issues)
            }
        }
    }

    fn jira_login_changed(&self) {
        let mut state = self.lock();
        self.ports().jira.login_changed();
        self.count_login();
        self.jira_now(&mut state);
    }

    /// Whoever is logged in now, only an answer of GitHub can tell. Returns whether the
    /// stories are from there, or were until now.
    fn github_login_changed(&self, state: &mut State) -> bool {
        self.ports().github.login_changed();
        self.github_logins().send_modify(|number| *number += 1);
        state.github.login_changed();
        let is_there = |account: &JiraAccount| account.is_on_github();
        let has_issues = state.whose.account.as_ref().is_some_and(is_there)
            || self.ports().jira.current().account.is_on_github();
        if has_issues {
            self.count_login();
            self.jira_now(state);
        }
        has_issues
    }

    /// The user logged out, so nothing of the account may stay. Returns the same as
    /// [`Self::login_changed`].
    pub(super) fn logged_out(&self, service: Service) -> &'static [Feed] {
        match service {
            Service::Jira => {
                self.jira_login_changed();
                let mut state = self.lock();
                if !state.stop.is_on {
                    let account = state.whose.account.clone();
                    self.start_over(&mut state, account, true);
                }
                &[Feed::Jira]
            }
            Service::Github => {
                let mut state = self.lock();
                let has_issues = self.github_login_changed(&mut state);
                if !state.stop.is_on {
                    if has_issues {
                        let account = state.whose.account.clone();
                        self.start_over(&mut state, account, true);
                    }
                    self.sources().forget_account(Feed::GitHub);
                    state.empty_github();
                    self.publish(&mut state);
                }
                if let Some(files) = self.code_files() {
                    tokio::spawn(async move { files.remove_all_copies().await });
                }
                feeds_of_github(has_issues)
            }
        }
    }

    /// The user wants a sync now.
    pub(super) fn try_login_again(&self) {
        self.ports().jira.try_login_again();
        self.ports().github.try_login_again();
    }

    /// Takes the answer of a fetch, unless there was a new login since. Returns
    /// whether it did.
    pub(super) fn take_jira(&self, login: u64, answer: Result<Fetched, PortError>) -> bool {
        self.take_into(&mut self.lock(), login, answer)
    }

    /// The same for a whole board. An answer about other repos than those of now has stories
    /// of one that is no longer on the board, or lacks some.
    pub(super) fn take_fetched(
        &self,
        login: u64,
        repos: Option<&[String]>,
        answer: Result<Fetched, PortError>,
    ) -> bool {
        let mut state = self.lock();
        state.whose.repos.as_deref() == repos && self.take_into(&mut state, login, answer)
    }

    fn take_into(&self, state: &mut State, login: u64, answer: Result<Fetched, PortError>) -> bool {
        if state.stop.is_on || *self.logins().borrow() != login {
            return false;
        }
        if state.is_of_other_person(&answer) {
            let account = state.whose.account.clone();
            state.change_account(account, true);
            self.count_login();
        }
        state.take_jira(answer);
        self.publish_news(state);
        true
    }

    /// Returns once another login than this one counts.
    pub(super) async fn until_other_login(&self, login: u64) {
        until_other(self.logins(), login).await;
    }

    pub(super) async fn until_other_github_login(&self, login: u64) {
        until_other(self.github_logins(), login).await;
    }

    /// Returns once the change has ended because the account changed.
    pub(super) async fn until_account_changed(&self, id: u64) -> ActionOutcome {
        let mut logins = self.logins().subscribe();
        loop {
            if let Some(outcome) = self.lock().ended(id) {
                return outcome;
            }
            if logins.changed().await.is_err() {
                // The same as above.
                std::future::pending::<()>().await;
            }
        }
    }
}

fn feeds_of_github(has_issues: bool) -> &'static [Feed] {
    if has_issues {
        &[Feed::GitHub, Feed::Jira]
    } else {
        &[Feed::GitHub]
    }
}

async fn until_other(logins: &watch::Sender<u64>, login: u64) {
    let mut logins = logins.subscribe();
    // An error would mean that the engine is gone, but the caller holds it.
    let _ = logins.wait_for(|now| *now != login).await;
}
