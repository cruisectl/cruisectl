//! Fixes for comments of colleagues, with every variant.

use uuid::Uuid;

use super::{at, pr_id, sha, spent, talk};
use crate::domain::fixes::{FixState, KeptFix, MadeFix};
use crate::domain::replies::{AskedThread, ReplyGap};
use crate::domain::work::{SeenTests, StepEnd, TestsEnd, Tree, WorkId};

/// Fails to compile when a variant is added. Then add it below.
const _: fn(FixState) = |state| match state {
    FixState::Making
    | FixState::Made(_)
    | FixState::Cannot(_)
    | FixState::Unchanged
    | FixState::Ended(_) => {}
};

pub fn made_fix() -> KeptFix {
    let thread = talk().threads.remove(0);
    KeptFix {
        id: WorkId(Uuid::from_u128(81)),
        pr: pr_id(),
        branch: "feature/PAY-129-refund".into(),
        head: sha(),
        whose: "1".into(),
        by: "Claude Code".into(),
        since: at(5),
        state: FixState::Made(Box::new(MadeFix {
            commit: sha(),
            tree: Tree("4b825dc642cb6eb9a060e54bf8d69288fbee4904".into()),
            asked: AskedThread::new(&thread),
            gaps: vec![ReplyGap::Title],
            tests: Some(SeenTests {
                command: Some("just test".into()),
                is_setup: false,
                how: TestsEnd::Passed,
                output: "12 passed".into(),
                blocked: Vec::new(),
                is_memory_open: false,
                at: at(6),
            }),
        })),
        thread: thread.id,
        spent: Some(spent()),
        to_know: vec!["The setup has changed a file.".into()],
    }
}

/// In every state.
pub fn kept_fixes() -> Vec<KeptFix> {
    let others = [
        FixState::Making,
        FixState::Cannot("The comment is about another file.".into()),
        FixState::Unchanged,
        FixState::Ended(StepEnd::Stopped),
    ];
    let others = (82..).zip(others).map(|(id, state)| KeptFix {
        id: WorkId(Uuid::from_u128(id)),
        state,
        ..made_fix()
    });
    [made_fix()].into_iter().chain(others).collect()
}
