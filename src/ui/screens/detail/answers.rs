//! What an AI prepared for the comments of colleagues, below each of them. Only the author sees
//! it, and nothing here looks like something that was said on GitHub.

use ratatui::text::Span;

use super::Context;
use super::changes::ago;
use super::doc::Doc;
use super::words::count;
use crate::domain::replies::{Proposal, Proposed, ReplyGap, ThreadGap};
use crate::domain::{KnownReplies, Pr, Thread, ThreadId};
use crate::ui::forms::posting::{OLDER, Posted};
use crate::ui::screens::looks::Looks;
use crate::ui::text::clean;

/// As far in as what was said.
const INDENT: &str = "  ";
const WHAT_THEY_ARE: &str = "They stand below the comments. An AI wrote them and changed no code \
    for them. They can be wrong.";
const NEW_COMMITS: &str = "The pull request has new commits since. :answers asks again.";
const ONE_MADE_UP: &str = "1 more answer was about a comment that it didn't get, so it isn't here.";
const UNSEEN: &str = "This one is new to the AI. :answers asks again.";
const AWAY: &str = "Put away: ";

/// The answers for the pull request in front.
#[derive(Clone, Copy)]
pub struct Answers<'a> {
    known: &'a KnownReplies,
    /// Whether they are about the newest commit. Otherwise, a comment can be about other lines
    /// by now.
    is_current: bool,
}

impl<'a> Answers<'a> {
    /// `None` if nobody has asked for some.
    pub fn of(looks: &'a Looks, pr: &Pr) -> Option<Self> {
        let known = looks.replies(&pr.id)?;
        let is_current = known.head == pr.head;
        Some(Self { known, is_current })
    }

    /// The one for this conversation. See [`Self::has_place`].
    pub fn to(self, thread: &Thread) -> Option<&'a Proposal> {
        let mut all = self.known.said.proposals.iter();
        all.find(|one| *one.thread() == thread.id)
    }

    /// Whether something was written or changed since the AI has read it.
    pub fn is_older(self, proposal: &Proposal, thread: &Thread) -> bool {
        !self.is_current || !proposal.fits(thread)
    }

    /// Whether the answer is shown: as long as somebody waits here, or until the user has
    /// answered this very comment. Otherwise an answer to one comment below the pull request
    /// would take away those for all others, before the user has read them.
    fn has_place(self, posted: Posted, thread: &Thread) -> bool {
        thread.waits_for_author()
            || (posted.is_unnamed(thread)
                && self
                    .to(thread)
                    .is_some_and(|one| one.what != Proposed::Nothing))
    }

    /// Whether the user can still want to read the answer, so the conversation stays unfolded.
    pub fn is_left(self, posted: Posted, thread: &Thread) -> bool {
        self.has_place(posted, thread) && self.to(thread).is_some_and(|one| !one.is_away)
    }

    /// Above all comments. Without a place for any of them, there is nothing to say.
    pub fn draw(self, doc: &mut Doc, posted: Posted, context: &Context) {
        let mut threads = posted.talk.threads.iter();
        if !threads.any(|thread| self.has_place(posted, thread)) {
            return;
        }
        let said = &self.known.said;
        doc.part("answers");
        doc.heading(
            &format!("Answers from {}", clean(&self.known.by)),
            &format!("{}, only you see this", ago(context.now, self.known.at)),
        );
        if !self.is_current {
            doc.wrapped(Span::raw(""), NEW_COMMITS, doc.theme.warning());
        }
        doc.prose_note(WHAT_THEY_ARE);
        let missing = said.gaps.iter().filter_map(|gap| match gap {
            ReplyGap::Title => Some("the end of the title"),
            ReplyGap::Text => Some("the end of the text of the pull request"),
            ReplyGap::MoreComments => Some("some comments"),
            // It stands below its comment.
            ReplyGap::Thread(..) => None,
        });
        let mut missing: Vec<_> = missing.map(String::from).collect();
        // Somebody can wait there without a sign of it on the page.
        let is_unread =
            |gap: &&ReplyGap| matches!(gap, ReplyGap::Thread(_, ThreadGap::NewestUnread));
        let unread = said.gaps.iter().filter(is_unread).count();
        if unread > 0 {
            let where_ = count(unread, "conversation", "conversations");
            missing.push(format!("the newest remarks in {where_}"));
        }
        if !missing.is_empty() {
            doc.prose_note(&format!("It didn't get: {}.", missing.join(", ")));
        }
        match said.made_up {
            0 => {}
            1 => doc.prose_note(ONE_MADE_UP),
            some => doc.prose_note(&format!(
                "{some} more answers were about comments that it didn't get, so they aren't here."
            )),
        }
        doc.gap();
    }

    /// Below what was said in a conversation.
    pub fn draw_below(self, doc: &mut Doc, posted: Posted, thread: &Thread) {
        if !self.has_place(posted, thread) {
            // The cursor can be on an answer that has just gone.
            doc.stands_for(part(&thread.id));
            return;
        }
        doc.part(part(&thread.id));
        let proposal = self.to(thread);
        let gaps = self.gaps(thread);
        if let Some(proposal) = proposal {
            draw_proposal(doc, proposal);
            if proposal.is_away {
                return;
            }
            if !proposal.fits(thread) {
                doc.wrapped(Span::raw(INDENT), OLDER, doc.theme.warning());
            }
        } else if gaps.is_empty() {
            doc.wrapped(Span::raw(INDENT), UNSEEN, doc.theme.dim());
        }
        if let Some(text) = missing(&gaps) {
            doc.wrapped(Span::raw(INDENT), &text, doc.theme.dim());
        }
    }

    fn gaps(self, thread: &Thread) -> Vec<ThreadGap> {
        let all = self.known.said.gaps.iter();
        let its = all.filter_map(|gap| match gap {
            ReplyGap::Thread(id, gap) if *id == thread.id => Some(*gap),
            _ => None,
        });
        its.collect()
    }
}

