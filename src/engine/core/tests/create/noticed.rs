//! Stories that are made of what an agent noticed outside of its own.

use jiff::Timestamp;
use serde_json::json;

use super::*;
use crate::domain::noticed::{
    Claims, InCommit, Noticed, NoticedId, NoticedPutAway, Origin, StepNoticed,
};
use crate::store::{Store, StoreError, saved_works};

const REFUND: &str = "The refund rounds to whole francs";
const EXPORT: &str = "The export has no test";
const STORY: &str = "PAY-142";
const NOTICE: &str =
    "Once Jira has this story, it is linked to PAY-142, and the note goes from :noticed.";

fn id(step: u128) -> NoticedId {
    let step = Uuid::from_u128(step);
    NoticedId { step, nth: 0 }
}

fn origin(step: u128, story: &str) -> Origin {
    Origin {
        site: None,
        repo: "shop/pay".into(),
        story: key(story),
        step: Uuid::from_u128(step),
        at: Timestamp::from_second(1_000).expect("a time"),
    }
}

fn note(from: &Origin, what: &str) -> StepNoticed {
    let list = json!([{ "file": "src/refund.rs", "line": 12, "what": what }]);
    let claims = Claims::read(&list, str::to_owned);
    StepNoticed {
        noticed: claims.keep(from, |_| InCommit::Yes { lines: None }),
        gap: None,
    }
}

fn from_notes(steps: &[u128]) -> StoryRequest {
    StoryRequest::FromNoticed {
        noticed: steps.iter().copied().map(id).collect(),
    }
}

impl Writer {
    async fn book<T: Send + 'static>(
        &self,
        run: impl Fn(&mut Store) -> Result<T, StoreError> + Send + Sync + 'static,
    ) -> T {
        self.t.engine.book().call(run).await.expect("the database")
    }

    async fn noticed(&self) -> Vec<NoticedId> {
        let all = self.book(|store| store.noticed()).await.items;
        all.iter().map(Noticed::id).collect()
    }

    async fn note_down(&self, notes: Vec<StepNoticed>) {
        let saved = saved_works().remove(0);
        self.book(move |store| {
            let save = |step| store.save_work_with(&saved, &[], &[], None, step);
            notes.iter().try_for_each(save)
        })
        .await;
    }

    async fn story_from(&self, steps: &[u128]) -> StoryPage {
        match self.ask(from_notes(steps)).await {
            StoryAnswer::Page(page) => *page,
            other => panic!("a page, not {other:?}"),
        }
    }
}

/// Agents have noticed three things: 1 and 2 while they worked on the same story.
async fn noticing() -> Writer {
    let w = writer().await;
    w.note_down(vec![
        note(&origin(1, STORY), REFUND),
        note(&origin(2, STORY), EXPORT),
        note(&origin(3, "PAY-155"), REFUND),
    ])
    .await;
    w
}

#[tokio::test(start_paused = true)]
async fn a_note_fills_in_the_form_and_nothing_is_sent() {
    let w = noticing().await;
    let usual = w.page(None).await;

    let page = w.story_from(&[1]).await;

    assert_eq!(page.input.title, REFUND);
    let start = "An agent noticed this while it worked on PAY-142:\n\n- The refund";
    assert!(page.input.text.starts_with(start), "{}", page.input.text);
    let end = format!("\n\n{}", usual.input.text);
    assert!(page.input.text.ends_with(&end), "{}", page.input.text);
    assert_eq!(
        (page.input.kind, page.input.sprint),
        (usual.input.kind, None)
    );
    assert_eq!(page.notes, [NOTICE]);
    assert_eq!((w.count("create"), w.on_disk().len()), (0, 0));
    assert_eq!(w.noticed().await, [id(1), id(2), id(3)]);
}

#[tokio::test(start_paused = true)]
async fn once_jira_has_the_story_it_is_linked_and_the_note_is_gone() {
    let w = noticing().await;
    let page = w.story_from(&[1]).await;

    let answer = w.send(&page).await;

    assert_eq!(answer, done("Created PAY-201 and linked it to PAY-142."));
    assert_eq!(w.count("relate"), 1);
    assert_eq!(w.noticed().await, [id(2), id(3)]);
}

#[tokio::test(start_paused = true)]
async fn a_group_becomes_one_story_that_is_linked_to_each_of_theirs() {
    let w = noticing().await;
    let page = w.story_from(&[1, 2, 3]).await;
    let notice = "Once Jira has this story, it is linked to PAY-142 and PAY-155, and the notes go \
        from :noticed.";
    assert_eq!(page.notes, [notice]);

    let answer = w.send(&page).await;

    let text = "Created PAY-201 and linked it to PAY-142 and PAY-155.";
    assert_eq!(answer, done(text));
    let calls = w.t.fake.calls().into_iter();
    let linked: Vec<_> = calls
        .filter_map(|call| Some(call.strip_prefix("relate ")?.split_once(": ")?.1.to_owned()))
        .collect();
    assert_eq!(linked, [STORY, "PAY-155"]);
    assert_eq!(w.noticed().await, []);
}

