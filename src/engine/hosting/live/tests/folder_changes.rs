//! What a work folder has changed, for works and for agents in terminals.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use uuid::Uuid;

use super::stage::*;
use crate::domain::folder_changes::{FolderChanges, FolderOwner};
use crate::domain::samples::folder_changes;
use crate::domain::work::WorkId;
use crate::domain::{Content, Subject};
use crate::engine::hosting::ChangedFolders;
use crate::engine::hosting::folders::FolderPlace;
use crate::engine::works::Failure;
use crate::protocol::ActionOutcome;

const BRANCH: &str = "feat/PAY-155";

/// Notes whose folder it was asked for.
struct OneAnswer {
    asked: Mutex<Vec<(String, FolderPlace)>>,
    answer: Result<Option<FolderChanges>, Failure>,
}

#[async_trait]
impl ChangedFolders for OneAnswer {
    async fn changes_in(
        &self,
        repo: &str,
        place: &FolderPlace,
    ) -> Result<Option<FolderChanges>, Failure> {
        let mut asked = self.asked.lock().expect("no panic");
        asked.push((repo.into(), place.clone()));
        self.answer.clone()
    }
}

impl OneAnswer {
    fn asked(&self) -> Vec<(String, FolderPlace)> {
        self.asked.lock().expect("no panic").clone()
    }
}

async fn with(answer: Result<Option<FolderChanges>, Failure>) -> (Stage, Arc<OneAnswer>) {
    let stage = Stage::without_agents().await;
    let folders = Arc::new(OneAnswer {
        asked: Mutex::default(),
        answer,
    });
    let host = stage.host().with_live(stage.live());
    stage.engine.set_host(host.with_changed(folders.clone()));
    (stage, folders)
}

async fn look(stage: &Stage, of: FolderOwner) -> Result<Content, String> {
    let look = stage.engine.look_at(Subject::FolderChanges(of)).await;
    look.map(|content| *content)
}

#[tokio::test]
async fn the_changes_of_an_agent_in_a_terminal_are_seen_while_it_works_and_afterwards() {
    let (stage, folders) = with(Ok(Some(folder_changes()))).await;
    let id = stage.start().await;
    let shown = Ok(Content::FolderChanges(Some(Box::new(folder_changes()))));

    assert_eq!(look(&stage, FolderOwner::Session(id)).await, shown);

    stage.engine.terminals().stop(id).expect("runs");
    stage.until_put_away(id).await;
    assert_eq!(look(&stage, FolderOwner::Session(id)).await, shown);
    let at = (
        REPO.to_string(),
        FolderPlace::Path(stage.fake.folder.clone()),
    );
    assert_eq!(folders.asked(), [at.clone(), at]);
}

#[tokio::test]
async fn the_changes_of_an_agent_that_works_by_itself_are_those_of_its_branch() {
    let (mut stage, folders) = with(Ok(None)).await;
    stage.run().await;
    let outcome = stage.hand_over(BRANCH).await;
    assert!(matches!(outcome, ActionOutcome::Done(_)), "{outcome:?}");
    let work = stage.snapshot().works.clone().expect("loaded")[0].id;

    let none = look(&stage, FolderOwner::Work(work)).await;

    assert_eq!(none, Ok(Content::FolderChanges(None)));
    let at = (REPO.to_string(), FolderPlace::Branch(BRANCH.into()));
    assert_eq!(folders.asked(), [at]);
    stage.stop().await;
}

#[tokio::test]
async fn a_folder_that_can_not_be_read_is_an_error_that_is_safe_to_show() {
    let (stage, _) = with(Err(failure("No access to 'pl\u{202e}ain'"))).await;
    let id = stage.start().await;

    let look = look(&stage, FolderOwner::Session(id)).await;

    assert_eq!(look, Err("No access to 'plain'.".into()));
    stage.engine.terminals().stop(id).expect("runs");
    stage.until_put_away(id).await;
}

#[tokio::test]
async fn nobody_looks_into_a_folder_that_belongs_to_no_agent() {
    let (stage, folders) = with(Ok(None)).await;
    let session = look(&stage, FolderOwner::Session(Uuid::nil())).await;
    let gone = "cruisectl doesn't know this session any more.";
    assert_eq!(session, Err(gone.into()));

    let work = look(&stage, FolderOwner::Work(WorkId(Uuid::nil()))).await;

    assert!(work.is_err(), "{work:?}");
    assert_eq!(folders.asked(), []);
}
