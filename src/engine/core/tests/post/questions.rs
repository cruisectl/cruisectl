//! The open questions about a story in a comment. They are the user's own, so they change
//! nothing about the answer that they came from.

use uuid::Uuid;

use super::super::fake::failing;
use super::*;
use crate::domain::{
    AiRequest, AskedInJira, Fingerprint, Holds, Readiness, ReadyAnswer, ReadyRecord, StoryAnswer,
    StoryKey, StoryMark, StoryRequest,
};
use crate::engine::works::Book as _;
use crate::ports::PortError;
use crate::store::SavedReady;

const ASKED: &str = "Hello!\n\n1. Who may pay?";

/// An AI has checked the story and has a question.
async fn unclear() -> Writer {
    let w = writer().await;
    let story = w.t.engine.details(StoryKey(STORY.into()), None).await;
    let story = story.expect("a story");
    let answer = ReadyAnswer {
        readiness: Readiness::Unclear("Nobody says who may pay.".into()),
        questions: vec!["Who may pay?".into()],
    };
    let print = Fingerprint::of_details(&story);
    let at = jiff::Timestamp::UNIX_EPOCH;
    let record = ReadyRecord::by_agent(print, "Codex".into(), answer, Vec::new(), at);
    let saved = SavedReady {
        site: String::new(),
        story: StoryKey(STORY.into()),
        record: record.with_updated(story.updated),
    };
    w.t.engine.book().save_ready(saved).await.expect("save");
    assert_eq!(mark(&w).holds, Holds::Yes);
    w
}

fn mark(w: &Writer) -> StoryMark {
    *w.t.story(STORY).mark.expect("a mark")
}

async fn send(w: &Writer, text: &str) {
    let mut window = w.start(STORY, PostKind::Comment).await.typed(text);
    w.send_it(&mut window).await;
    wait_ms(61_000).await;
    w.t.engine.sync().await;
}

/// What `:ready` says. No AI is there, so it can only know it already.
async fn checked(w: &Writer) -> StoryAnswer {
    let check = AiRequest::Check {
        id: Uuid::from_u128(1),
        story: StoryKey(STORY.into()),
        agreed: None,
    };
    w.t.engine.new_story(None, StoryRequest::Ai(check)).await
}

fn is_still_unclear(w: &Writer) {
    let mark = mark(w);
    assert_eq!((mark.holds, mark.is_asked), (Holds::Yes, true));
    let readiness = w.t.story(STORY).readiness;
    assert!(matches!(readiness, Readiness::Unclear(_)), "{readiness:?}");
}

#[tokio::test(start_paused = true)]
async fn after_asking_the_story_is_still_unclear() {
    let w = unclear().await;

    send(&w, ASKED).await;

    is_still_unclear(&w);
    let StoryAnswer::Done(text) = checked(&w).await else {
        panic!("no other check");
    };
    let start = "Nothing has changed since you asked in Jira: PAY-142 is unclear";
    assert!(text.starts_with(start), "{text}");
    assert!(!text.contains(":ready ask"), "{text}");
}

#[tokio::test(start_paused = true)]
async fn questions_whose_answer_got_lost_count_too() {
    let w = unclear().await;
    w.t.fake.on_post(lost(1));

    send(&w, ASKED).await;

    assert_eq!(w.t.now().posts, []);
    is_still_unclear(&w);
}

#[tokio::test(start_paused = true)]
async fn a_comment_without_a_question_can_be_an_answer() {
    let w = unclear().await;

    send(&w, "Only the buyer.").await;

    assert_eq!(mark(&w).holds, Holds::Touched);
    w.t.engine
        .details(StoryKey(STORY.into()), None)
        .await
        .expect("a story");
    assert_eq!(mark(&w).holds, Holds::Changed);
}

#[tokio::test(start_paused = true)]
async fn what_comes_after_the_questions_can_be_an_answer() {
    let w = unclear().await;
    send(&w, ASKED).await;

    send(&w, "Only the buyer.").await;
    w.t.engine
        .details(StoryKey(STORY.into()), None)
        .await
        .expect("a story");

    assert_eq!(mark(&w).holds, Holds::Changed);
    let StoryAnswer::Failed(_) = checked(&w).await else {
        panic!("only another check can tell");
    };
}

/// Without a look right after the comment, the next one finds the same. Here it is
/// `:ready` itself.
#[tokio::test(start_paused = true)]
async fn a_look_that_failed_after_the_questions_costs_nothing() {
    let w = unclear().await;
    let key = StoryKey(STORY.into());
    w.t.fake.on_story(failing(PortError::Offline));
    let mut window = w.start(STORY, PostKind::Comment).await.typed(ASKED);
    w.send_it(&mut window).await;
    wait_ms(1_000).await;
    let record = w.t.engine.book().ready_of("", &key).await.expect("read");
    let asked = record.and_then(|record| record.asked);
    assert_eq!(asked, Some(AskedInJira::Sent));
    assert!(mark(&w).is_asked, "the window knows it");
    w.t.fake.on_story(Reply::default());

    let answer = checked(&w).await;

    assert!(matches!(answer, StoryAnswer::Done(_)), "{answer:?}");
    is_still_unclear(&w);
}

/// Its text isn't a comment, so nobody finds the questions there.
#[tokio::test(start_paused = true)]
async fn logged_time_asks_nothing() {
    let w = unclear().await;
    let mut window = w.start(STORY, PostKind::Time).await.typed(ASKED);
    window.input.spent = "1h".into();

    w.send_it(&mut window).await;

    assert_eq!(w.on_disk(), [], "Jira has it");
    let key = StoryKey(STORY.into());
    let record = w.t.engine.book().ready_of("", &key).await.expect("read");
    assert_eq!(record.expect("a record").asked, None);
}
