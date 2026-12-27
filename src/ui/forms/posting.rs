//! What an agent has said about the comment of an AI, as an answer that the user can post on
//! GitHub. It stays on this computer until they do that.

use crate::clean::{clean, clean_draft};
use crate::domain::{Answered, Person, Remark, Sha, Talk, Thread, ThreadKind, in_quotes};

/// The answer to this remark as GitHub would get it. `None` if there is none of an agent, or if
/// the user has posted it already.
pub fn answer_to(
    remark: &Remark,
    thread: &Thread,
    talk: &Talk,
    me: Option<&Person>,
) -> Option<String> {
    let answer = said_by_agent(remark)?;
    let has_thread = thread.kind == ThreadKind::Lines;
    let text = if has_thread {
        answer
    } else {
        // In code, GitHub tells nobody that their name is in it.
        let about = in_quotes(&clean(&remark.text)).replace('`', "'");
        format!("About `{}`:\n\n{answer}", about.trim_matches('"'))
    };
    let is_posted = |one: &Remark| {
        let is_mine = me.is_some_and(|me| me.id == one.author.id);
        is_mine && one.text.split_whitespace().eq(text.split_whitespace())
    };
    let is_beside = |other: &&Thread| {
        if has_thread {
            other.id == thread.id
        } else {
            other.kind != ThreadKind::Lines
        }
    };
    let mut others = talk.threads.iter().filter(is_beside);
    let is_there = others.any(|other| other.remarks.iter().any(is_posted));
    (!is_there).then_some(text)
}

fn said_by_agent(remark: &Remark) -> Option<String> {
    let text = match remark.answer.as_ref().filter(|_| remark.by_agent)? {
        Answered::Rejected(why) => clean_draft(why).trim().to_owned(),
        // Others can only look at a commit that the branch has.
        Answered::Fixed {
            commit,
            in_branch: Some(true),
        } => format!("Fixed in {}.", short(commit)),
        Answered::Fixed { .. } | Answered::Resolved | Answered::Seen => return None,
    };
    (!text.is_empty()).then_some(text)
}

fn short(commit: &Sha) -> String {
    clean(&commit.0).chars().take(7).collect()
}
