//! What was kept in a work folder before something was undone or put back.

use std::collections::{HashMap, HashSet};

use jiff::Timestamp;

use super::error::GitError;
use super::leads::names_below;
use super::lost::lost_commits;
use super::program::failure;
use super::repo::Commit;
use super::rescue::KEPT;
use super::stand_in::StandIn;
use super::work_folder::{WorkFolder, WorkFolders};

/// A commit with a name of ours in the work folder, or Git would delete it some day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptCommit {
    pub id: Commit,
    pub title: String,
    pub date: Option<Timestamp>,
    /// So many more commits come with it that no branch has. A commit that only holds what was
    /// staged isn't one of them.
    pub others: usize,
    /// Somebody has taken it over since.
    pub is_on_branch: bool,
}

/// A commit that no branch has.
struct Loose {
    parents: Vec<Commit>,
    title: Vec<u8>,
}

impl WorkFolders {
    /// All that was kept in this folder, the newest first. It changes nothing. Fails if Git
    /// can't read all of it.
    pub async fn kept_work(&self, folder: &WorkFolder) -> Result<Vec<KeptCommit>, GitError> {
        self.check(folder).await?;
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        let named = names_below(&own, KEPT.trim_end_matches('/')).await?;
        if named.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<&str> = named.iter().map(Commit::as_str).collect();
        let which = [&["--no-walk=sorted"], &ids[..]].concat();
        let commits = lost_commits(&own, &which, "", None).await?;
        // It leaves out what has gone since the names were read.
        if commits.len() != named.len() {
            return Err(GitError::Failed(
                "commits that were kept are missing".into(),
            ));
        }
        let loose = loose(&own, &ids).await?;
        let commits = commits.into_iter().map(|commit| KeptCommit {
            others: others(&commit.id, &loose),
            is_on_branch: !loose.contains_key(&commit.id),
            id: commit.id,
            title: commit.title,
            date: commit.date,
        });
        Ok(commits.collect())
    }
}

/// These commits and all before them, without what a branch has, here or on the remote.
async fn loose(own: &StandIn<'_>, ids: &[&str]) -> Result<HashMap<Commit, Loose>, GitError> {
    let words = ["for-each-ref", "--format=^%(objectname)"];
    let words = [&words[..], &["refs/heads", "refs/remotes"]].concat();
    let branches = own.ask(&own.words(&words)).await?;
    let mut list = String::from_utf8_lossy(&branches).into_owned();
    list += &own.without_known().await?;
    for id in ids {
        list = list + id + "\n";
    }
    let call = own.call(["log", "--stdin", "-z", "--format=%H%x00%P%x00%s"]);
    let answer = own
        .answer(&call.long().input(own.list(list.as_bytes())?))
        .await?;
    if answer.code != Some(0) || !answer.errors.is_empty() {
        return Err(failure(&answer));
    }
    let parts: Vec<&[u8]> = answer.text.split(|byte| *byte == 0).collect();
    let (commits, _) = parts.as_chunks();
    let read = |[id, parents, title]: &[&[u8]; 3]| {
        let parents = String::from_utf8_lossy(parents);
        let loose = Loose {
            parents: parents.split(' ').filter_map(Commit::parse).collect(),
            title: title.to_vec(),
        };
        Some((Commit::parse(&String::from_utf8_lossy(id))?, loose))
    };
    let all: Option<_> = commits.iter().map(read).collect();
    all.ok_or_else(|| failure(&answer))
}

fn others(id: &Commit, loose: &HashMap<Commit, Loose>) -> usize {
    let mut seen = HashSet::new();
    let mut next = vec![id];
    while let Some(id) = next.pop() {
        if let Some(commit) = loose.get(id)
            && seen.insert(id)
        {
            next.extend(&commit.parents);
        }
    }
    let staged = usize::from(has_staged(id, loose));
    seen.len().saturating_sub(1 + staged)
}

/// Whether the second parent only holds what was staged, as [`keep`](super::keep::keep) makes
/// it: with the same title, and on the same commit.
fn has_staged(id: &Commit, loose: &HashMap<Commit, Loose>) -> bool {
    let Some(commit) = loose.get(id) else {
        return false;
    };
    let [tip, staged] = &commit.parents[..] else {
        return false;
    };
    let staged = loose.get(staged);
    staged.is_some_and(|staged| staged.parents == [tip.clone()] && staged.title == commit.title)
}
