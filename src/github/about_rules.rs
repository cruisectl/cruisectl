//! What a branch asks for, for somebody who wants to know what a repo lacks.

#[cfg(test)]
mod tests;

use super::error::Failed;
use super::reader::Reader;
use super::rules;
use super::workflows::owner_and_name;
use crate::domain::in_quotes;
use crate::domain::repo_check::BranchRules;

/// Never says that a branch is unprotected if GitHub couldn't protect it, or doesn't have it.
pub(super) async fn read(on: &Reader, repo: &str, branch: &str) -> Result<BranchRules, Failed> {
    owner_and_name(repo)?;
    let read = rules::read_all(on, repo, branch).await?;
    if !read.has_branch {
        let why = format!("GitHub has no branch {} in this repo.", in_quotes(branch));
        return Err(Failed::Refused(why));
    }
    let rules = read.rules;
    if let Some(words) = read.not_in_plan.filter(|_| !rules.is_protected) {
        let why = format!("GitHub offers no rules for the branches of this repo. It says: {words}");
        return Err(Failed::Refused(why));
    }
    let mut required: Vec<String> = Vec::new();
    for check in rules.required {
        if !required.contains(&check.name) {
            required.push(check.name);
        }
    }
    Ok(BranchRules {
        branch: branch.into(),
        required,
        has_other_checks: rules.has_others,
        is_protected: rules.is_protected,
    })
}
