//! The story in which an agent writes the guide that a repo lacks.

use super::noticed::other_account;
use super::*;
use crate::domain::samples::status;

const NAMED: &str = "Write a short guide for agents in shop/web";

fn for_guide(repo: &str) -> StoryRequest {
    StoryRequest::ForGuide { repo: repo.into() }
}

impl Writer {
    async fn guide_of(&self, repo: &str) -> StoryPage {
        match self.ask(for_guide(repo)).await {
            StoryAnswer::Page(page) => *page,
            other => panic!("a page, not {other:?}"),
        }
    }
}

#[tokio::test(start_paused = true)]
async fn nothing_is_created_without_saving() {
    let w = writer().await;
    let usual = w.page(None).await;

    let page = w.guide_of("shop/web").await;

    assert_eq!(page.input.title, NAMED);
    assert!(page.input.text.contains("fewer than 60 lines"));
    assert!(
        !page.input.text.contains(&usual.input.text),
        "{}",
        page.input.text
    );
    assert_eq!(
        (page.input.project, page.input.kind, page.input.sprint),
        (usual.input.project, usual.input.kind, None)
    );
    assert_eq!(page.notes, [""; 0]);
    assert!(!page.is_kept);
    assert_eq!((w.count("create"), w.on_disk().len()), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn the_story_of_a_guide_is_created_as_the_user_sees_it() {
    let w = writer().await;
    let page = w.guide_of("shop/web").await;

    assert_eq!(w.send(&page).await, done("Created PAY-201."));

    assert_eq!(w.t.story("PAY-201").title, NAMED);
    assert_eq!(w.count("create"), 1);
}

/// Else two drafts would become two stories about the same.
#[tokio::test(start_paused = true)]
async fn a_draft_for_the_same_guide_opens_again() {
    let w = writer().await;
    let mut window = Window::of(&w.guide_of("shop/web").await);
    window.page.input.text = "Only the commands.".into();
    let kept = w.ask(window.keep()).await;
    window.hear(&kept);

    let again = w.guide_of("shop/web").await;
    let other = w.guide_of("shop/pay").await;

    assert_eq!(again.id, window.page.id);
    assert_eq!(again.input.text, "Only the commands.");
    assert_ne!(other.id, again.id);
    assert!(other.input.title.ends_with("shop/pay"));
}

/// Nobody has written in the first one, and another window can still show it.
#[tokio::test(start_paused = true)]
async fn a_form_that_nobody_wrote_in_is_no_draft() {
    let w = writer().await;
    let first = w.guide_of("shop/web").await;
    assert_ne!(w.guide_of("shop/web").await.id, first.id);
}

#[tokio::test(start_paused = true)]
async fn a_draft_of_another_account_stays_out_of_it() {
    let w = writer().await;
    let mut window = Window::of(&w.guide_of("shop/web").await);
    w.ask(window.keep()).await;
    w.t.engine.lock().new_stories.open[0].draft.account = Some(other_account());

    let page = w.guide_of("shop/web").await;

    assert_ne!(page.id, window.page.id);
}

/// The gap stays until the guide is in the main branch.
#[tokio::test(start_paused = true)]
async fn a_story_on_the_board_about_the_same_guide_is_named() {
    let w = writer().await;
    let page = w.guide_of("shop/web").await;
    assert_eq!(w.send(&page).await, done("Created PAY-201."));

    let again = w.guide_of("shop/web").await;
    let other = w.guide_of("shop/pay").await;

    assert_eq!(
        again.notes,
        ["PAY-201 on your board is about this guide too. You may not need another story."]
    );
    assert_eq!(other.notes, [""; 0]);

    w.t.engine.updates().send_modify(|board| {
        let mut stories = Arc::make_mut(board).stories.iter_mut();
        let story = stories.find(|story| story.title == NAMED);
        story.expect("the story").status = status("Done");
    });
    assert_eq!(
        w.guide_of("shop/web").await.notes,
        [""; 0],
        "a finished one"
    );
}

/// The text is no template that another one could replace.
#[tokio::test(start_paused = true)]
async fn another_work_type_leaves_the_text_of_the_guide() {
    let w = writer().await;
    let mut window = Window::of(&w.guide_of("shop/web").await);
    let request = StoryRequest::Kind {
        id: window.page.id,
        typing: window.typing(),
        input: window.page.input.clone(),
        kind: "Bug".into(),
    };

    let StoryAnswer::Page(page) = w.ask(request).await else {
        panic!("a page");
    };

    assert_eq!(page.input.kind, "Bug");
    assert_eq!(page.input.text, window.page.input.text);
}
