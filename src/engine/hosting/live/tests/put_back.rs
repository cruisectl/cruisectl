//! Putting something back or deleting it, beside agents that may work on the same branch.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use tokio::sync::Notify;

use super::stage::*;
use crate::domain::AgentAnswer;
use crate::domain::put_aside::{
    AsideDeletion, AsideId, AsideKind, AsideList, AsideMark, OnlyAside, PutBack,
};
use crate::domain::work::{UserWish, WorkRequest};
use crate::engine::hosting::AsideFolders;
use crate::engine::works::Failure;
use crate::protocol::ActionOutcome;

const BRANCH: &str = "feat/PAY-155";

/// Has one thing, of the branch above.
#[derive(Default)]
struct OneAside {
    put_back: Mutex<Vec<AsideId>>,
    /// With what the user agreed to.
    deleted: Mutex<Vec<(AsideId, Option<AsideMark>)>>,
    /// Waits for `go_on` while it puts it back.
    is_slow: bool,
    has_begun: Notify,
    go_on: Notify,
}

#[async_trait]
impl AsideFolders for OneAside {
    async fn put_aside(&self) -> Result<AsideList, Failure> {
        Ok(AsideList::default())
    }

    async fn only_aside(&self, _: &AsideId) -> Result<OnlyAside, Failure> {
        Err(failure("Nobody asks for it here"))
    }

    async fn branch_aside(&self, id: &AsideId) -> Result<String, Failure> {
        match &*id.folder {
            "gone" => Err(failure("It isn't there any more")),
            "other" => Ok("feat/PAY-156".into()),
            _ => Ok(BRANCH.into()),
        }
    }

    async fn put_back(&self, id: &AsideId) -> Result<PutBack, Failure> {
        self.has_begun.notify_one();
        if self.is_slow {
            self.go_on.notified().await;
        }
        self.put_back.lock().expect("no panic").push(id.clone());
        Ok(back())
    }

    async fn delete_aside(
        &self,
        id: &AsideId,
        agreed: Option<&AsideMark>,
    ) -> Result<AsideDeletion, Failure> {
        self.has_begun.notify_one();
        if self.is_slow {
            self.go_on.notified().await;
        }
        let mut deleted = self.deleted.lock().expect("no panic");
        deleted.push((id.clone(), agreed.cloned()));
        Ok(AsideDeletion::Deleted { rest: None })
    }
}

fn back() -> PutBack {
    PutBack::WorkFolder("/works/billing".into())
}

fn id(folder: &str) -> AsideId {
    AsideId {
        // As GitHub takes it too.
        repo: REPO.to_uppercase(),
        kind: AsideKind::WorkFolder,
        folder: folder.into(),
    }
}

async fn with(aside: OneAside) -> (Stage, Arc<OneAside>) {
    let stage = Stage::without_agents().await;
    let aside = Arc::new(aside);
    let host = stage.host().with_live(stage.live());
    stage.engine.set_host(host.with_aside(aside.clone()));
    (stage, aside)
}

impl OneAside {
    fn was_put_back(&self) -> Vec<AsideId> {
        self.put_back.lock().expect("no panic").clone()
    }

    fn was_deleted(&self) -> Vec<(AsideId, Option<AsideMark>)> {
        self.deleted.lock().expect("no panic").clone()
    }
}

#[tokio::test]
async fn something_is_put_back_or_deleted_if_nobody_works_on_its_branch() {
    let (mut stage, aside) = with(OneAside::default()).await;
    assert_eq!(stage.engine.put_back(&id("one")).await, Ok(back()));
    stage.run().await;
    assert_eq!(stage.engine.put_back(&id("two")).await, Ok(back()));

    assert_eq!(aside.was_put_back(), [id("one"), id("two")]);
    let gone = stage.engine.put_back(&id("gone")).await;
    assert_eq!(gone, Err("It isn't there any more.".into()));
    let mark = AsideMark("all of it".into());
    let deleted = stage.engine.delete_aside(&id("one"), Some(&mark)).await;
    assert_eq!(deleted, Ok(AsideDeletion::Deleted { rest: None }));
    assert_eq!(aside.was_deleted(), [(id("one"), Some(mark))]);
    stage.stop().await;
}

