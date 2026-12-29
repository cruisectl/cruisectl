//! What was put aside, as a window sees it.

use super::*;
use crate::domain::put_aside::{AsideDeletion, AsideId, AsideList, AsideMark, OnlyAside, PutBack};
use crate::domain::{Content, Subject, samples};
use crate::engine::hosting::AsideFolders;
use crate::engine::works::Failure;

/// Has the list of the samples, with this branch.
struct FakeAside(&'static str);

fn sample() -> (AsideList, OnlyAside) {
    let (mut list, mut only) = (None, None);
    for content in samples::contents() {
        match content {
            Content::PutAside(found) => list = Some(found),
            Content::OnlyAside(found) => only = Some(*found),
            _ => {}
        }
    }
    (list.expect("a list"), only.expect("a look"))
}

#[async_trait]
impl AsideFolders for FakeAside {
    async fn put_aside(&self) -> Result<AsideList, Failure> {
        let mut list = sample().0;
        for entry in &mut list.entries {
            (entry.branch, entry.story) = (self.0.into(), None);
        }
        Ok(list)
    }

    async fn only_aside(&self, id: &AsideId) -> Result<OnlyAside, Failure> {
        match &*id.folder {
            "gone" => Err(Failure {
                // Anybody who can push a branch can choose such a name.
                why: "No repo in 'pl\u{202e}ain\u{85}x'. Look again.".into(),
                again: false,
            }),
            _ => Ok(sample().1),
        }
    }

    async fn branch_aside(&self, _: &AsideId) -> Result<String, Failure> {
        Ok(self.0.into())
    }

    async fn put_back(&self, _: &AsideId) -> Result<PutBack, Failure> {
        unreachable!("nobody asks for it here")
    }

    async fn delete_aside(
        &self,
        _: &AsideId,
        _: Option<&AsideMark>,
    ) -> Result<AsideDeletion, Failure> {
        unreachable!("nobody asks for it here")
    }
}

async fn stories_of(branch: &'static str) -> Vec<Option<String>> {
    let office = Box::pin(Office::closed(Plan::default())).await;
    let host = office.host().with_aside(Arc::new(FakeAside(branch)));
    office.t.engine.set_host(host);
    let content = office.t.engine.look_at(Subject::PutAside).await;
    let Content::PutAside(list) = *content.expect("a list") else {
        panic!("another answer");
    };
    let stories = list.entries.into_iter().map(|entry| entry.story);
    stories.map(|story| story.map(|key| key.0)).collect()
}

/// A name such as UTF-8 looks like a story too.
#[tokio::test(start_paused = true)]
async fn an_entry_has_the_story_that_its_branch_names() {
    let known = Some(STORY.to_string());
    assert_eq!(stories_of("fix/utf-8-pay-155-names").await, vec![known; 3]);
    assert_eq!(stories_of("fix/utf-8-names").await, [None, None, None]);
}

#[tokio::test(start_paused = true)]
async fn a_look_into_an_entry_says_what_only_that_has_or_why_nobody_knows() {
    let office = Office::closed(Plan::default()).await;
    let host = office.host().with_aside(Arc::new(FakeAside("main")));
    office.t.engine.set_host(host);
    let id = sample().0.entries[0].id.clone();

    let found = office
        .t
        .engine
        .look_at(Subject::OnlyAside(id.clone()))
        .await;
    let folder = "gone".into();
    let gone = Subject::OnlyAside(AsideId { folder, ..id });
    let gone = office.t.engine.look_at(gone).await;

    let only = Content::OnlyAside(Box::new(sample().1));
    assert_eq!(found, Ok(Box::new(only)));
    assert_eq!(gone, Err("No repo in 'plain x'. Look again.".into()));
}

#[tokio::test(start_paused = true)]
async fn an_engine_without_folders_has_put_nothing_aside() {
    let t = synced_engine().await;
    let content = t.engine.look_at(Subject::PutAside).await;
    assert_eq!(content, Err("The demo puts nothing aside.".into()));
}

#[tokio::test(start_paused = true)]
async fn an_engine_without_folders_puts_nothing_back() {
    let t = synced_engine().await;
    let id = sample().0.entries[0].id.clone();
    let nothing = "The demo puts nothing aside.";
    assert_eq!(t.engine.put_back(&id).await, Err(nothing.into()));
    let deleted = t.engine.delete_aside(&id, None).await;
    assert_eq!(deleted, Err(nothing.into()));
}
