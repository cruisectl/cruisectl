mod answers;
mod data;
mod fix;
mod fixed;

use jiff::Timestamp;
use serde_json::{Value, json};

use super::*;
use crate::domain::replies::{Proposed, Replies, ThreadGap};
use crate::domain::{
    Answered, FilePlace, Remark, RemarkId, RemarkKind, Row, RowKind, Thread, ThreadId, ThreadKind,
    ThreadRights,
};

pub(crate) const ME: &str = "me";
pub(crate) const ANNA: &str = "anna";
const LENA: &str = "lena";

pub(crate) fn person(name: &str) -> Person {
    Person {
        id: format!("id-of-{name}"),
        name: name.into(),
    }
}

/// A remark that waits, unless it is my own.
fn remark(id: &str, who: &str, text: &str) -> Remark {
    Remark {
        id: RemarkId(id.into()),
        author: person(who),
        from_ai: false,
        is_bot: false,
        kind: RemarkKind::Thread,
        at: Timestamp::UNIX_EPOCH,
        sent: None,
        edited: None,
        edited_by: None,
        text: text.into(),
        named: None,
        is_cut: false,
        answer: None,
        by_agent: false,
        open: who != ME,
    }
}

fn row(kind: RowKind, old: Option<u32>, new: Option<u32>, text: &str) -> Row {
    Row {
        kind,
        old,
        new,
        text: text.into(),
        named: None,
    }
}

fn thread(id: &str, remarks: Vec<Remark>) -> Thread {
    Thread {
        id: ThreadId(id.into()),
        kind: ThreadKind::Lines,
        place: Some(FilePlace {
            path: "src/pay.rs".into(),
            line: Some(12),
        }),
        lines: vec![
            row(RowKind::Same, Some(10), Some(10), "fn pay() {"),
            row(RowKind::Removed, Some(11), None, "    old();"),
            row(RowKind::Added, None, Some(11), "    new();"),
        ],
        about: Some((11, 11)),
        is_resolved: false,
        is_outdated: false,
        can: ThreadRights {
            reply: true,
            resolve: true,
            reopen: false,
        },
        remarks,
        unread: 0,
    }
}

/// A thread with one remark of this person.
pub(crate) fn asked(id: &str, who: &str, text: &str) -> Thread {
    thread(id, vec![remark(&format!("{id}-1"), who, text)])
}

/// A comment below the pull request, which is alone in its thread.
fn below(id: &str, who: &str, text: &str) -> Thread {
    Thread {
        kind: ThreadKind::Conversation,
        place: None,
        lines: Vec::new(),
        about: None,
        ..asked(id, who, text)
    }
}

pub(crate) fn talk(threads: Vec<Thread>) -> Talk {
    Talk {
        threads,
        has_pending_review: false,
        is_cut: false,
        is_refused: false,
        for_others: Vec::new(),
    }
}

fn with<T>(talk: &Talk, run: impl FnOnce(&ToAnswer) -> T) -> T {
    let author = person(ME);
    run(&ToAnswer {
        title: "Pay by card",
        text: "Adds Visa.",
        author: &author,
        talk,
    })
}

fn question(threads: Vec<Thread>) -> Option<Question> {
    with(&talk(threads), replies_question).ok()
}

/// What the AI gets about these threads.
fn data(threads: Vec<Thread>) -> Value {
    question(threads).expect("a question").job.data
}

/// One entry of an answer.
fn said(thread: &str, kind: &str, words: &str) -> Value {
    json!({"thread": thread, "kind": kind, "words": words})
}

fn read(threads: Vec<Thread>, answers: &[Value]) -> Replies {
    let answer = json!({"answers": answers});
    let question = question(threads).expect("a question");
    read_replies(&answer, &question.asked).expect("replies")
}
