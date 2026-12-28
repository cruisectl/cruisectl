//! That an agent has fixed what an AI wrote, or why it hasn't, as an answer that the user can
//! post on GitHub. It stays on this computer until they do that.
//!
//! A reason can tell something about the story or this computer. So it is only offered as the
//! engine has written it for others, and never as the user has it.

use std::collections::HashMap;

use pulldown_cmark::{Event, Options, Parser, TagEnd};

use crate::clean::clean_draft;
use crate::domain::{Answered, Person, Remark, RemarkId, Talk, Thread, ThreadKind, in_quotes};

/// So many characters of a remark are enough to find its first words.
const READ: usize = 2_000;

/// How the general comments of a talk are named, worked out once. Reading the Markdown of all
/// of them takes too long to do it for each frame.
#[derive(Debug)]
pub struct Names(HashMap<RemarkId, General>);

#[derive(Debug)]
struct General {
    /// See [`name`].
    name: Option<String>,
    /// All that it says, on one line.
    text: String,
}

impl Names {
    pub fn of(talk: &Talk) -> Self {
        let general = |remark: &Remark| General {
            name: name(remark),
            text: one_line(&remark.text),
        };
        let remarks = general_ones(talk).map(|remark| (remark.id.clone(), general(remark)));
        Self(remarks.collect())
    }

    fn name(&self, remark: &Remark) -> Option<&str> {
        self.0.get(&remark.id)?.name.as_deref()
    }

    fn text(&self, remark: &Remark) -> &str {
        self.0.get(&remark.id).map_or("", |one| &one.text)
    }
}

/// Those without a conversation on GitHub.
fn general_ones(talk: &Talk) -> impl Iterator<Item = &Remark> {
    let threads = talk.threads.iter();
    let general = threads.filter(|thread| thread.kind != ThreadKind::Lines);
    general.flat_map(|thread| &thread.remarks)
}

/// An answer that the user can post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToPost {
    pub text: String,
    pub from: Source,
}

/// Whose words the user would post, and so what they have to look at before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Ours, that an agent has fixed it.
    Fixed,
    /// Those of an agent that says why it changes nothing.
    Reason,
    /// Those of an AI that prepared an answer. It has changed nothing.
    Draft {
        /// Whether something was written or changed since it has read the comments.
        is_older: bool,
    },
}

/// Beside a prepared answer, on the page and in the form.
pub const OLDER: &str = "Something was written or changed here since, so check that it still fits.";

/// What there is on GitHub, and whose answers count.
#[derive(Clone, Copy)]
pub struct Posted<'a> {
    pub talk: &'a Talk,
    pub names: &'a Names,
    pub me: Option<&'a Person>,
}

impl Posted<'_> {
    /// The answer to this remark as GitHub would get it. `None` if no agent has settled it, if
    /// others may not read why, or if the user may have answered already.
    pub fn answer_to(&self, remark: &Remark, thread: &Thread) -> Option<ToPost> {
        let (text, from) = match fixed_by_agent(remark) {
            Some(fixed) => (fixed, Source::Fixed),
            None => (self.reason_of_agent(remark)?, Source::Reason),
        };
        if self.may_be_answered(remark, thread) {
            return None;
        }
        let text = if thread.kind == ThreadKind::Lines {
            text
        } else {
            format!("{}:\n\n{text}", self.names.name(remark)?)
        };
        Some(ToPost { text, from })
    }

    /// What an AI prepared for this remark, as GitHub would get it.
    pub fn draft_for(
        &self,
        remark: &Remark,
        thread: &Thread,
        words: &str,
        is_older: bool,
    ) -> ToPost {
        let words = clean_draft(words);
        let name = self.names.name(remark);
        let text = match name.filter(|_| thread.kind != ThreadKind::Lines) {
            Some(name) => format!("{name}:\n\n{words}"),
            None => words,
        };
        let from = Source::Draft { is_older };
        ToPost { text, from }
    }

    fn reason_of_agent(&self, remark: &Remark) -> Option<String> {
        let is_rejected = matches!(remark.answer, Some(Answered::Rejected(_)));
        let mut reasons = self.talk.for_others.iter();
        let (_, reason) = reasons
            .find(|(id, _)| *id == remark.id)
            .filter(|_| remark.by_agent && is_rejected)?;
        Some(format!("This stays as it is.\n\n{reason}"))
    }

    /// Whether a comment below the pull request has no answer that names it. GitHub can't say
    /// which one an answer is about, so after any answer nobody waits in any of them.
    pub fn is_unnamed(&self, thread: &Thread) -> bool {
        let is_answered = |remark: &Remark| {
            let mut mine = general_ones(self.talk).filter(|one| self.is_mine(one));
            let name = self.names.name(remark);
            name.is_some_and(|name| mine.any(|one| self.names.text(one).contains(name)))
        };
        let mut remarks = thread.remarks.iter().filter(|one| !one.from_ai);
        thread.kind != ThreadKind::Lines
            && remarks.any(|remark| !remark.is_settled() && !is_answered(remark))
    }

    fn is_mine(&self, remark: &Remark) -> bool {
        self.me.is_some_and(|me| remark.author.id == me.id) && !remark.from_ai
    }

    /// Whether the user has written something on GitHub since that can be an answer, also if
    /// nobody knows.
    pub fn may_be_answered(&self, remark: &Remark, thread: &Thread) -> bool {
        if self.me.is_none() {
            return true;
        }
        if thread.kind == ThreadKind::Lines {
            let mut below = thread.remarks.iter().skip_while(|one| one.id != remark.id);
            return thread.unread > 0 || below.any(|one| self.is_mine(one));
        }
        let Some(name) = self.names.name(remark) else {
            return true;
        };
        let mut others = general_ones(self.talk).filter(|one| one.id != remark.id);
        self.talk.is_cut
            || others.any(|one| {
                if self.is_mine(one) {
                    self.names.text(one).contains(name)
                } else {
                    // An answer that names both could be about either of them.
                    self.names.name(one) == Some(name)
                }
            })
    }
}

/// The commit is the newest one in which a reviewer has seen the fix, and not always the one
/// that made it.
fn fixed_by_agent(remark: &Remark) -> Option<String> {
    match remark.answer.as_ref().filter(|_| remark.by_agent)? {
        // Others can only look at a commit that the branch has.
        Answered::Fixed {
            commit,
            in_branch: Some(true),
        } => Some(format!("This is fixed as of {}.", commit.short())),
        _ => None,
    }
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