/// Jira would show only one of the two links.
#[tokio::test(start_paused = true)]
async fn a_link_that_fails_is_told_and_the_story_stays() {
    let w = noticing().await;
    let page = w.story_from(&[1]).await;
    let why = "Issue linking is currently disabled.";
    w.t.fake.on_relate(failing(PortError::Refused(why.into())));

    let answer = w.send(&page).await;

    let text = "PAY-201 was created, but not all of it. It isn't linked to PAY-142: Issue linking \
                is currently disabled.";
    assert_eq!(answer, StoryAnswer::Failed(text.into()));
    assert_eq!((w.count("relate"), w.count("create")), (1, 1));
    assert_eq!(w.noticed().await, [id(2), id(3)]);
}

#[tokio::test(start_paused = true)]
async fn a_note_that_can_not_be_put_away_is_told() {
    let w = noticing().await;
    let page = w.story_from(&[1]).await;
    let refuse = "CREATE TRIGGER refuse BEFORE DELETE ON noticed
        BEGIN SELECT RAISE(ABORT, 'refused'); END";
    let database = rusqlite::Connection::open(database(&w.t.dir)).expect("open");
    database.execute_batch(refuse).expect("a trigger");

    let answer = w.send(&page).await;

    let StoryAnswer::Failed(text) = &answer else {
        panic!("something is left, not {answer:?}")
    };
    let start = "PAY-201 was created, but not all of it. Its note is still in :noticed: ";
    assert!(text.starts_with(start), "{text}");
    assert_eq!(w.on_disk(), []);
}

/// Another window was faster.
#[tokio::test(start_paused = true)]
async fn notes_that_are_gone_are_no_story() {
    let w = noticing().await;
    w.book(|store| {
        store.put_noticed_away(&NoticedPutAway {
            noticed: vec![id(1)],
            gaps: Vec::new(),
        })
    })
    .await;

    let answer = w.ask(from_notes(&[1])).await;

    let text = "This note isn't in :noticed any more. It was put away, or it is a story now.";
    assert_eq!(answer, StoryAnswer::Failed(text.into()));
    let page = w.story_from(&[1, 2]).await;
    assert_eq!(page.input.title, EXPORT);
}

/// Jira doesn't mind how a site is written, and the settings have it as the user typed it.
#[tokio::test(start_paused = true)]
async fn a_note_of_this_jira_becomes_a_story_however_the_site_is_written() {
    let w = writer().await;
    let from = Origin {
        site: Some("pay.atlassian.net".into()),
        ..origin(1, STORY)
    };
    w.note_down(vec![note(&from, REFUND)]).await;
    let account = Some(JiraAccount {
        site: "Pay.Atlassian.net".into(),
        email: "alex@example.com".into(),
        board: crate::domain::BoardId::Jira(1),
    });
    w.t.engine.lock().whose.account.clone_from(&account);

    let answer = w.t.engine.new_story(account, from_notes(&[1])).await;

    assert!(matches!(answer, StoryAnswer::Page(_)), "{answer:?}");
}

/// Their keys would name other stories here.
#[tokio::test(start_paused = true)]
async fn a_note_of_another_jira_is_no_story_here() {
    let w = writer().await;
    let from = Origin {
        site: Some("other.atlassian.net".into()),
        ..origin(1, STORY)
    };
    w.note_down(vec![note(&from, REFUND)]).await;

    let answer = w.ask(from_notes(&[1])).await;

    let text = "The agent noticed this while it worked on a story of other.atlassian.net, and you \
                aren't logged in there now. Log in there first, or write the story with :new on \
                another screen.";
    assert_eq!(answer, StoryAnswer::Failed(text.into()));
}

/// Else nobody would link it any more.
#[tokio::test(start_paused = true)]
async fn a_draft_still_knows_its_note_after_a_restart() {
    let w = noticing().await;
    let page = w.story_from(&[1]).await;
    w.ask(keep(&page)).await;
    let w = w.restarted().await;

    let page = Window::open(&w, page.id).await.page;
    assert_eq!(page.notes, [NOTICE]);
    let answer = w.send(&page).await;

    assert_eq!(answer, done("Created PAY-201 and linked it to PAY-142."));
    assert_eq!(w.noticed().await, [id(2), id(3)]);
}

