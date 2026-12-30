//! Ending a merge that waits, beside agents that may work on the same branch.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use tokio::sync::Notify;

use super::stage::*;
use crate::domain::half_merge::{
    ForgottenMerge, LateInMerge, MergeAt, MergeEnd, MergeEnded, MergeFolder,
};
use crate::domain::put_aside::FirstOf;
use crate::domain::work::{UserWish, WorkRequest};
use crate::domain::{AgentAnswer, Content, Subject};
use crate::engine::hosting::HalfMerges;
use crate::engine::works::Failure;
use crate::protocol::ActionOutcome;

const BRANCH: &str = "feat/PAY-155";

#[derive(Default)]
struct OneMerge {
    ended: Mutex<Vec<(MergeAt, MergeEnd)>>,
    /// Waits for `go_on` while it ends.
    is_slow: bool,
    has_begun: Notify,
    go_on: Notify,
}

#[async_trait]
impl HalfMerges for OneMerge {
    async fn look_at_merge(&self, at: &MergeAt) -> Result<Option<MergeFolder>, Failure> {
        match &*at.branch {
            // Anybody who can push a branch can choose such a name.
            "gone" => Err(failure("No folder of 'pl\u{202e}ain'")),
            _ => Ok(None),
        }
    }

    async fn end(&self, at: &MergeAt, how: &MergeEnd) -> Result<MergeEnded, Failure> {
        self.has_begun.notify_one();
        if self.is_slow {
            self.go_on.notified().await;
        }
        let mut ended = self.ended.lock().expect("no panic");
        ended.push((at.clone(), how.clone()));
        Ok(done())
    }
}

impl OneMerge {
    fn ended(&self) -> Vec<(MergeAt, MergeEnd)> {
        self.ended.lock().expect("no panic").clone()
    }
}

fn done() -> MergeEnded {
    MergeEnded::Forgotten(ForgottenMerge {
        path: "/works/billing".into(),
        kept: vec![],
        late: LateInMerge {
            taken_back: vec![],
            rescued: FirstOf {
                first: Vec::new(),
                total: 0,
            },
        },
    })
}

fn on(branch: &str) -> MergeAt {
    MergeAt {
        // As GitHub takes it too.
        repo: REPO.to_uppercase(),
        branch: branch.into(),
    }
}

async fn with(merge: OneMerge) -> (Stage, Arc<OneMerge>) {
    let stage = Stage::without_agents().await;
    let merge = Arc::new(merge);
    let host = stage.host().with_live(stage.live());
    stage.engine.set_host(host.with_merges(merge.clone()));
    (stage, merge)
}

#[tokio::test]
async fn a_look_at_a_merge_works_beside_an_agent_and_its_error_is_safe_to_show() {
    let (stage, _) = with(OneMerge::default()).await;
    let session = stage.start().await;

    let look = stage.engine.look_at(Subject::HalfMerge(on(BRANCH))).await;

    assert_eq!(look, Ok(Box::new(Content::HalfMerge(None))));
    let gone = stage.engine.look_at(Subject::HalfMerge(on("gone"))).await;
    assert_eq!(gone, Err("No folder of 'plain'.".into()));
    stage.engine.terminals().stop(session).expect("runs");
    stage.until_put_away(session).await;
}

#[tokio::test]
async fn no_merge_ends_beside_an_agent_in_a_terminal() {
    let (stage, merge) = with(OneMerge::default()).await;
    let session = stage.start().await;

    let answer = stage.engine.end_merge(&on(BRANCH), &MergeEnd::Undo).await;

    let why = answer.expect_err("an agent is there");
    let busy = "Another agent still works on the branch feat/PAY-155";
    assert!(why.starts_with(busy), "{why}");
    assert_eq!(merge.ended(), []);
    stage.engine.terminals().stop(session).expect("runs");
    stage.until_put_away(session).await;
    // The note comes a moment before the end.
    while stage.engine.end_merge(&on(BRANCH), &MergeEnd::Undo).await != Ok(done()) {
        tokio::task::yield_now().await;
    }
    assert_eq!(merge.ended(), [(on(BRANCH), MergeEnd::Undo)]);
}

#[tokio::test]
async fn no_merge_ends_beside_an_agent_that_works_by_itself() {
    let (mut stage, merge) = with(OneMerge::default()).await;
    stage.run().await;
    let outcome = stage.hand_over(BRANCH).await;
    assert!(matches!(outcome, ActionOutcome::Done(_)), "{outcome:?}");
    let forget = MergeEnd::Forget(None);

    let answer = stage.engine.end_merge(&on(BRANCH), &forget).await;

    let why = "An agent works by itself on the branch feat/PAY-155, so nothing was changed. \
               Finish or drop that work first.";
    assert_eq!(answer, Err(why.into()));
    assert_eq!(merge.ended(), []);
    let other = stage.engine.end_merge(&on("feat/PAY-156"), &forget).await;
    assert_eq!(other, Ok(done()), "it is of another branch");
    let work = stage.snapshot().works.clone().expect("loaded")[0].clone();
    let request = WorkRequest::Tell {
        work: work.id,
        seen: work.since,
        what: UserWish::Drop,
    };
    stage.engine.work(request).await;
    stage
        .until(|now| now.works.iter().flatten().all(|work| work.phase.is_over()))
        .await;
    let answer = stage.engine.end_merge(&on(BRANCH), &forget).await;
    assert_eq!(answer, Ok(done()));
    stage.stop().await;
}

#[tokio::test]
async fn no_agent_starts_while_a_merge_ends() {
    let (mut stage, merge) = with(OneMerge {
        is_slow: true,
        ..OneMerge::default()
    })
    .await;
    stage.run().await;
    let seen = stage.seen().await;
    let at = on(BRANCH);
    let meanwhile = async {
        merge.has_begun.notified().await;
        let answer = stage.begin_with(seen).await;
        let outcome = stage.hand_over(BRANCH).await;
        let second = stage.engine.end_merge(&at, &MergeEnd::Undo).await;
        // A window says so before it stops the engine.
        assert!(stage.snapshot().is_at_work);
        merge.go_on.notify_one();
        (answer, outcome, second)
    };

    let ending = stage.engine.end_merge(&at, &MergeEnd::Undo);
    let (ended, (answer, outcome, second)) = tokio::join!(ending, meanwhile);

    assert_eq!(ended, Ok(done()));
    let busy = "Something else that you have asked for is still under way on ";
    let AgentAnswer::Failed(why) = answer else {
        panic!("no agent may start: {answer:?}");
    };
    assert!(why.starts_with(busy), "{why}");
    let why = "the branch feat/PAY-155. Try again in a moment.";
    assert_eq!(second, Err(format!("{busy}{why}")));
    assert!(matches!(outcome, ActionOutcome::Failed(_)), "{outcome:?}");
    stage.stop().await;
}

#[tokio::test]
async fn the_demo_ends_no_merge() {
    let stage = Stage::without_agents().await;
    let why = "In the demo, this merge is only made up, so nothing was changed.";
    let looked = stage.engine.look_at(Subject::HalfMerge(on(BRANCH))).await;
    assert_eq!(looked, Ok(Box::new(Content::HalfMerge(None))));
    let ended = stage.engine.end_merge(&on(BRANCH), &MergeEnd::Undo).await;
    assert_eq!(ended, Err(why.into()));
}
