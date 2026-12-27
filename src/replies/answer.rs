//! What an AI said about the comments. It may say anything, so whatever isn't clear
//! stays with the user.

use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use serde::Deserialize;
use serde_json::Value;

use super::material::Material;
use super::{Proposal, Proposed, Replies, ToAnswer};
use crate::clean::{clean, clean_draft};
use crate::domain::Remark;

pub(super) const REPLY: &str = "reply";
pub(super) const CHANGE: &str = "change";
pub(super) const DECIDE: &str = "decide";
pub(super) const NOTHING: &str = "nothing";

/// Of a draft, in characters.
pub(super) const WORDS: usize = 2_000;
/// Of what to change or to decide.
const NOTE: usize = 600;

const NO_ANSWER: &str = "The AI gave no answer to this comment.";
const TWO_ANSWERS: &str = "The AI gave two different answers to this comment.";

/// It doesn't tell what the answer was, because that may be confidential.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("The AI didn't answer as asked, so there are no drafts. Try again.")]
pub struct BadReplies;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Said {
    answers: Vec<SaidOne>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaidOne {
    thread: String,
    kind: String,
    words: String,
}

/// Reads a checked answer to the job about the same pull request. Each thread that the AI
/// got has a proposal in the end, also if the AI forgot it.
pub fn read_replies(answer: &Value, about: &ToAnswer) -> Result<Replies, BadReplies> {
    // A list would also be read as the fields in their order.
    if !answer.is_object() {
        return Err(BadReplies);
    }
    let said = Said::deserialize(answer).map_err(|_| BadReplies)?;
    let material = Material::new(about);
    let mut found: Vec<Option<Proposed>> = vec![None; material.threads.len()];
    let mut made_up = 0;
    for one in said.answers {
        let what = proposed(&one).ok_or(BadReplies)?;
        let number: Option<usize> = one.thread.trim().parse().ok();
        let place = number.and_then(|number| found.get_mut(number.checked_sub(1)?));
        match place {
            None => made_up += 1,
            Some(Some(before)) if *before != what => {
                *before = Proposed::Decide(TWO_ANSWERS.into());
            }
            Some(place) => *place = Some(what),
        }
    }
    if found.iter().all(Option::is_none) {
        return Err(BadReplies);
    }
    let proposals = material.threads.iter().zip(found).map(|(shown, what)| {
        let thread = shown.thread;
        Proposal {
            thread: thread.id.clone(),
            what: what.unwrap_or_else(|| Proposed::Decide(NO_ANSWER.into())),
            seen: thread.remarks.iter().map(Remark::as_seen).collect(),
            was_resolved: thread.is_resolved,
        }
    });
    Ok(Replies {
        proposals: proposals.collect(),
        gaps: material.gaps,
        made_up,
    })
}

/// `None` for a kind that we don't know.
fn proposed(said: &SaidOne) -> Option<Proposed> {
    let with = |words: Option<String>, kind: fn(String) -> Proposed| {
        words.map_or_else(|| Proposed::Decide(NO_ANSWER.into()), kind)
    };
    let note = || short(&clean(&said.words), NOTE);
    Some(match said.kind.as_str() {
        // Cut first: without its end, code is no code any more.
        REPLY => with(short(&clean_draft(&said.words), WORDS), |text| {
            Proposed::Reply(calls_nobody(&text))
        }),
        CHANGE => with(note(), Proposed::Change),
        DECIDE => with(note(), Proposed::Decide),
        NOTHING => Proposed::Nothing,
        _ => return None,
    })
}

/// `None` if there is no word in it.
fn short(text: &str, most: usize) -> Option<String> {
    let text = text.trim();
    if !text.contains(char::is_alphanumeric) {
        return None;
    }
    if text.chars().count() <= most {
        return Some(text.into());
    }
    Some(text.chars().take(most - 1).chain(['…']).collect())
}

/// Puts a space after each `@` that could notify somebody or start an agent, and into what
/// HTML can write instead of it. In code, neither does anything.
fn calls_nobody(text: &str) -> String {
    let mut code = Vec::new();
    let mut is_block = false;
    for (event, range) in Parser::new(text).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(_)) => is_block = true,
            Event::End(TagEnd::CodeBlock) => is_block = false,
            Event::Code(_) => code.push(range),
            Event::Text(_) if is_block => code.push(range),
            _ => {}
        }
    }
    let mut safe = String::with_capacity(text.len());
    for (at, sign) in text.char_indices() {
        safe.push(sign);
        let after = &text[at + sign.len_utf8()..];
        let calls = match sign {
            '@' => {
                let is_apart = !text[..at].ends_with(|c: char| c.is_ascii_alphanumeric());
                is_apart && after.starts_with(char::is_alphanumeric)
            }
            '&' => {
                let name = after.get(.."commat".len());
                after.starts_with('#') || name.is_some_and(|x| x.eq_ignore_ascii_case("commat"))
            }
            _ => false,
        };
        if calls && !code.iter().any(|range| range.contains(&at)) {
            safe.push(' ');
        }
    }
    safe
}
