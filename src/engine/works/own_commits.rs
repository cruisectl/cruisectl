//! Which commits of a branch a work has made itself.

use crate::domain::numbers::WorkCommits;
use crate::domain::work::{Merged, StepEnd, Tree, Yield};
use crate::store::{StepLine, StepPart, StepResult};

/// The commits in these steps of a work, but not those with something that the user has changed
/// in its folder. The work pushes theirs too, and also commits for them what they have left
/// there.
pub(super) fn own_commits(lines: &[StepLine]) -> WorkCommits {
    let mut commits = WorkCommits::default();
    let mut newest: Option<&Tree> = None;
    // Whether the step may have changed files since then, and hasn't told.
    let mut is_cut = false;
    let mut writes = false;
    let mut by = Writer::Agent;
    for line in lines {
        let result = match &line.part {
            StepPart::Began(record) => {
                writes = record.step.changes_files();
                if let Some(now) = &record.before.tree {
                    if newest.is_some_and(|newest| newest != now) {
                        by = by.max(if is_cut {
                            Writer::Unclear
                        } else {
                            Writer::User
                        });
                    }
                    newest = Some(now);
                    is_cut = false;
                }
                continue;
            }
            StepPart::Ended { result, .. } => result,
        };
        let (StepResult::Said(StepEnd::Done(what)) | StepResult::Seen(what)) = result else {
            is_cut |= writes;
            continue;
        };
        if let Some(tree) = tree_of(what) {
            newest = Some(tree);
            is_cut = false;
        }
        let commit = match what {
            Yield::Commit(commit) => commit.as_ref(),
            Yield::CommitWithout { commit, .. } => Some(commit),
            _ => continue,
        };
        match by {
            Writer::Agent => commits.ours.extend(commit.cloned()),
            Writer::Unclear => commits.unclear.extend(commit.cloned()),
            Writer::User => {}
        }
        by = Writer::Agent;
    }
    commits
}

