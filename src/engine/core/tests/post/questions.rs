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

const ASKED: &str = "1. Who may pay?";

/// An AI has checked the story and has a question.
async fn unclear() -> Writer {
    unclear_about(&["Who may pay?"]).await
}

async fn unclear_about(questions: &[&str]) -> Writer {
    unclear_for(writer().await, questions).await
}

async fn unclear_for(w: Writer, questions: &[&str]) -> Writer {
    let story = w.t.engine.details(StoryKey(STORY.into()), None).await;
    let story = story.expect("a story");
    let answer = ReadyAnswer {
        readiness: Readiness::Unclear("Nobody says who may pay.".into()),
        questions: questions.iter().map(|&question| question.into()).collect(),
    };
    let print = Fingerprint::of_details(&story);
    let at = jiff::Timestamp::UNIX_EPOCH;
    let record = ReadyRecord::by_agent(print, "Codex".into(), answer, Vec::new(), at);
    let saved = SavedReady {
        site: w
            .account
            .as_ref()
            .map_or(String::new(), |it| it.site.clone()),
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
    let request = StoryRequest::Ai(check);
    w.t.engine.new_story(w.account.clone(), request).await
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
async fn after_asking_about_an_issue_the_story_waits_for_github() {
    let w = unclear_for(writer_of_issues().await, &["Who may pay?"]).await;

    send(&w, ASKED).await;

    let StoryAnswer::Done(text) = checked(&w).await else {
        panic!("no other check");
    };
    let start = "Nothing has changed since you asked on GitHub: PAY-142 is unclear";
    assert!(text.starts_with(start), "{text}");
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

/// The user knows the answer to one of them, or says more than cruisectl wrote.
#[tokio::test(start_paused = true)]
async fn questions_with_other_words_can_have_their_answer() {
    for text in [
        "1. Who may pay?\n\nI asked Lena: only the buyer.",
        "1. Who may pay? Only the buyer.",
        "Hello!\n\n1. Who may pay?",
    ] {
        let w = unclear().await;

        send(&w, text).await;
        let key = StoryKey(STORY.into());
        w.t.engine.details(key, None).await.expect("a story");

        let mark = mark(&w);
        assert_eq!(
            (mark.holds, mark.is_asked),
            (Holds::Changed, false),
            "{text}"
        );
        let StoryAnswer::Failed(_) = checked(&w).await else {
            panic!("only another check can tell: {text}");
        };
    }
}

#[tokio::test(start_paused = true)]
async fn a_reply_can_ask_too() {
    let w = unclear().await;
    let key = StoryKey(STORY.into());
    let story = w.t.engine.details(key, None).await.expect("a story");
    let id = story.comments.first().expect("a comment").id.clone();
    let mut window = w.start(STORY, PostKind::Reply(id)).await.typed(ASKED);

    w.send_it(&mut window).await;
    wait_ms(61_000).await;
    w.t.engine.sync().await;

    is_still_unclear(&w);
}

/// Jira makes formats of some signs. That changes no word.
#[tokio::test(start_paused = true)]
async fn questions_with_formats_are_still_the_same() {
    let questions = [
        "Is it `PAY_ID` or *any* ID, and **when**?",
        "Is https://example.com/a_b?x=1 right, or [this page](https://example.com/c)?",
        "Is 3 < 4 & \"so on\" - or 10%?",
        "Does snake_case_name stay, and a\\b, # and ~this~?",
    ];
    for question in questions {
        let w = unclear_about(&[question, "Until when?"]).await;

        send(&w, &format!("1. {question}\n2. Until when?")).await;

        assert_eq!(mark(&w).holds, Holds::Yes, "{question}");
        is_still_unclear(&w);
    }
}
