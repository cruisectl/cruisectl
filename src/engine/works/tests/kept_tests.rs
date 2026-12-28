//! What our own reviewer has found stays after its work is forgotten, for rules later.

use std::collections::HashMap;
use std::sync::Mutex;

use super::*;
use crate::domain::RemarkId;
use crate::domain::review::{
    About, AiFinding, Decision, FindingState, LeftOut, ReviewAnswer, Said, Weight,
};
use crate::domain::rule::{CommentHands, CommentSource, CommentSourceId, KeptComment};
use crate::domain::samples::{alex, at, pr_id, sha};
use crate::domain::work::{FindingId, Open, Rejection};
use crate::engine::works::book::StoreBook;
use crate::engine::works::findings::{Findings, review_note};
use crate::store::{CommentsOfPr, Loaded, Note, NoteKind, Store, saved_works};

fn finding(id: &str) -> AiFinding {
    AiFinding {
        id: FindingId(id.into()),
        about: About::Code,
        criterion: None,
        place: None,
        words: Said::of("Don't read the clock here.").expect("words"),
        weight: Weight::High,
        state: FindingState::Open,
        decision: None,
        seen: sha(),
        more: None,
    }
}

/// A review with three findings, and what the user has said about the last one.
fn review() -> Vec<Note> {
    let answer = ReviewAnswer {
        commit: sha(),
        criteria: Vec::new(),
        description: None,
        findings: ["a", "comment/r1", "b"].map(finding).into(),
        checked: Vec::new(),
        left_out: LeftOut::default(),
    };
    let review = review_note(&answer, "claude", &[], &HashMap::default(), &[]);
    let notes = Loaded {
        items: vec![review.clone()],
        problems: Vec::new(),
    };
    let known = Findings::of(&notes, &saved_works().remove(0).work);
    let id = FindingId("b".into());
    let rejects = Decision::Rejects(Said::of("On purpose").expect("words"));
    let decided = known.decision_note(&Open::Finding(id.clone()), &id, rejects, at(6));
    vec![review, decided]
}

/// What is kept once a work with this review is forgotten, and whether it is rejected.
async fn kept(
    change: impl FnOnce(&mut SavedWork, &mut Vec<Note>, &mut Store),
) -> Vec<(String, bool)> {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut store = Store::open(&dir.path().join("data.db")).expect("open");
    store.replace(&[alex()]).expect("login");
    let mut saved = saved_works().remove(0);
    saved.work.pr = Some(pr_id());
    saved.work.since = at(7);
    saved.beside.me = Some(alex().id);
    // Only then the review still has the comment.
    saved.work.rejected = vec![Rejection {
        point: Open::Remark(RemarkId("r1".into())),
        reason: "On purpose".into(),
    }];
    let mut notes = review();
    change(&mut saved, &mut notes, &mut store);
    let id = saved.work.id;
    store.save_work(&saved, &[]).expect("work");
    store
        .save_notes(NoteKind::Finding, id, &notes)
        .expect("notes");
    let store = Arc::new(Mutex::new(store));

    let book = StoreBook::new(store.clone());
    book.forget(id, Vec::new()).await.expect("forget");

    let store = store.lock().expect("lock");
    assert!(store.works().expect("works").items.is_empty());
    let kept = store
        .kept_comments(&alex().id, &pr_id().repo)
        .expect("kept");
    let kept = kept.items.into_iter().map(|(comment, time)| {
        assert_eq!((comment.at, time), (at(7), at(7)));
        let (CommentSourceId::Finding(FindingId(id)) | CommentSourceId::Remark(RemarkId(id))) =
            comment.from.id;
        (id, comment.is_rejected)
    });
    kept.collect()
}

#[tokio::test]
async fn findings_stay_after_their_work_is_forgotten() {
    let kept = kept(|_, _, _| {}).await;
    // The other one is a comment on GitHub.
    assert_eq!(kept, [("a".into(), false), ("b".into(), true)]);
}

#[tokio::test]
async fn a_work_without_a_pull_request_leaves_no_findings() {
    assert_eq!(kept(|saved, _, _| saved.work.pr = None).await, []);
}

/// GitHub knows them, and the review says nothing about them.
#[tokio::test]
async fn the_comments_of_the_pull_request_stay_too() {
    let words = Said::of("Why twice?").expect("words");
    let of_github = KeptComment {
        from: CommentSource {
            pr: pr_id(),
            id: CommentSourceId::Remark(RemarkId("r2".into())),
        },
        words,
        place: None,
        at: at(7),
        is_rejected: false,
        hands: CommentHands::Unknown,
    };
    let read = CommentsOfPr {
        whose: alex().id,
        pr: pr_id(),
        comments: vec![of_github],
        is_whole: true,
        read_at: at(7),
    };
    let known = |_: &mut SavedWork, _: &mut Vec<Note>, store: &mut Store| {
        store.keep_comments(&read).expect("keep");
    };
    let names: Vec<String> = kept(known).await.into_iter().map(|(id, _)| id).collect();
    assert_eq!(names, ["r2", "a", "b"]);
}

/// They can quote what only this login may read.
#[tokio::test]
async fn findings_do_not_stay_if_their_login_is_gone() {
    let logged_out = kept(|_, _, store| store.forget_github().expect("forget")).await;
    assert_eq!(logged_out, []);
    let of_other = kept(|_, _, store| {
        let other = Person {
            id: "b2".into(),
            ..alex()
        };
        store.replace(&[other]).expect("login");
    });
    assert_eq!(of_other.await, []);
    assert_eq!(kept(|saved, _, _| saved.beside.me = None).await, []);
}

/// The user can have rejected one of them.
#[tokio::test]
async fn findings_do_not_stay_if_a_part_can_not_be_read() {
    let unread = |_: &mut SavedWork, notes: &mut Vec<Note>, _: &mut Store| {
        notes.push(Note {
            id: "a".into(),
            version: 99,
            json: serde_json::Value::Null,
        });
    };
    assert_eq!(kept(unread).await, []);
}
