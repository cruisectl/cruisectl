//! What our own reviewer has found stays after its work is forgotten, for rules later.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use jiff::{SignedDuration, Timestamp};

use super::*;
use crate::demo;
use crate::domain::RemarkId;
use crate::domain::review::{
    About, AiFinding, Decision, FindingState, LeftOut, ReviewAnswer, Said, Weight,
};
use crate::domain::rule::{CommentHands, CommentSource, CommentSourceId, KeptComment};
use crate::domain::samples::{alex, at, pr_id, sha};
use crate::domain::work::{FindingId, Open, Rejection};
use crate::engine::Engine;
use crate::engine::works::book::StoreBook;
use crate::engine::works::findings::{Findings, review_note};
use crate::secrets::{Hidden, Secret};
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

/// Works stay on the list for 30 days.
fn long_ago() -> Timestamp {
    static TIME: LazyLock<i64> = LazyLock::new(|| Timestamp::now().as_second());
    at(*TIME) - SignedDuration::from_hours(40 * 24)
}

/// Saves a work with this review, and returns its ID.
fn save_reviewed(
    store: &mut Store,
    change: impl FnOnce(&mut SavedWork, &mut Vec<Note>, &mut Store),
) -> WorkId {
    store.replace(&[alex()]).expect("login");
    let mut saved = saved_works().remove(0);
    saved.work.pr = Some(pr_id());
    saved.work.since = long_ago();
    saved.beside.me = Some(alex().id);
    // Only then the review still has the comment.
    saved.work.rejected = vec![Rejection {
        point: Open::Remark(RemarkId("r1".into())),
        reason: "On purpose".into(),
    }];
    let mut notes = review();
    change(&mut saved, &mut notes, store);
    let id = saved.work.id;
    store.save_work(&saved, &[]).expect("work");
    store
        .save_notes(NoteKind::Finding, id, &notes)
        .expect("notes");
    id
}

fn known_logins() -> Hidden {
    let hidden = Hidden::default();
    hidden.add(vec![Secret::new("the clock")]);
    hidden
}

/// What is kept once a work with this review is forgotten, and whether it is rejected.
async fn kept(
    change: impl FnOnce(&mut SavedWork, &mut Vec<Note>, &mut Store),
) -> Vec<(String, bool)> {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut store = Store::open(&dir.path().join("data.db")).expect("open");
    let id = save_reviewed(&mut store, change);
    let store = Arc::new(Mutex::new(store));

    let book = StoreBook::new(store.clone(), known_logins());
    let began = Timestamp::from_millisecond(Timestamp::now().as_millisecond()).expect("valid");
    book.forget(id, Vec::new()).await.expect("forget");

    let store = store.lock().expect("lock");
    assert!(store.works().expect("works").items.is_empty());
    let kept = store
        .kept_comments(&alex().id, &pr_id().repo)
        .expect("kept");
    let kept = kept.items.into_iter().map(|(comment, time)| {
        if matches!(comment.from.id, CommentSourceId::Finding(_)) {
            assert_eq!(comment.at, long_ago(), "nobody knows it better");
            assert!(began <= time, "it is new for whoever makes rules");
            assert_eq!(comment.words.as_str(), "Don't read *** here.");
        }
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

#[tokio::test]
async fn an_engine_keeps_no_login_that_a_finding_quotes() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("data.db");
    let mut store = Store::open(&path).expect("open");
    let id = save_reviewed(&mut store, |_, _, _| {});
    let engine = Engine::new(demo::ports(Timestamp::UNIX_EPOCH), store, true);
    engine.hide_in_comments(known_logins());

    engine.book().forget(id, Vec::new()).await.expect("forget");

    let store = Store::open(&path).expect("open");
    let kept = store.kept_comments(&alex().id, &pr_id().repo);
    let kept = kept.expect("kept").items;
    let words: Vec<&str> = kept.iter().map(|(it, _)| it.words.as_str()).collect();
    assert_eq!(words, ["Don't read *** here."; 2]);
}

/// Such as those of a work that stayed on the list, since something was only here.
#[tokio::test]
async fn findings_that_are_too_old_do_not_stay() {
    let too_old = Timestamp::now() - SignedDuration::from_hours(400 * 24);
    let old = |saved: &mut SavedWork, _: &mut Vec<Note>, _: &mut Store| saved.work.since = too_old;
    assert_eq!(kept(old).await, []);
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
        at: long_ago(),
        is_rejected: false,
        hands: CommentHands::Unknown,
    };
    let read = CommentsOfPr {
        whose: alex().id,
        pr: pr_id(),
        comments: vec![of_github],
        is_whole: true,
        named: None,
        read_at: long_ago(),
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

/// What this person can make rules of now, each with whether it is rejected, and what
/// couldn't be read.
async fn readable(
    repo: &str,
    change: impl FnOnce(&mut SavedWork, &mut Vec<Note>, &mut Store),
) -> (Vec<String>, Vec<String>) {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut store = Store::open(&dir.path().join("data.db")).expect("open");
    save_reviewed(&mut store, change);
    let book = StoreBook::new(Arc::new(Mutex::new(store)), known_logins());

    let known = book.review_comments(&alex().id, repo).await.expect("read");

    let words = known.items.into_iter().map(|(comment, kept)| {
        assert_eq!(kept, long_ago());
        format!("{} {}", comment.words.as_str(), comment.is_rejected)
    });
    (words.collect(), known.problems)
}

#[tokio::test]
async fn findings_count_as_long_as_their_work_is_there() {
    let both = ["Don't read *** here. false", "Don't read *** here. true"];
    for repo in [pr_id().repo, pr_id().repo.to_uppercase()] {
        let (words, problems) = readable(&repo, |_, _, _| {}).await;
        assert_eq!(words, both);
        assert_eq!(problems, [""; 0]);
    }
}

#[tokio::test]
async fn findings_of_others_and_of_other_repos_do_not_count() {
    let nothing = (Vec::new(), Vec::new());
    let repo = pr_id().repo;
    assert_eq!(readable("shop/other", |_, _, _| {}).await, nothing);
    let of_other = |saved: &mut SavedWork, _: &mut Vec<Note>, _: &mut Store| {
        saved.beside.me = Some("b2".into());
    };
    assert_eq!(readable(&repo, of_other).await, nothing);
    let unsent = |saved: &mut SavedWork, _: &mut Vec<Note>, _: &mut Store| saved.work.pr = None;
    assert_eq!(readable(&repo, unsent).await, nothing);
}

/// Otherwise the user would take what they see for all of it.
#[tokio::test]
async fn the_user_hears_which_findings_can_not_be_read() {
    let mut story = None;
    let damaged = |saved: &mut SavedWork, notes: &mut Vec<Note>, _: &mut Store| {
        story = Some(saved.work.story.clone());
        notes.push(Note {
            id: "a".into(),
            version: 99,
            json: serde_json::Value::Null,
        });
    };
    let (words, problems) = readable(&pr_id().repo, damaged).await;
    let story = story.expect("a story");
    assert_eq!(words, [""; 0]);
    let says = format!("What the reviewer found for {story} can't be read any more.");
    assert_eq!(problems, [says]);
}
