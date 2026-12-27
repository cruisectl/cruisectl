//! That an agent has fixed what an AI wrote, as an answer that the user can post on GitHub.
//! It stays on this computer until they do that.
//!
//! The reasons of an agent aren't offered. It wrote them for the user, and they can tell
//! something about the story or this computer.

use pulldown_cmark::{Event, Options, Parser, TagEnd};

use crate::clean::clean;
use crate::domain::{Answered, Person, Remark, Sha, Talk, Thread, ThreadKind, in_quotes};

/// So many characters of a remark are enough to find its first words.
const READ: usize = 2_000;

/// The answer to this remark as GitHub would get it. `None` if no agent has fixed it, or if
/// the user may have answered already.
pub fn answer_to(
    remark: &Remark,
    thread: &Thread,
    talk: &Talk,
    me: Option<&Person>,
) -> Option<String> {
    let fixed = fixed_by_agent(remark)?;
    if may_be_answered(remark, thread, talk, me) {
        return None;
    }
    if thread.kind == ThreadKind::Lines {
        return Some(fixed);
    }
    Some(format!("{}:\n\n{fixed}", name(remark)?))
}

/// The commit is the newest one in which a reviewer has seen the fix, and not always the one
/// that made it.
fn fixed_by_agent(remark: &Remark) -> Option<String> {
    match remark.answer.as_ref().filter(|_| remark.by_agent)? {
        // Others can only look at a commit that the branch has.
        Answered::Fixed {
            commit,
            in_branch: Some(true),
        } => Some(format!("This is fixed as of {}.", short(commit))),
        _ => None,
    }
}

/// Whether the user has written something on GitHub since that can be an answer, also if
/// nobody knows.
pub fn may_be_answered(remark: &Remark, thread: &Thread, talk: &Talk, me: Option<&Person>) -> bool {
    let Some(me) = me else {
        return true;
    };
    let is_mine = |one: &Remark| one.author.id == me.id && !one.from_ai;
    if thread.kind == ThreadKind::Lines {
        let mut below = thread.remarks.iter().skip_while(|one| one.id != remark.id);
        return thread.unread > 0 || below.any(is_mine);
    }
    let Some(name_of_it) = name(remark) else {
        return true;
    };
    let general = talk.threads.iter().filter(|x| x.kind != ThreadKind::Lines);
    let mut others = general
        .flat_map(|thread| &thread.remarks)
        .filter(|one| one.id != remark.id);
    talk.is_cut
        || others.any(|one| {
            if is_mine(one) {
                one_line(&one.text).contains(&name_of_it)
            } else {
                // An answer that names both could be about either of them.
                one.author.name == remark.author.name && name(one).as_ref() == Some(&name_of_it)
            }
        })
}

/// Whether this text for the whole pull request names another remark than this one.
pub fn names_another(text: &str, remark: &Remark) -> bool {
    let first = text.lines().next().unwrap_or_default();
    let is_name = first.starts_with("About `") && first.contains("` by `");
    is_name && !name(remark).is_some_and(|name| one_line(first).contains(&name))
}

/// How an answer below the pull request names the remark that it is about. `None` if a reader
/// on GitHub sees no words in it. In code, GitHub tells nobody that their name is in it.
fn name(remark: &Remark) -> Option<String> {
    let quote = |text: &str| {
        let text = in_quotes(text).replace('`', "'");
        Some(one_line(text.trim_matches('"'))).filter(|text| !text.is_empty())
    };
    let words = quote(&shown(&remark.text))?;
    Some(format!(
        "About `{words}` by `{}`",
        quote(&remark.author.name)?
    ))
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The words at the start of this Markdown that GitHub shows. Many bots begin each of their
/// comments with the same hidden line.
fn shown(markdown: &str) -> String {
    let end = markdown.char_indices().nth(READ);
    let markdown = end.map_or(markdown, |(end, _)| &markdown[..end]);
    let mut words = String::new();
    let mut html = Html::Words;
    for event in Parser::new_ext(markdown, Options::ENABLE_TABLES) {
        match event {
            Event::Text(text) | Event::Code(text) => words.push_str(&text),
            Event::Html(text) | Event::InlineHtml(text) => html.read(&text, &mut words),
            Event::SoftBreak | Event::HardBreak => words.push(' '),
            Event::End(TagEnd::HtmlBlock) => html = Html::Words,
            Event::End(end) if is_block(end) => words.push(' '),
            _ => {}
        }
    }
    words
}

fn is_block(end: TagEnd) -> bool {
    !matches!(
        end,
        TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link | TagEnd::Image
    )
}

/// Where one is in a piece of HTML. It can come in several parts.
#[derive(Clone, Copy)]
enum Html {
    Words,
    Tag,
    Comment,
}

impl Html {
    /// Adds what stands between the tags.
    fn read(&mut self, text: &str, words: &mut String) {
        let mut rest = text;
        loop {
            let end = match self {
                Self::Words => "<",
                Self::Tag => ">",
                Self::Comment => "-->",
            };
            let Some((before, after)) = rest.split_once(end) else {
                if matches!(self, Self::Words) {
                    words.push_str(rest);
                }
                return;
            };
            rest = after;
            *self = match self {
                Self::Words => {
                    words.push_str(before);
                    if after.starts_with("!--") {
                        Self::Comment
                    } else {
                        Self::Tag
                    }
                }
                Self::Tag | Self::Comment => Self::Words,
            };
        }
    }
}

fn short(commit: &Sha) -> String {
    clean(&commit.0).chars().take(7).collect()
}
