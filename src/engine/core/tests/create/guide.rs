//! The story in which an agent writes the guide that a repo lacks.

use super::noticed::other_account;
use super::*;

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
    // A project of Jira isn't called like a repo.
    assert_eq!(w.t.fake.form_projects(), [None, None]);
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

/// The settings name this template, and `story.md` says how each title starts.
async fn writer_with_template(template: &str) -> Writer {
    writer_with(|folder| {
        let head = "---\ntitle: \"[Web] \"\n---\nHow it is now.\n";
        std::fs::write(folder.join("story.md"), head).expect("write");
        let settings = format!(
            "[[repos]]\npath = \"{}\"\njira_projects = [\"PAY\"]\n\
             templates = {{ story = \"{template}\" }}\n",
            folder.display()
        );
        let file = folder.join("settings.toml");
        std::fs::write(&file, settings).expect("write");
        Some(file)
    })
    .await
}

/// The team wants it there, also in the title of this one.
#[tokio::test(start_paused = true)]
async fn the_start_of_the_title_comes_from_the_template_and_the_draft_is_found_with_it() {
    let w = writer_with_template("story.md").await;
    let page = w.guide_of("shop/web").await;
    assert_eq!(page.input.title, format!("[Web] {NAMED}"));
    assert!(!page.input.text.contains("How it is now"));
    assert_eq!(page.notes, [""; 0]);

    let mut window = Window::of(&page);
    window.page.input.title.push(' ');
    let kept = w.ask(window.keep()).await;
    window.hear(&kept);

    assert_eq!(w.guide_of("shop/web").await.id, window.page.id);
}

#[tokio::test(start_paused = true)]
async fn a_mistake_in_the_template_is_told() {
    let w = writer_with_template("gone.md").await;
    let page = w.guide_of("shop/web").await;
    assert_eq!(page.input.title, NAMED);
    let [note] = &page.notes[..] else {
        panic!("one note: {:?}", page.notes);
    };
    assert!(note.contains("gone.md"), "{note}");
}

/// Else another account could send it, or its own user would never find it.
#[tokio::test(start_paused = true)]
async fn a_draft_belongs_to_the_account_that_made_it() {
    let w = writer().await;
    let account = Some(other_account());
    w.t.engine.lock().whose.account.clone_from(&account);

    let answer =
        w.t.engine
            .new_story(account.clone(), for_guide("shop/web"))
            .await;

    assert!(matches!(answer, StoryAnswer::Page(_)), "{answer:?}");
    let state = w.t.engine.lock();
    let draft = &state.new_stories.open[0].draft;
    assert_eq!(draft.account, account);
    // For a work type that lacks one of them.
    assert!(!draft.names.is_empty());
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