/// Who has changed something since the last commit. Between two steps that is the user, but
/// after a step that was cut short it can also be its agent. The last one that fits counts.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Writer {
    Agent,
    Unclear,
    User,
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
    use crate::domain::Sha;
    use crate::domain::fixtures::at;
    use crate::domain::work::{Before, LimitKind, Step, StepRecord};

    fn sha(text: &str) -> Sha {
        Sha(text.into())
    }

    fn tree(text: &str) -> Tree {
        Tree(text.into())
    }

    /// A step that finds these files.
    fn began(step: Step, files: Option<&str>) -> StepLine {
        let record = StepRecord {
            id: Uuid::nil(),
            step,
            attempt: 1,
            before: Before {
                tree: files.map(tree),
                ..Before::default()
            },
            began: at(1),
            is_left: false,
            is_stopped: false,
            is_counted: false,
            is_gone: false,
            is_lost: false,
            why: None,
        };
        StepLine {
            step: Uuid::nil(),
            part: StepPart::Began(Box::new(record)),
        }
    }

    fn ended_as(result: StepResult) -> StepLine {
        StepLine {
            step: Uuid::nil(),
            part: StepPart::Ended {
                result,
                spent: None,
                at: at(1),
            },
        }
    }

    fn ended(what: Yield) -> StepLine {
        ended_as(StepResult::Seen(what))
    }

    fn commit(name: &str) -> StepLine {
        ended(Yield::Commit(Some(sha(name))))
    }

    fn tested(files: &str) -> StepLine {
        ended(Yield::Tested {
            tree: tree(files),
            passed: true,
        })
    }

    fn commits(ours: &[&str], unclear: &[&str]) -> WorkCommits {
        let all = |names: &[&str]| names.iter().map(|name| sha(name)).collect();
        WorkCommits {
            ours: all(ours),
            unclear: all(unclear),
        }
    }

    /// Such a merge has no test in the made-up world whose commits people correct.
    #[test]
    fn a_commit_that_lacks_something_of_the_main_branch_is_its_own_too() {
        let lines = [
            commit("one"),
            ended(Yield::Commit(None)),
            ended(Yield::CommitWithout {
                commit: sha("two"),
                left_out: Vec::new(),
            }),
        ];

        assert_eq!(own_commits(&lines), commits(&["one", "two"], &[]));
    }

    /// The setup and a merge of the main branch leave other files too.
    #[test]
    fn what_a_step_has_left_is_no_change_of_the_user() {
        let done = Merged::Done {
            commit: sha("merge"),
            tree: tree("new"),
        };
        let prepared = Yield::Prepared {
            tree: tree("new"),
            to_know: None,
        };
        for (step, what) in [
            (Step::MergeMain, Yield::MergedMain(done)),
            (Step::Prepare, prepared),
        ] {
            let lines = [
                tested("old"),
                began(step, Some("old")),
                ended(what),
                began(Step::Commit, Some("new")),
                commit("one"),
            ];
            assert_eq!(own_commits(&lines), commits(&["one"], &[]), "{step:?}");
        }
    }

    #[test]
    fn what_changed_between_two_steps_is_of_the_user() {
        let lines = [
            tested("old"),
            began(Step::Test, Some("theirs")),
            tested("theirs"),
            began(Step::Commit, Some("theirs")),
            commit("theirs"),
            began(Step::Fix, Some("theirs")),
            tested("next"),
            began(Step::Commit, Some("next")),
            commit("ours"),
        ];

        assert_eq!(own_commits(&lines), commits(&["ours"], &[]));
    }

    /// The agent had written something, and nobody looked before the user had the folder.
    #[test]
    fn after_a_step_was_cut_short_nobody_can_tell_who_changed_the_files() {
        let ends = [
            StepResult::Unknown,
            StepResult::NotDone,
            StepResult::Said(StepEnd::Stopped),
            StepResult::Said(StepEnd::Limit(LimitKind::Time)),
        ];
        for (nth, end) in ends.into_iter().enumerate() {
            let cut = [tested("old"), began(Step::Fix, Some("old")), ended_as(end)];
            let goes_on = [
                began(Step::Test, Some("new")),
                // It says nothing about the files.
                ended_as(StepResult::NotDone),
                began(Step::Commit, Some("new")),
                commit("one"),
                began(Step::Commit, Some("new")),
                commit("two"),
            ];
            let lines = [&cut[..], &goes_on].concat();
            let found = own_commits(&lines);
            assert_eq!(found, commits(&["two"], &["one"]), "end {nth}");

            // Nothing is different.
            let same = [began(Step::Commit, Some("old")), commit("one")];
            let found = own_commits(&[&cut[..], &same].concat());
            assert_eq!(found, commits(&["one"], &[]), "end {nth}");

            // Somebody looked, and only then the user changed something.
            let looked = [
                began(Step::ReadFolder, None),
                ended(Yield::Read(tree("half"))),
                began(Step::Test, Some("new")),
                commit("one"),
            ];
            let found = own_commits(&[&cut[..], &looked].concat());
            assert_eq!(found, commits(&[], &[]), "end {nth}");

            // The same, although the step in between says nothing about the files.
            let silent = [
                began(Step::Commit, Some("new")),
                ended_as(StepResult::NotDone),
                began(Step::Commit, Some("newer")),
                commit("one"),
            ];
            let found = own_commits(&[&cut[..], &silent].concat());
            assert_eq!(found, commits(&[], &[]), "end {nth}");

            // What the user changes later is surely theirs.
            let later = [
                began(Step::Test, Some("new")),
                tested("new"),
                began(Step::Test, Some("newer")),
                commit("one"),
            ];
            let found = own_commits(&[&cut[..], &later].concat());
            assert_eq!(found, commits(&[], &[]), "end {nth}");
        }
    }

    #[test]
    fn a_change_of_the_user_stays_theirs_after_a_step_that_was_cut_short() {
        let lines = [
            tested("old"),
            began(Step::Test, Some("theirs")),
            ended_as(StepResult::NotDone),
            began(Step::Commit, Some("with more")),
            commit("one"),
        ];

        assert_eq!(own_commits(&lines), commits(&[], &[]));
    }

    /// A step that only reads has written nothing.
    #[test]
    fn after_a_step_that_only_reads_a_change_is_of_the_user() {
        let lines = [
            tested("old"),
            began(Step::Review, Some("old")),
            ended_as(StepResult::Said(StepEnd::Stopped)),
            began(Step::Test, Some("new")),
            commit("one"),
        ];

        assert_eq!(own_commits(&lines), commits(&[], &[]));
    }
}
