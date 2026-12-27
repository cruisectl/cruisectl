//! Finds out which repo has another name now than in our log. GitHub only tells the new one,
//! and then the same thing would count twice.

use std::collections::{HashMap, HashSet};

use jiff::SignedDuration;

use super::from_works::Trace;
use crate::domain::report::{Done, Item, Place};
use crate::domain::{PrId, Sha};
use crate::ports::{ActivePr, GitHubActivity};

/// How far the same thing can be apart in our log and at GitHub.
const NEAR: SignedDuration = SignedDuration::from_mins(2);

/// The names of today, by the old ones in small letters.
pub struct Names(HashMap<String, String>);

impl Names {
    /// Only what GitHub never names can be an old name.
    pub fn find(did: &GitHubActivity, ours: &[Item], traces: &[Trace]) -> Self {
        let theirs = &did.facts.items;
        let of_items = theirs.iter().filter_map(|item| repo_of(&item.done));
        let of_prs = did.prs.iter().map(|pr| pr.id.repo.as_str());
        let now: HashSet<String> = of_items.chain(of_prs).map(str::to_lowercase).collect();
        let mut names = Self(HashMap::new());
        let mut note = |old: &str, new: &str| {
            let old = old.to_lowercase();
            if !old.is_empty() && !now.contains(&old) {
                names.0.entry(old).or_insert_with(|| new.into());
            }
        };
        let commits: HashMap<&Sha, &str> = theirs
            .iter()
            .filter_map(|item| match &item.done {
                Done::Committed { repo, sha, .. } => Some((sha, repo.as_str())),
                _ => None,
            })
            .collect();
        for trace in traces {
            for repo in trace.commits.iter().filter_map(|sha| commits.get(sha)) {
                note(&trace.repo, repo);
            }
            let number = trace.pr.as_ref().map(|pr| pr.number);
            let is_it = |pr: &ActivePr| Some(pr.id.number) == number && pr.branch == trace.branch;
            for pr in did.prs.iter().filter(|pr| is_it(pr)) {
                note(&trace.repo, &pr.id.repo);
            }
        }
        for our in ours {
            let same = theirs.iter().find(|their| is_same_elsewhere(our, their));
            let repos = same.and_then(|same| repo_of(&our.done).zip(repo_of(&same.done)));
            if let Some((old, new)) = repos {
                note(old, new);
            }
        }
        names
    }

    fn renew(&self, repo: &mut String) {
        if let Some(now) = self.0.get(&repo.to_lowercase()) {
            repo.clone_from(now);
        }
    }

    pub fn renew_item(&self, item: &mut Item) {
        match &mut item.done {
            Done::Committed { repo, .. } | Done::Deployed { repo, .. } => self.renew(repo),
            Done::Opened { pr, .. }
            | Done::Merged { pr, .. }
            | Done::Reviewed { pr, .. }
            | Done::Answered(Place::Pr(pr)) => self.renew(&mut pr.repo),
            Done::Moved(_) | Done::Answered(Place::Story) => {}
        }
    }

    pub fn renew_trace(&self, trace: &mut Trace) {
        self.renew(&mut trace.repo);
        if let Some(pr) = &mut trace.pr {
            self.renew(&mut pr.repo);
        }
    }
}

fn repo_of(done: &Done) -> Option<&str> {
    match done {
        Done::Committed { repo, .. } | Done::Deployed { repo, .. } => Some(repo),
        done => pr_of(done).map(|pr| pr.repo.as_str()),
    }
}

pub fn pr_of(done: &Done) -> Option<&PrId> {
    match done {
        Done::Opened { pr, .. }
        | Done::Merged { pr, .. }
        | Done::Reviewed { pr, .. }
        | Done::Answered(Place::Pr(pr)) => Some(pr),
        Done::Moved(_)
        | Done::Answered(Place::Story)
        | Done::Committed { .. }
        | Done::Deployed { .. } => None,
    }
}

/// Whether both can be the same but for the name of the repo.
fn is_same_elsewhere(our: &Item, their: &Item) -> bool {
    let is_near = our
        .at
        .zip(their.at)
        .is_some_and(|(one, other)| one.duration_since(other).abs() <= NEAR);
    match (&our.done, &their.done) {
        // GitHub gives each run a number that no other repo has.
        (Done::Deployed { run, .. }, Done::Deployed { run: other, .. }) => run == other,
        (Done::Opened { pr, .. }, Done::Opened { pr: other, .. })
        | (Done::Merged { pr, .. }, Done::Merged { pr: other, .. })
        | (Done::Reviewed { pr, .. }, Done::Reviewed { pr: other, .. })
        | (Done::Answered(Place::Pr(pr)), Done::Answered(Place::Pr(other))) => {
            is_near && pr.number == other.number
        }
        _ => false,
    }
}
