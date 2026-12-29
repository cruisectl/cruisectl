//! Which commits of a branch a work has made itself.

use std::collections::HashSet;

use crate::domain::Sha;
use crate::domain::work::{Merged, StepEnd, Tree, Yield};
use crate::store::{StepLine, StepPart, StepResult};

/// The commits in these steps of a work, but not those with something that the user has changed
/// in its folder. The work pushes theirs too, and also commits for them what they have left
/// there.
pub(super) fn own_commits(lines: &[StepLine]) -> HashSet<Sha> {
    let mut own = HashSet::new();
    let mut newest: Option<&Tree> = None;
    let mut is_of_user = false;
    for line in lines {
        let result = match &line.part {
            StepPart::Began(record) => {
                // Only the user changes the files between two steps.
                if let (Some(newest), Some(now)) = (newest, &record.before.tree) {
                    is_of_user |= newest != now;
                }
                continue;
            }
            StepPart::Ended { result, .. } => result,
        };
        let (StepResult::Said(StepEnd::Done(what)) | StepResult::Seen(what)) = result else {
            continue;
        };
        newest = tree_of(what).or(newest);
        let commit = match what {
            Yield::Commit(commit) => commit.as_ref(),
            Yield::CommitWithout { commit, .. } => Some(commit),
            _ => continue,
        };
        own.extend(commit.filter(|_| !is_of_user).cloned());
        is_of_user = false;
    }
    own
}

fn tree_of(what: &Yield) -> Option<&Tree> {
    match what {
        Yield::Folder { tree, .. }
        | Yield::Prepared { tree, .. }
        | Yield::Read(tree)
        | Yield::Files { tree, .. }
        | Yield::OnlyWords { tree, .. }
        | Yield::Reworded { tree, .. }
        | Yield::Tested { tree, .. }
        | Yield::MergedMain(Merged::Done { tree, .. } | Merged::Conflict { tree, .. }) => {
            Some(tree)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    /// Such a merge has no test in the made-up world whose commits people correct.
    #[test]
    fn a_commit_that_lacks_something_of_the_main_branch_is_its_own_too() {
        let sha = |text: &str| Sha(text.into());
        let ended = |what: Yield| StepLine {
            step: Uuid::from_u128(1),
            part: StepPart::Ended {
                result: StepResult::Seen(what),
                spent: None,
                at: crate::domain::fixtures::at(1),
            },
        };
        let lines = [
            ended(Yield::Commit(Some(sha("one")))),
            ended(Yield::Commit(None)),
            ended(Yield::CommitWithout {
                commit: sha("two"),
                left_out: Vec::new(),
            }),
        ];

        assert_eq!(own_commits(&lines), HashSet::from([sha("one"), sha("two")]));
    }
}
