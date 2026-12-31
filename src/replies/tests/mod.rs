mod answers;
mod data;
mod fix;
mod fixed;

use jiff::Timestamp;
use serde_json::{Value, json};

use super::samples::*;
use super::*;
use crate::domain::replies::{Proposed, Replies, ThreadGap};
use crate::domain::{Answered, FilePlace, Remark, RemarkId, Row, RowKind, Thread, ThreadId};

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
