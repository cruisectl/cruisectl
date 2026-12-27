//! What an AI said about the comments. It may say anything, so whatever isn't clear
//! stays with the user.

use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use serde::Deserialize;
use serde_json::Value;

use super::Asked;
use crate::clean::{clean, clean_draft};
use crate::domain::pr_text::calls_nobody;
use crate::domain::replies::{Proposal, Proposed, Replies};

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

/// Reads a checked answer to the job of the same question. Each thread that the AI got has
/// a proposal in the end, also if the AI forgot it.
pub fn read_replies(answer: &Value, asked: &Asked) -> Result<Replies, BadReplies> {
    // A list would also be read as the fields in their order.
    if !answer.is_object() {
        return Err(BadReplies);
    }
    let said = Said::deserialize(answer).map_err(|_| BadReplies)?;
    let mut found: Vec<Option<Proposed>> = vec![None; asked.threads.len()];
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
    let proposals = asked
        .threads
        .iter()
        .zip(found)
        .map(|(thread, what)| Proposal {
            what: what.unwrap_or_else(|| Proposed::Decide(NO_ANSWER.into())),
            asked: thread.clone(),
        });
    Ok(Replies {
        proposals: proposals.collect(),
        gaps: asked.gaps.clone(),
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
            Proposed::Reply(sets_off_nothing(&text))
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

/// The same draft, but it notifies nobody and starts no agent and no bot: a space stands
/// between `@` and a name, and after the slash of a command such as `/merge`. GitHub calls
/// nobody from code, but many bots don't know what code is.
fn sets_off_nothing(text: &str) -> String {
    let lines = text.split_inclusive('\n').map(|line| {
        let words = line.trim_start();
        if is_command(words) {
            line.replacen('/', "/ ", 1)
        } else {
            line.into()
        }
    });
    let text: String = lines.collect();
    let code = code(&text);
    calls_nobody(&text, |at| !code.iter().any(|range| range.contains(&at)))
}

/// Whether a bot could take the line for an order. A path goes on with another slash.
fn is_command(line: &str) -> bool {
    let Some(rest) = line.strip_prefix('/') else {
        return false;
    };
    let word = rest.split(char::is_whitespace).next().unwrap_or_default();
    word.starts_with(|c: char| c.is_ascii_alphabetic()) && !word.contains('/')
}

/// Where code stands in it, as GitHub reads it.
fn code(text: &str) -> Vec<Range<usize>> {
    let mut code = Vec::new();
    let mut is_block = false;
    // In a table, a cell ends even inside of code.
    for (event, range) in Parser::new_ext(text, Options::ENABLE_TABLES).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(_)) => is_block = true,
            Event::End(TagEnd::CodeBlock) => is_block = false,
            Event::Code(_) => code.push(range),
            Event::Text(_) if is_block => code.push(range),
            _ => {}
        }
    }
    code
}
