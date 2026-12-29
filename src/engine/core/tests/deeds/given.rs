//! Notes that went into the terminal of an agent stay on this computer, away from GitHub.

use uuid::Uuid;

use super::notes::{change, left, move_to, note, read, review, texts, write};
use super::texts::{restarted, world};
use super::*;
use crate::domain::work::Noted;
use crate::domain::{LineRemark, Sha};
use crate::protocol::DraftRequest;

const SESSION: Uuid = Uuid::from_u128(77);

async fn give(w: &World, notes: &[LineRemark]) -> Result<(), String> {
    let commit = read(w).await.map(|draft| draft.head);
    let notes = notes.iter().map(|note| Noted {
        note: note.clone(),
        commit: commit.clone(),
        may_not_fit: false,
        is_wanted: false,
    });
    let request = DraftRequest::Give {
        of: w.pr().id.into(),
        session: SESSION,
        notes: notes.collect(),
    };
    w.t.engine.draft(request).await.map(|_| ())
}

async fn given(w: &World) -> Vec<String> {
    let draft = read(w).await;
    let given = draft.into_iter().flat_map(|draft| draft.given);
    given.map(|given| given.note.body).collect()
}

#[tokio::test(start_paused = true)]
async fn given_notes_leave_the_review_and_stay_after_a_restart() {
    let w = world().await;
    let one = write(&w, 5, "One").await;
    write(&w, 9, "Two").await;
    give(&w, &[one]).await.expect("saves");
    assert_eq!(left(&w).await.0, texts(&["Two"]));
    assert_eq!(given(&w).await, texts(&["One"]));

    w.t.engine.saved().await;
    let w = restarted(w).await;
    assert_eq!(left(&w).await.0, texts(&["Two"]));
    assert_eq!(given(&w).await, texts(&["One"]));
    let draft = read(&w).await.expect("a draft");
    assert_eq!(draft.given[0].session, Some(SESSION));
}

/// Another window still had the note open when the agent got it.
#[tokio::test(start_paused = true)]
async fn a_changed_note_does_not_share_its_id_with_the_given_one() {
    let w = world().await;
    let one = write(&w, 5, "One").await;
    give(&w, std::slice::from_ref(&one)).await.expect("saves");
    let changed = change(&w, Some(&one), Some(&note(5, "Another"))).await;
    changed.expect("saves");
    let draft = read(&w).await.expect("a draft");
    assert_ne!(draft.lines[0].id, draft.given[0].note.id);
}

/// The user or another window has changed it while the question was open.
#[tokio::test(start_paused = true)]
async fn a_note_that_changed_meanwhile_stays_in_the_review() {
    let w = world().await;
    let one = write(&w, 5, "One").await;
    let two = write(&w, 9, "Two").await;
    let changed = change(&w, Some(&one), Some(&note(5, "Another"))).await;
    changed.expect("saves");
    let answer = give(&w, &[one.clone(), two]).await;
    let why = "Your notes have changed since the agent got them, so the changed ones stay on \
        the list.";
    assert_eq!(answer, Err(why.into()));
    assert_eq!(left(&w).await.0, texts(&["Another"]));
    assert_eq!(given(&w).await, texts(&["Two"]));

    // Nothing of it is there any more.
    assert_eq!(give(&w, &[one]).await, Err(why.into()));
    assert_eq!(given(&w).await, texts(&["Two"]));
}

#[tokio::test(start_paused = true)]
async fn a_review_that_goes_out_has_no_given_note_and_leaves_it() {
    let w = world().await;
    let one = write(&w, 5, "One").await;
    let two = write(&w, 9, "Two").await;
    give(&w, &[one]).await.expect("saves");
    w.agree_to(1, &review(&w, "Text", &[two])).await;
    assert_eq!(left(&w).await, (Vec::new(), Vec::new()));
    assert_eq!(given(&w).await, texts(&["One"]));
}

#[tokio::test(start_paused = true)]
async fn a_window_that_finds_new_places_never_brings_given_notes_back() {
    let w = world().await;
    let one = write(&w, 5, "One").await;
    let was = Box::new(read(&w).await.expect("a draft"));
    give(&w, &[one]).await.expect("saves");
    let mut now = was.clone();
    now.head = Sha("b2".into());
    let answer = w.t.engine.draft(DraftRequest::Move { was, now }).await;
    answer.expect("the notes");
    assert_eq!(left(&w).await.0, texts(&[]));
    assert_eq!(given(&w).await, texts(&["One"]));
}

/// The agent has pushed since, so the next note is about another commit.
#[tokio::test(start_paused = true)]
async fn given_notes_hold_up_no_new_note() {
    let w = world().await;
    let one = write(&w, 5, "One").await;
    move_to(&w, |draft| draft.head = Sha("b2".into())).await;
    give(&w, &[one]).await.expect("saves");
    write(&w, 9, "Two").await;
    let draft = read(&w).await.expect("a draft");
    assert_eq!((draft.head, draft.lines.len()), (w.pr().head, 1));
    assert_eq!(draft.given[0].commit, Some(Sha("b2".into())));
}

#[tokio::test(start_paused = true)]
async fn the_user_can_forget_a_given_note() {
    let w = world().await;
    let one = write(&w, 5, "One").await;
    let two = write(&w, 9, "Two").await;
    give(&w, &[one.clone(), two]).await.expect("saves");
    let forget = |note: Uuid| {
        let of = w.pr().id.into();
        w.t.engine.draft(DraftRequest::Forget { of, note })
    };
    forget(one.id).await.expect("saves");
    assert_eq!(given(&w).await, texts(&["Two"]));
    let last = read(&w).await.expect("a draft").given[0].note.id;
    forget(last).await.expect("saves");
    assert_eq!(read(&w).await, None);
}

/// A window looks for the lines of the others meanwhile.
#[tokio::test(start_paused = true)]
async fn a_forgotten_note_does_not_come_back_with_new_places() {
    let w = world().await;
    let one = write(&w, 5, "One").await;
    write(&w, 9, "Two").await;
    give(&w, std::slice::from_ref(&one)).await.expect("saves");
    let was = Box::new(read(&w).await.expect("a draft"));
    let forget = DraftRequest::Forget {
        of: w.pr().id.into(),
        note: one.id,
    };
    w.t.engine.draft(forget).await.expect("saves");
    let mut now = was.clone();
    now.head = Sha("b2".into());
    let answer = w.t.engine.draft(DraftRequest::Move { was, now }).await;
    answer.expect("the notes");
    assert_eq!(given(&w).await, texts(&[]));
    assert_eq!(left(&w).await.0, texts(&["Two"]));
}
