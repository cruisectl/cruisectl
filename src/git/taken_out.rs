//! Finds commits that somebody has taken out of the branch of a story.
//!
//! The Git folder of an agent still has them. Without a look here they would count as its new
//! work, and come back.

use std::collections::HashSet;

use super::create::START;
use super::error::GitError;
use super::repo::Commit;
use super::stand_in::StandIn;

/// Whether the branch of the work folder has had any commit of `theirs` before, although `ours`,
/// where it is now, has it no more. Only the reflog and the start of the clone know that: once
/// Git has forgotten the older entries, after 30 days at the earliest, or somebody has deleted
/// the branch and made it anew, nobody can tell.
pub(super) async fn were_taken_out(
    own: &StandIn<'_>,
    branch: &str,
    theirs: &Commit,
    ours: &Commit,
) -> Result<bool, GitError> {
    let name = format!("refs/heads/{branch}");
    let entries = own.call(["log", "--walk-reflogs", "--format=%H", &name, "--"]);
    let mut before = own.ask(&entries).await?;
    // The clone was made with this one, and the reflog begins with the first change after that.
    let start = own.call(["for-each-ref", "--format=%(objectname)", START]);
    before.extend(own.ask(&start).await?);
    let gone = commits(
        own,
        &(String::from_utf8_lossy(&before) + &*format!("^{ours}\n")),
    )
    .await?;
    if gone.is_empty() {
        return Ok(false);
    }
    let new = commits(own, &format!("{theirs}\n^{ours}\n")).await?;
    Ok(!gone.is_disjoint(&new))
}

/// What a list for Git leads to.
async fn commits(own: &StandIn<'_>, list: &str) -> Result<HashSet<String>, GitError> {
    let call = own.call(["rev-list", "--ignore-missing", "--stdin"]).long();
    let answer = own.ask(&call.input(own.list(list.as_bytes())?)).await?;
    let answer = String::from_utf8_lossy(&answer);
    Ok(answer.lines().map(Into::into).collect())
}
