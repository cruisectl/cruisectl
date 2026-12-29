//! What stands in our own part of a description.

use super::Filling;
use super::code::span;
use super::confidential::without_tokens;
use super::left_out::left_out;
use super::quiet::quiet;
use crate::domain::work::LeftOut;

/// How many headings are named.
const MOST_NAMED: usize = 10;

const OLD: &str = "The text outside of this part can be about an older commit: somebody has changed \
    it, so cruisectl left it as it is.";
const AGREED: &str = " The person who started the agent has looked at that and kept the merge as it \
    is.";

#[derive(Clone, Copy)]
pub struct PartFacts<'a> {
    /// `None` if nobody may read it.
    pub key: Option<&'a str>,
    /// The page of the story.
    pub address: Option<&'a str>,
    /// Whether the story is an issue on GitHub, which is done once this change is merged.
    pub is_issue: bool,
    /// The program that wrote the change.
    pub agent: &'a str,
    /// `None` if the settings name none, or if nobody can tell which one it was.
    pub model: Option<&'a str>,
    /// Who started it.
    pub user: &'a str,
    pub beside: TextBeside<'a>,
    /// The text of [`summary`](super::summary).
    pub summary: &'a str,
    /// The text of [`accepted`](super::accepted).
    pub accepted: Option<&'a str>,
    /// What the merges of the main branch may lack, because the user has agreed to it.
    pub left_out: &'a [LeftOut],
}

/// What our part says about the text that stands around it.
#[derive(Clone, Copy)]
pub enum TextBeside<'a> {
    /// What became of the template. Only for the first text, since people can fill in the
    /// rest afterwards.
    First(&'a Filling),
    /// Nothing.
    Known,
    /// The agent has newer words for it, but they can't go in any more.
    Old,
}

/// Our part without its marks. The same facts always give the same text, or a look couldn't
/// tell later whether it has arrived.
pub fn our_part(facts: &PartFacts<'_>) -> String {
    let issue = facts.key.filter(|_| facts.is_issue);
    // Of all that stands here, only this may close an issue.
    let start = match issue {
        Some(issue) => format!("---\n\nCloses {issue}\n\n"),
        None => "---\n\n".into(),
    };
    let key = facts.key.filter(|_| !facts.is_issue);
    let blocks = [
        key.map(|key| format!("Story: {}", story(key, facts.address))),
        Some(written_by(facts)),
        match facts.beside {
            TextBeside::First(template) => about_template(template),
            TextBeside::Known => None,
            TextBeside::Old => Some(OLD.into()),
        },
        left_out(facts.left_out, span).map(|text| text + AGREED),
        facts.accepted.map(|text| text.trim().into()),
        Some(facts.summary.trim().into()),
    ];
    let blocks = blocks
        .into_iter()
        .flatten()
        .filter(|block: &String| !block.is_empty());
    let text = blocks.collect::<Vec<_>>().join("\n\n");
    start + &quiet(&without_tokens(&text)) + "\n"
}

/// A link if nothing in it can end it early.
fn story(key: &str, address: Option<&str>) -> String {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c);
    let key_is_plain = !key.is_empty() && key.chars().all(is_plain);
    match address.filter(|address| key_is_plain && is_harmless(address)) {
        Some(address) => format!("[{key}]({address})"),
        None => span(key),
    }
}

/// Whether it is an address on the web that can do nothing else to the text around it.
pub fn is_harmless(address: &str) -> bool {
    let is_part = |c: char| c.is_ascii_alphanumeric() || "-_.~/%?=&#:".contains(c);
    let rest = address.strip_prefix("https://");
    rest.is_some_and(|rest| !rest.is_empty() && rest.chars().all(is_part))
}

fn written_by(facts: &PartFacts<'_>) -> String {
    let named = |name: &str| (!name.trim().is_empty()).then(|| span(name));
    let agent = named(facts.agent);
    let agent = agent.unwrap_or_else(|| "an agent whose name nobody knows".into());
    let model = facts.model.and_then(named);
    let model = model.map(|model| format!(" with {model}"));
    let model = model.unwrap_or_default();
    let user = named(facts.user);
    let user = user.map_or("started".into(), |user| format!("started by {user}"));
    format!("Written by {agent}{model}, {user} in cruisectl.")
}

fn about_template(template: &Filling) -> Option<String> {
    const BOXES: &str = " The boxes are for a person to tick.";
    let (text, has_boxes) = match template {
        Filling::NoTemplate => return None,
        Filling::Several => (
            "This repository has several templates for pull requests, so somebody has to choose \
             one."
                .into(),
            false,
        ),
        Filling::Unread => (
            "cruisectl couldn't read the template of this repository for pull requests, so it \
             isn't filled in."
                .into(),
            false,
        ),
        Filling::TooLong => (
            "The template of this repository for pull requests is too long for cruisectl, so it \
             isn't filled in."
                .into(),
            false,
        ),
        Filling::Empty { has_boxes } => (
            "Nobody has filled in the template of this repository yet.".into(),
            *has_boxes,
        ),
        Filling::Filled { empty, has_boxes } => (filled(empty), *has_boxes),
    };
    Some(if has_boxes { text + BOXES } else { text })
}

fn filled(empty: &[String]) -> String {
    let more = empty.len().saturating_sub(MOST_NAMED);
    let named = empty.iter().take(MOST_NAMED).map(|name| span(name));
    let mut names: Vec<String> = named.collect();
    if more > 0 {
        names.push(format!("{more} more"));
    }
    let except = match names.split_last() {
        None => String::new(),
        Some((last, [])) => format!(", except for {last}"),
        Some((last, names)) => format!(", except for {} and {last}", names.join(", ")),
    };
    format!("The agent has filled in the template of this repository{except}.")
}

#[cfg(test)]
#[path = "ours_tests.rs"]
mod tests;