/// The name of the rows with the answer to this conversation.
pub fn part(thread: &ThreadId) -> String {
    format!("answer {}", thread.0)
}

fn draw_proposal(doc: &mut Doc, proposal: &Proposal) {
    let (label, words) = match &proposal.what {
        Proposed::Reply(words) => ("AI draft", Some(words)),
        Proposed::Change(words) => ("The AI would change the code", Some(words)),
        Proposed::Decide(why) => ("The AI leaves this to you", Some(why)),
        Proposed::Nothing => ("The AI sees nothing to answer here", None),
    };
    if proposal.is_away {
        // It can come back, so it still has a row.
        doc.line(vec![doc.dim(format!("{INDENT}{AWAY}{label}"))]);
        return;
    }
    doc.line(vec![doc.dim(format!("{INDENT}{label}"))]);
    if let Some(words) = words {
        doc.quoted(INDENT.len(), words);
    }
}

/// What the AI didn't get of a conversation, in words.
fn missing(gaps: &[ThreadGap]) -> Option<String> {
    let parts = gaps.iter().map(|gap| match gap {
        ThreadGap::NoRoom => Err("because there was no room for it"),
        ThreadGap::NewestUnread => Err("because its newest remarks weren't read"),
        ThreadGap::WaitingRemarks => Ok("older remarks that wait"),
        ThreadGap::OlderRemarks => Ok("older remarks that don't wait"),
        ThreadGap::OtherComments => Ok("other comments below the pull request"),
        ThreadGap::LongRemark => Ok("the end of a remark"),
        ThreadGap::Lines => Ok("some of the lines"),
        ThreadGap::PrivateLines => Ok("the lines, which look like a key or a login"),
    });
    match parts.collect::<Result<Vec<_>, _>>() {
        Err(why) => Some(format!("The AI didn't get this comment, {why}.")),
        Ok(parts) if parts.is_empty() => None,
        Ok(parts) => Some(format!("The AI didn't get: {}.", parts.join(", "))),
    }
}
