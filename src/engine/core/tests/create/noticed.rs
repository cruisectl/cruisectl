//! Stories that are made of what an agent noticed outside of its own.

use jiff::Timestamp;
use serde_json::json;
use tokio::task::JoinHandle;

use super::protections::ask_with_slow_disk;
use super::*;
use crate::domain::noticed::{
    Claims, InCommit, Noticed, NoticedId, NoticedPutAway, Origin, StepNoticed,
};
use crate::ports::{LoginProblem, Moving, SprintMove};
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

    async fn put_away(&self, step: u128) {
        let away = NoticedPutAway {
            noticed: vec![id(step)],
            gaps: Vec::new(),
        };
        self.book(move |store| store.put_noticed_away(&away)).await;
    }

    /// Creates the story, and nothing waits for it.
    fn sending(&self, page: &StoryPage) -> JoinHandle<StoryAnswer> {
        let (engine, request) = (self.t.engine.clone(), send(page));
        tokio::spawn(async move { engine.new_story(None, request).await })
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

const LATER: &str = "PAY-201 was created, but not all of it. It isn't linked to PAY-142 yet. \
    cruisectl does that once it can.";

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
    w.put_away(1).await;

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

/// It belongs to no Jira, so its note becomes a story in the one that the user has open.
#[tokio::test(start_paused = true)]
async fn a_note_of_a_work_without_a_story_is_linked_to_nothing() {
    let w = writer().await;
    w.note_down(vec![note(&origin(1, "tidy:3f2a9c0b"), REFUND)])
        .await;
    let account = Some(JiraAccount {
        site: "pay.atlassian.net".into(),
        email: "alex@example.com".into(),
        board: crate::domain::BoardId::Jira(1),
    });
    w.t.engine.lock().whose.account.clone_from(&account);

    let answer =
        w.t.engine
            .new_story(account.clone(), from_notes(&[1]))
            .await;

    let StoryAnswer::Page(page) = answer else {
        panic!("a page, not {answer:?}")
    };
    assert!(!page.input.text.contains("tidy"), "{}", page.input.text);
    let notice = "Once Jira has this story, the note goes from :noticed.";
    assert_eq!(page.notes, [notice]);

    let answer = w.t.engine.new_story(account, send(&page)).await;

    assert_eq!(answer, done("Created PAY-201."));
    assert_eq!((w.count("create"), w.count("relate")), (1, 0));
    assert_eq!(w.noticed().await, []);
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
    w.t.engine.lock().new_stories.open[0].draft.account = Some(other_account());

    assert_ne!(w.story_from(&[1]).await.id, page.id);
}

/// The list on the screen can be old.
#[tokio::test(start_paused = true)]
async fn a_draft_opens_even_if_its_note_was_put_away() {
    let w = noticing().await;
    let page = w.story_from(&[1]).await;
    w.ask(keep(&page)).await;
    w.put_away(1).await;

    let again = w.story_from(&[1]).await;
    assert_eq!((again.id, again.notes.len()), (page.id, 1));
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

/// `Esc` would throw a form away that nobody has written in.
#[tokio::test(start_paused = true)]
async fn the_form_says_whether_it_is_a_draft_that_the_user_wrote() {
    let w = noticing().await;
    let page = w.story_from(&[1]).await;
    assert!(!page.is_kept);

    w.ask(keep(&page)).await;

    let page = w.story_from(&[1]).await;
    assert!(page.is_kept);
    let bug = StoryRequest::Kind {
        id: page.id,
        typing: typing(&page),
        input: page.input.clone(),
        kind: "Bug".into(),
    };
    let StoryAnswer::Page(bug) = w.ask(bug).await else {
        panic!("a page")
    };
    assert!(bug.is_kept);
}

/// The user closed it while Jira was asked, and nothing of it was kept.
#[tokio::test(start_paused = true)]
async fn a_form_that_nobody_wrote_in_does_not_decide_what_the_next_one_has() {
    let w = noticing().await;
    let first = w.story_from(&[1]).await;

    let page = w.story_from(&[1, 2, 3]).await;

    assert_ne!(page.id, first.id);
    assert!(page.input.text.contains(EXPORT), "{}", page.input.text);
    // Two windows may show the same row.
    assert_eq!(w.story_from(&[1, 2, 3]).await.id, page.id);
}

#[tokio::test(start_paused = true)]
async fn a_note_that_was_put_away_does_not_come_back() {
    let w = noticing().await;
    w.story_from(&[1, 2]).await;
    w.put_away(1).await;

    for row in [&[2][..], &[1, 2]] {
        let page = w.story_from(row).await;
        assert_eq!(page.input.title, EXPORT);
        assert!(!page.input.text.contains(REFUND), "{}", page.input.text);
    }
}

/// Else the user believes that all of the row is in it.
#[tokio::test(start_paused = true)]
async fn a_draft_says_how_many_notes_of_the_row_it_lacks() {
    let w = noticing().await;
    let page = w.story_from(&[1]).await;
    w.ask(keep(&page)).await;

    let two = w.story_from(&[1, 2]).await;
    let three = w.story_from(&[1, 2, 3]).await;

    let one = "1 more note of this row isn't in this draft, so it stays in :noticed.";
    assert_eq!(two.notes, [NOTICE, one]);
    let more = "2 more notes of this row aren't in this draft, so they stay in :noticed.";
    assert_eq!(three.notes, [NOTICE, more]);
    // It doesn't stay, so nobody has to hear of it.
    w.put_away(2).await;
    assert_eq!(w.story_from(&[1, 2]).await.notes, [NOTICE]);
}

/// Else the next start would have nothing left to link.
#[tokio::test(start_paused = true)]
async fn an_engine_that_stops_while_it_links_goes_on_at_the_next_start() {
    let w = noticing().await;
    let page = w.story_from(&[1]).await;
    w.t.fake.on_relate(fake::after(20));
    let sent = w.sending(&page);
    wait_ms(5_000).await;
    assert_eq!((w.count("create"), w.count("relate")), (1, 1));

    w.t.engine.give_up_running();

    assert_eq!(
        sent.await.expect("an answer"),
        StoryAnswer::Failed(LATER.into())
    );
    assert_eq!(w.on_disk().len(), 1);
    assert_eq!(w.noticed().await, [id(1), id(2), id(3)]);
    w.t.fake.on_relate(fake::after(0));
    let w = w.restarted().await;
    wait_ms(3_000).await;
    assert_eq!((w.count("create"), w.count("relate")), (1, 2));
    assert_eq!(w.noticed().await, [id(2), id(3)]);
    assert_eq!(w.on_disk(), []);
}

/// The login is refused, or there is no way to Jira.
#[tokio::test(start_paused = true)]
async fn a_story_is_linked_once_jira_answers_again() {
    let login = PortError::Login {
        problem: LoginProblem::Rejected,
        text: "Log in again.".into(),
    };
    let logged_out = PortError::NotConnected {
        service: "Jira",
        next: String::new(),
    };
    for why in [PortError::Offline, login, logged_out] {
        let w = noticing().await;
        let page = w.story_from(&[1]).await;
        w.t.fake.on_relate(failing(why));

        let answer = w.send(&page).await;

        assert_eq!(answer, StoryAnswer::Failed(LATER.into()));
        assert_eq!((w.on_disk().len(), w.noticed().await.len()), (1, 3));
        w.t.fake.on_relate(fake::after(0));
        wait_ms(1).await;
        w.t.sync_by_hand().await;
        wait_ms(3_000).await;
        assert_eq!((w.count("create"), w.count("relate")), (1, 2));
        assert_eq!(w.noticed().await, [id(2), id(3)]);
        assert_eq!((w.on_disk(), w.t.now().problems.clone()), (vec![], vec![]));
    }
}

/// Somebody takes the new story out of its sprint.
async fn take_out(w: &Writer) {
    let stories = w.t.fake.stories().await;
    let story = stories.into_iter().find(|one| one.key == key("PAY-201"));
    let story = story.expect("made");
    assert_eq!(story.sprint, Some(43));
    let out = SprintMove {
        stories: vec![Moving {
            id: story.id,
            key: story.key,
            expected: Some(43),
        }],
        to: None,
    };
    let moved = w.t.fake.world.jira.set_sprint(&out).await;
    assert_eq!(moved.expect("moved"), []);
}

/// All but the link was done and told, perhaps hours ago.
#[tokio::test(start_paused = true)]
async fn what_somebody_changed_while_the_link_waited_stays() {
    for is_restarted in [false, true] {
        let w = noticing().await;
        let mut page = w.story_from(&[1]).await;
        page.input.sprint = Some(43);
        page.input.estimate = Some(5.0);
        w.t.fake
            .on_estimate(failing(PortError::Refused("No.".into())));
        w.t.fake.on_relate(failing(PortError::Offline));
        w.send(&page).await;
        assert_eq!(w.count("estimate"), 1);

        take_out(&w).await;
        w.t.fake.on_relate(fake::after(0));
        let w = if is_restarted { w.restarted().await } else { w };
        w.t.sync_by_hand().await;
        wait_ms(3_000).await;

        assert_eq!((w.count("relate"), w.on_disk()), (2, vec![]));
        assert_eq!((w.count("sprint"), w.count("estimate")), (1, 1));
        assert_eq!(w.t.story("PAY-201").sprint, None);
    }
}

#[tokio::test(start_paused = true)]
async fn what_somebody_changed_stays_with_a_slow_disk_too() {
    let w = noticing().await;
    let mut page = w.story_from(&[1]).await;
    page.input.sprint = Some(43);
    w.t.fake.on_relate(failing(PortError::Offline));

    let answer = ask_with_slow_disk(&w, 3, send(&page)).await;

    assert_eq!(answer, StoryAnswer::Failed(LATER.into()));
    take_out(&w).await;
    w.t.fake.on_relate(fake::after(0));
    w.t.sync_by_hand().await;
    wait_ms(3_000).await;
    assert_eq!((w.count("relate"), w.on_disk()), (2, vec![]));
    assert_eq!(w.t.story("PAY-201").sprint, None);
}

/// No window waited for the first answer, and nothing tries the estimate again.
#[tokio::test(start_paused = true)]
async fn what_jira_refused_while_the_link_waited_is_told_at_the_end() {
    for is_restarted in [false, true] {
        let w = noticing().await;
        let mut page = w.story_from(&[1]).await;
        page.input.estimate = Some(5.0);
        w.t.fake.on_create(lost(1));
        w.t.fake
            .on_estimate(failing(PortError::Refused("No.".into())));
        w.t.fake.on_relate(failing(PortError::Offline));
        w.send(&page).await;
        wait_ms(10_000).await;
        assert_eq!((w.count("estimate"), w.count("relate")), (1, 1));

        w.t.fake.on_relate(fake::after(0));
        let w = if is_restarted { w.restarted().await } else { w };
        w.t.sync_by_hand().await;
        wait_ms(3_000).await;

        let text = "PAY-201 was created, but not all of it. The estimate wasn't saved: No.";
        assert_eq!(w.t.now().problems, [text]);
        let log = &w.t.now().log[0];
        assert_eq!(log.result, "created, but not all of it");
        assert_eq!((w.count("estimate"), w.on_disk()), (1, vec![]));
    }
}

/// Somebody deleted the first one while its link waited.
#[tokio::test(start_paused = true)]
async fn a_story_that_is_created_again_gets_all_of_it() {
    let w = noticing().await;
    let mut page = w.story_from(&[1]).await;
    page.input.sprint = Some(43);
    w.t.fake.on_relate(failing(PortError::Offline));
    w.send(&page).await;
    w.t.fake.hide_new(true);
    w.ahead.store(125, Ordering::Relaxed);
    w.t.sync_by_hand().await;
    wait_ms(3_000).await;
    assert_eq!(w.stages(), [UnsavedStage::NotFound]);
    w.t.fake.on_relate(fake::after(0));

    let answer = w.ask(anyway(&page)).await;

    assert_eq!(answer, done("Created PAY-202 and linked it to PAY-142."));
    assert_eq!(w.count("sprint PAY-202: Some(43)"), 1);
}

/// It would be another Jira, or somebody else there.
#[tokio::test(start_paused = true)]
async fn another_account_meanwhile_leaves_the_draft_and_its_notes() {
    let w = noticing().await;
    let page = w.story_from(&[1]).await;
    w.t.fake.on_relate(fake::Reply {
        delay: Duration::from_secs(20),
        ..failing(PortError::NoAnswer("Lost.".into()))
    });
    let sent = w.sending(&page);
    wait_ms(5_000).await;

    w.t.engine.lock().whose.account = Some(other_account());

    assert_eq!(
        sent.await.expect("an answer"),
        StoryAnswer::Failed(LATER.into())
    );
    assert_eq!((w.on_disk().len(), w.noticed().await.len()), (1, 3));
}

/// The draft goes last, or the next start would know neither the link nor the note.
#[tokio::test(start_paused = true)]
async fn a_crash_while_it_links_loses_neither_the_link_nor_the_note() {
    let w = noticing().await;
    let page = w.story_from(&[1]).await;
    w.t.fake.on_relate(fake::after(20));
    let sent = w.sending(&page);
    wait_ms(5_000).await;
    assert_eq!((w.count("create"), w.count("relate")), (1, 1));

    sent.abort();
    let _ = sent.await;

    assert_eq!(w.on_disk().len(), 1);
    w.t.fake.on_relate(fake::after(0));
    let w = w.restarted().await;
    wait_ms(3_000).await;
    assert_eq!((w.count("create"), w.count("relate")), (1, 2));
    assert_eq!(w.noticed().await, [id(2), id(3)]);
    assert_eq!(w.on_disk(), []);
}

/// Jira keeps the same link only once, so to send it again does no harm.
#[tokio::test(start_paused = true)]
async fn a_link_without_an_answer_is_sent_once_more() {
    let w = noticing().await;
    let page = w.story_from(&[1]).await;
    let lost = PortError::NoAnswer("Jira didn't answer in time.".into());
    w.t.fake.on_relate(failing(lost));

    let answer = w.send(&page).await;

    let text = "PAY-201 was created, but not all of it. It's unclear whether it is linked to \
                PAY-142: Jira didn't answer in time.";
    assert_eq!(answer, StoryAnswer::Failed(text.into()));
    assert_eq!(w.count("relate"), 2);
}

#[tokio::test(start_paused = true)]
async fn a_link_that_works_the_second_time_is_no_news() {
    let w = noticing().await;
    let page = w.story_from(&[1]).await;
    w.t.fake.on_relate(fake::Reply {
        delay: Duration::from_secs(5),
        ..failing(PortError::NoAnswer("Jira didn't answer in time.".into()))
    });
    let sent = w.sending(&page);
    wait_ms(3_000).await;
    assert_eq!(w.count("relate"), 1);

    w.t.fake.on_relate(fake::after(0));

    let answer = sent.await.expect("an answer");
    assert_eq!(answer, done("Created PAY-201 and linked it to PAY-142."));
}

/// The first one may have arrived, whatever Jira says to the second one.
#[tokio::test(start_paused = true)]
async fn a_no_to_the_second_try_does_not_say_what_became_of_the_first() {
    let w = noticing().await;
    let page = w.story_from(&[1]).await;
    w.t.fake.on_relate(fake::Reply {
        delay: Duration::from_secs(5),
        ..failing(PortError::NoAnswer("Jira didn't answer in time.".into()))
    });
    let sent = w.sending(&page);
    wait_ms(3_000).await;
    w.t.fake
        .on_relate(failing(PortError::Refused("No.".into())));

    let answer = sent.await.expect("an answer");

    let text = "PAY-201 was created, but not all of it. It's unclear whether it is linked to \
                PAY-142: No.";
    assert_eq!(answer, StoryAnswer::Failed(text.into()));
}

#[tokio::test(start_paused = true)]
async fn one_link_that_fails_does_not_keep_the_next_one_back() {
    let w = noticing().await;
    let page = w.story_from(&[1, 3]).await;
    w.t.fake
        .on_relate(failing(PortError::Refused("No.".into())));

    let answer = w.send(&page).await;

    let text = "PAY-201 was created, but not all of it. It isn't linked to PAY-142: No. It isn't \
                linked to PAY-155: No.";
    assert_eq!(answer, StoryAnswer::Failed(text.into()));
    assert_eq!(w.count("relate"), 2);
}

/// No window waits for it any more, and the note is gone.
#[tokio::test(start_paused = true)]
async fn what_is_missing_of_a_story_that_is_found_later_is_told() {
    let w = noticing().await;
    let page = w.story_from(&[1]).await;
    w.t.fake.on_create(lost(1));
    let why = "Issue linking is currently disabled.";
    w.t.fake.on_relate(failing(PortError::Refused(why.into())));

    w.send(&page).await;
    wait_ms(3_000).await;

    let text = "PAY-201 was created, but not all of it. It isn't linked to PAY-142: Issue linking \
                is currently disabled.";
    assert_eq!(w.t.now().problems, [text]);
    assert_eq!(w.noticed().await, [id(2), id(3)]);
    // It goes after a day.
    sleep(Duration::from_secs((24 * 60 - 1) * 60)).await;
    assert_eq!(w.t.now().problems, [text]);
    sleep(Duration::from_secs(120)).await;
    assert_eq!(w.t.now().problems, Vec::<String>::new());
}

/// The rest comes later, so nothing is missing for good.
#[tokio::test(start_paused = true)]
async fn a_story_that_is_found_later_and_still_waits_for_its_link_is_no_news() {
    let w = noticing().await;
    let page = w.story_from(&[1]).await;
    w.t.fake.on_create(lost(1));
    w.t.fake.on_relate(failing(PortError::Offline));

    w.send(&page).await;
    wait_ms(3_000).await;

    assert_eq!((w.count("relate"), w.on_disk().len()), (1, 1));
    let problems = w.t.now().problems.clone();
    let is_told = |line: &String| line.contains("PAY-201");
    assert!(!problems.iter().any(is_told), "{problems:?}");
}

pub fn other_account() -> JiraAccount {
    JiraAccount {
        site: "other.atlassian.net".into(),
        email: "alex@example.com".into(),
        board: crate::domain::BoardId::Jira(1),
    }
}

/// It names a story of the account before.
#[tokio::test(start_paused = true)]
async fn another_account_does_not_hear_what_a_story_lacks() {
    for switches_late in [false, true] {
        let w = noticing().await;
        let page = w.story_from(&[1]).await;
        w.t.fake.on_create(lost(1));
        w.t.fake
            .on_relate(failing(PortError::Refused("No.".into())));
        w.send(&page).await;
        if switches_late {
            wait_ms(3_000).await;
            assert_eq!(w.t.now().problems.len(), 1);
            w.t.engine
                .lock()
                .change_account(Some(other_account()), false);
        } else {
            // The board is read before and after the link.
            w.t.fake.on_fetch(after(10));
            wait_ms(15_000).await;
            assert_eq!(w.count("relate"), 1);
            w.t.engine.lock().whose.account = Some(other_account());
            wait_ms(10_000).await;
        }

        let mut state = w.t.engine.lock();
        w.t.engine.publish(&mut state);
        drop(state);

        assert_eq!(w.t.now().problems, Vec::<String>::new());
    }
}

/// The engine was exchanged while the form was open, before a word was typed.
#[tokio::test(start_paused = true)]
async fn an_open_form_still_knows_its_note_after_a_restart() {
    let w = noticing().await;
    let mut page = w.story_from(&[1]).await;
    let w = w.restarted().await;
    page.input.title = "Round refunds to the cent".into();

    let StoryAnswer::Kept { id: draft, .. } = w.ask(keep(&page)).await else {
        panic!("it is kept")
    };

    let again = w.story_from(&[1]).await;
    assert_eq!((again.id, &again.input.title), (draft, &page.input.title));
    let answer = w.send(&again).await;
    assert_eq!(answer, done("Created PAY-201 and linked it to PAY-142."));
    assert_eq!(w.noticed().await, [id(2), id(3)]);
}

/// Its note is gone, and the story of the first one has the link.
#[tokio::test(start_paused = true)]
async fn what_is_typed_after_the_story_was_created_is_not_about_the_note() {
    let w = noticing().await;
    let mut page = w.story_from(&[1]).await;
    w.send(&page).await;
    page.input.title = "Something else".into();

    w.ask(keep(&page)).await;

    let drafts = w.on_disk();
    assert_eq!((drafts.len(), &drafts[0].noticed), (1, &None));
}

/// Nothing was typed in the form, only in the editor, and its window is gone.
#[tokio::test(start_paused = true)]
async fn a_text_of_the_editor_still_knows_its_note() {
    for is_restarted in [false, true] {
        let w = noticing().await;
        let page = w.story_from(&[1]).await;
        drop(found::edit(&w, &page, "From the editor"));
        let w = if is_restarted { w.restarted().await } else { w };
        w.t.engine.gather_texts().await;
        w.t.engine.saved().await;

        assert_eq!(w.texts(), ["From the editor"]);
        let again = w.story_from(&[1]).await;
        assert_eq!(again.input.text, "From the editor");
        let answer = w.send(&again).await;
        assert_eq!(answer, done("Created PAY-201 and linked it to PAY-142."));
        assert_eq!(w.noticed().await, [id(2), id(3)]);
    }
}

/// The story that was sent has the link already.
#[tokio::test(start_paused = true)]
async fn a_text_of_the_editor_for_a_created_story_is_not_about_the_note() {
    let w = noticing().await;
    let page = w.story_from(&[1]).await;
    let file = found::edit(&w, &page, "From the editor");
    w.send(&page).await;
    drop(file);

    w.t.engine.gather_texts().await;
    w.t.engine.saved().await;

    let drafts = w.on_disk();
    assert_eq!((drafts.len(), &drafts[0].noticed), (1, &None));
}
