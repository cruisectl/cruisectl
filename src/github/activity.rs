//! What the user did in some time, also outside of cruisectl.
//!
//! GitHub only counts that for each day. So a search in each repo finds the pull
//! requests, and they tell what the user did there. Whatever can't be read is named,
//! and the rest stays.

use std::collections::{HashSet, VecDeque};
use std::ops::Range;

use jiff::Timestamp;
use tokio::time::Instant;

use self::repo::Repo;
use super::error::Failed;
use super::line::Whose;
use super::reader::Reader;
use super::repos::Watched;
use crate::domain::report::{Done, Item, Missing, Source, Unread, Who};
use crate::ports::GitHubActivity;

mod approvals;
mod commits;
pub(super) mod merged;
mod prs;
mod repo;

const NO_REPOS: &str = "Your settings have no repo with a name on GitHub. Add one under [[repos]].";

/// What all requests share.
struct Asking<'a> {
    on: Reader,
    /// Accounts of people that count as an AI.
    ai_reviewers: &'a [String],
    /// Whether stories are issues on GitHub.
    issues: bool,
    time: &'a Range<Timestamp>,
}

impl Asking<'_> {
    /// Something of the user. GitHub can't tell whether an agent did it.
    fn item(&self, at: Option<Timestamp>, done: Done, link: String) -> Option<Item> {
        let is_in = at.is_none_or(|at| self.time.contains(&at));
        is_in.then_some(Item {
            at,
            who: Who::Me,
            story: None,
            done,
            link: Some(link),
            source: Source::Service,
        })
    }
}

pub(super) async fn read(
    on: &Reader,
    watched: &Watched,
    time: &Range<Timestamp>,
) -> Result<GitHubActivity, Failed> {
    if watched.repos.is_empty() {
        return Err(Failed::NotSent(NO_REPOS.into()));
    }
    let end = Whose::User.end();
    let on = on.for_user().until(end);
    let asking = Asking {
        on,
        ai_reviewers: &watched.ai_reviewers,
        issues: watched.issues,
        time,
    };
    let mut repos: Vec<Repo> = watched.repos.iter().map(|name| Repo::new(name)).collect();
    // The others would only hear the same.
    let mut stopped: Option<Failed> = None;
    // One page of each repo after the other, so that a busy one keeps no other out.
    let mut open: VecDeque<&mut Repo> = repos.iter_mut().collect();
    while let Some(repo) = open.pop_front() {
        let asked = match &stopped {
            Some(why) => Err(why.clone()),
            None => repo.ask(&asking).await,
        };
        let Err(why) = asked else {
            if !repo.is_over() {
                open.push_back(repo);
            }
            continue;
        };
        if matches!(why, Failed::Login(_)) {
            return Err(why);
        }
        if ends_all(&why, end) {
            stopped = Some(why.clone());
        }
        repo.fail(&why);
        // Its other question can still have an answer.
        if !repo.is_over() {
            open.push_back(repo);
        }
    }
    if let Some(why) = stopped
        && repos.iter().all(|repo| !repo.has_answered())
    {
        return Err(why);
    }

    let mut all = GitHubActivity::default();
    let mut waiting = Vec::new();
    for repo in repos {
        waiting.extend(repo.tell(&asking, &mut all));
    }
    approvals::read(&asking, end, waiting, &mut all).await?;
    let mut commits = HashSet::new();
    all.facts.items.retain(|item| match &item.done {
        // A branch can have those of another one.
        Done::Committed { sha, .. } => commits.insert(sha.clone()),
        _ => true,
    });
    all.facts
        .items
        .sort_by_key(|item| (item.at.is_none(), item.at));
    Ok(all)
}

/// Whether nothing else can be read after this. Everything else is about one repo or
/// one question.
fn ends_all(why: &Failed, end: Instant) -> bool {
    matches!(why, Failed::Offline | Failed::Limit { .. }) || Instant::now() >= end
}

/// Whether the user knows already why a repo lacks something like this.
fn is_explained(what: Missing, of_repo: &[Unread]) -> bool {
    let mut known = of_repo.iter().map(|unread| unread.what);
    known.any(|known| known == what || known == Missing::Something)
}

/// What the user gets to know once, even if several questions end like this.
fn note(all: &mut Vec<Unread>, what: Missing, place: &str, why: &(impl ToString + ?Sized)) {
    let place = Some(place.into());
    let why = why.to_string();
    let unread = Unread { what, place, why };
    if !all.contains(&unread) {
        all.push(unread);
    }
}