#[tokio::test(start_paused = true)]
async fn a_story_that_is_found_later_is_linked_too() {
    let w = noticing().await;
    let page = w.story_from(&[1]).await;
    w.t.fake.on_create(lost(1));

    w.send(&page).await;
    wait_ms(3_000).await;

    assert_eq!(w.stages(), []);
    assert_eq!((w.count("create"), w.count("relate")), (1, 1));
    assert_eq!(w.noticed().await, [id(2), id(3)]);
}

/// Else two drafts would become two stories about the same.
#[tokio::test(start_paused = true)]
async fn a_note_with_a_draft_opens_that_one() {
    let w = noticing().await;
    let mut page = w.story_from(&[1]).await;
    page.input.title = "Round refunds to the cent".into();
    w.ask(keep(&page)).await;

    let again = w.story_from(&[1]).await;
    let of_group = w.story_from(&[1, 3]).await;
    let other = w.story_from(&[2]).await;

    let title = "Round refunds to the cent";
    assert_eq!((again.id, &*again.input.title), (page.id, title));
    assert_eq!(of_group.id, page.id);
    assert_ne!(other.id, page.id);
}

#[tokio::test(start_paused = true)]
async fn another_work_type_keeps_what_the_agent_noticed() {
    let w = noticing().await;
    let page = w.story_from(&[1]).await;
    let kind = |page: &StoryPage| StoryRequest::Kind {
        id: page.id,
        typing: typing(page),
        input: page.input.clone(),
        kind: "Bug".into(),
    };
    let usual = w.page(None).await;
    let StoryAnswer::Page(bug) = w.ask(kind(&usual)).await else {
        panic!("a page")
    };

    let StoryAnswer::Page(ours) = w.ask(kind(&page)).await else {
        panic!("a page")
    };

    assert_ne!(bug.input.text, usual.input.text);
    let (words, _) = page
        .input
        .text
        .split_once(&usual.input.text)
        .expect("the template");
    assert_eq!(ours.input.text, format!("{words}{}", bug.input.text));
    assert_eq!(ours.notes, [NOTICE]);
}

/// The user typed it, and a template can be the end of it by accident.
#[tokio::test(start_paused = true)]
async fn another_work_type_leaves_a_text_that_no_agent_noticed_alone() {
    let w = noticing().await;
    let page = w.page(None).await;
    let input = StoryInput {
        text: format!("Mine.\n\n{}", page.input.text),
        ..page.input.clone()
    };
    let request = StoryRequest::Kind {
        id: page.id,
        typing: typing(&page),
        input: input.clone(),
        kind: "Bug".into(),
    };

    let StoryAnswer::Page(bug) = w.ask(request).await else {
        panic!("a page")
    };

    assert_eq!((&*bug.input.kind, bug.input.text), ("Bug", input.text));
}

/// Another account can't open it, and begins its own.
#[tokio::test(start_paused = true)]
async fn a_draft_of_another_account_is_not_opened_for_a_note() {
    let w = noticing().await;
    let page = w.story_from(&[1]).await;
    w.ask(keep(&page)).await;
    w.t.engine.lock().new_stories.open[0].draft.account = Some(JiraAccount {
        site: "other.atlassian.net".into(),
        email: "alex@example.com".into(),
        board: crate::domain::BoardId::Jira(1),
    });

    assert_ne!(w.story_from(&[1]).await.id, page.id);
}

/// The list on the screen can be old.
#[tokio::test(start_paused = true)]
async fn a_draft_opens_even_if_its_note_was_put_away() {
    let w = noticing().await;
    let page = w.story_from(&[1]).await;
    w.ask(keep(&page)).await;
    w.book(|store| {
        store.put_noticed_away(&NoticedPutAway {
            noticed: vec![id(1)],
            gaps: Vec::new(),
        })
    })
    .await;

    assert_eq!(w.story_from(&[1]).await.id, page.id);
}

#[tokio::test(start_paused = true)]
async fn two_windows_at_once_write_one_story_of_a_note() {
    let w = noticing().await;

    let (one, other) = tokio::join!(w.story_from(&[1]), w.story_from(&[1]));

    assert_eq!(one.id, other.id);
}

#[tokio::test(start_paused = true)]
async fn notes_that_do_not_fit_are_counted_and_stay() {
    let w = writer().await;
    let all: Vec<_> = (1..=12).collect();
    let notes = all.iter().map(|step| note(&origin(*step, STORY), REFUND));
    w.note_down(notes.collect()).await;

    let page = w.story_from(&all).await;

    let said = "2 more notes don't fit into this story, so they stay in :noticed.";
    assert_eq!(page.notes[0], said);
    w.send(&page).await;
    assert_eq!(w.noticed().await, [id(11), id(12)]);
}