/// The agent would find other commits or files from one moment to the next.
#[tokio::test]
async fn nothing_is_put_back_beside_an_agent_in_a_terminal() {
    let (stage, aside) = with(OneAside::default()).await;
    let session = stage.start().await;

    let answer = stage.engine.put_back(&id("one")).await;

    let why = answer.expect_err("an agent is there");
    let busy = "Another agent still works on the branch feat/PAY-155";
    assert!(why.starts_with(busy), "{why}");
    let deleted = stage.engine.delete_aside(&id("one"), None).await;
    assert_eq!(deleted, Err(why));
    assert_eq!(
        (aside.was_put_back(), aside.was_deleted()),
        (vec![], vec![])
    );
    stage.engine.terminals().stop(session).expect("runs");
    stage.until_put_away(session).await;
    // The note comes a moment before the end.
    while stage.engine.put_back(&id("one")).await != Ok(back()) {
        tokio::task::yield_now().await;
    }
}

#[tokio::test]
async fn nothing_is_put_back_beside_an_agent_that_works_by_itself() {
    let (mut stage, aside) = with(OneAside::default()).await;
    stage.run().await;
    let outcome = stage.hand_over(BRANCH).await;
    assert!(matches!(outcome, ActionOutcome::Done(_)), "{outcome:?}");

    let answer = stage.engine.put_back(&id("one")).await;

    let why = "An agent works by itself on the branch feat/PAY-155, so nothing was changed. \
               Finish or drop that work first.";
    assert_eq!(answer, Err(why.into()));
    let deleted = stage.engine.delete_aside(&id("one"), None).await;
    assert_eq!(deleted, Err(why.into()));
    assert_eq!(
        (aside.was_put_back(), aside.was_deleted()),
        (vec![], vec![])
    );
    let other = stage.engine.put_back(&id("other")).await;
    assert_eq!(other, Ok(back()), "it is of another branch");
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
    assert_eq!(stage.engine.put_back(&id("one")).await, Ok(back()));
    stage.stop().await;
}

#[tokio::test]
async fn nothing_is_put_back_while_nobody_knows_who_works_there() {
    let (stage, aside) = with(OneAside::default()).await;
    let database = rusqlite::Connection::open(stage.dir.path().join("data.db"));
    let database = database.expect("a database");
    let rename = "ALTER TABLE works RENAME TO away";
    database.execute_batch(rename).expect("rename");

    let answer = stage.engine.put_back(&id("one")).await;

    let why = "The database can't be read, so nobody knows whether an agent works on that branch. \
               Nothing was changed. Try again in a moment.";
    assert_eq!(answer, Err(why.into()));
    let deleted = stage.engine.delete_aside(&id("one"), None).await;
    assert_eq!(deleted, Err(why.into()));
    assert_eq!(
        (aside.was_put_back(), aside.was_deleted()),
        (vec![], vec![])
    );
}

#[tokio::test]
async fn no_agent_starts_while_something_is_put_back() {
    let (mut stage, aside) = with(OneAside {
        is_slow: true,
        ..OneAside::default()
    })
    .await;
    stage.run().await;
    let seen = stage.seen().await;
    let one = id("one");
    let meanwhile = async {
        aside.has_begun.notified().await;
        let answer = stage.begin_with(seen).await;
        let outcome = stage.hand_over(BRANCH).await;
        let second = stage.engine.put_back(&id("two")).await;
        // A window says so before it stops the engine.
        assert!(stage.snapshot().is_at_work);
        aside.go_on.notify_one();
        (answer, outcome, second)
    };

    let (first, (answer, outcome, second)) = tokio::join!(stage.engine.put_back(&one), meanwhile);

    assert_eq!(first, Ok(back()));
    assert!(matches!(answer, AgentAnswer::Failed(_)), "{answer:?}");
    assert!(matches!(outcome, ActionOutcome::Failed(_)), "{outcome:?}");
    assert!(second.is_err(), "{second:?}");
    assert_eq!(aside.was_put_back(), [one]);
    stage.stop().await;
}

#[tokio::test]
async fn nothing_is_put_back_while_it_is_deleted() {
    let (mut stage, aside) = with(OneAside {
        is_slow: true,
        ..OneAside::default()
    })
    .await;
    stage.run().await;
    let one = id("one");
    let meanwhile = async {
        aside.has_begun.notified().await;
        let second = stage.engine.put_back(&one).await;
        assert!(stage.snapshot().is_at_work);
        aside.go_on.notify_one();
        second
    };

    let deleting = stage.engine.delete_aside(&one, None);
    let (first, second) = tokio::join!(deleting, meanwhile);

    assert_eq!(first, Ok(AsideDeletion::Deleted { rest: None }));
    assert!(second.is_err(), "{second:?}");
    assert_eq!(aside.was_put_back(), []);
    stage.stop().await;
}
