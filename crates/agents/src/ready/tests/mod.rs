mod answers;
mod data;

use serde_json::{Value, json};

use super::*;
use crate::adf;
use crate::ai::Job;
use crate::domain::pr_text::KnownLogins;
use crate::domain::{
    Attachment, Block, Fingerprint, LeftOut, Linked, Missing, Readiness, ReadyAnswer, ReadyRecord,
    RichComment, Span, StoryDetails, fixtures, readiness_without_ai, samples,
};

fn ready_job(details: &StoryDetails, guide: Option<&str>) -> Job {
    super::ready_job(details, guide, &KnownLogins::none())
}

fn left_out(details: &StoryDetails, guide: Option<&str>) -> Vec<LeftOut> {
    super::left_out(details, guide, &KnownLogins::none())
}

fn paragraph(text: &str) -> Block {
    let text = text.into();
    Block::Paragraph(vec![Span {
        text,
        ..Span::default()
    }])
}

fn comment(text: &str) -> RichComment {
    RichComment {
        text: vec![paragraph(text)],
        ..samples::details().comments[0].clone()
    }
}

/// A story that no rule stops.
fn details() -> StoryDetails {
    StoryDetails {
        description: vec![paragraph("Buyers can pay by card.")],
        criteria: vec!["Visa works".into()],
        comments: vec![comment("Which cards?"), comment("Only Visa")],
        older_comments: 0,
        comment_total: 2,
        comments_problem: None,
        subtasks: Vec::new(),
        links: Vec::new(),
        attachments: Vec::new(),
        ..samples::details()
    }
}

fn answer(readiness: &str, parts: &[&str], questions: &[&str]) -> Value {
    json!({"readiness": readiness, "reason": reason(readiness), "parts": parts, "questions": questions})
}

/// None for a story that is ready.
fn reason(readiness: &str) -> &str {
    if readiness == "ready" {
        ""
    } else {
        "Say who pays."
    }
}

fn read(value: &Value) -> ReadyAnswer {
    read_answer(value).expect("an answer")
}

fn why(readiness: &Readiness) -> &str {
    match readiness {
        Readiness::Unclear(why) | Readiness::TooBig(why) => why,
        _ => panic!("no reason: {readiness:?}"),
    }
}
