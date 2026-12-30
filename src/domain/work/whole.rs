//! All that belongs to a question. Its words have room for the start only, and the user has
//! to know the rest before they answer.

use std::iter;

use super::agree;
use super::copilot::unclear_review;
use super::{Change, Hold, LeftOver, LeftWithout, Need, Open, Standstill};
use crate::clean::cut_after;
use crate::domain::quote::{in_quotes, without_quotes};
use crate::domain::{Readiness, ReadyAnswer};

impl Hold {
    /// The texts from outside that are a part of this question and that its words lack, or
    /// have only the beginning of.
    pub fn unsaid(&self) -> Vec<String> {
        match self {
            Self::Needs(need) => unsaid(texts(need), &need.to_string()),
            _ => Vec::new(),
        }
    }

    /// All that is open, each in a few words of ours, if the question doesn't name all of it.
    /// What the user wants in their own words is in [`Hold::unsaid`].
    pub fn details(&self) -> Vec<String> {
        let Self::Needs(need) = self else {
            return Vec::new();
        };
        let all = match need {
            // The question says it in better words.
            Need::Unproven(gaps) if unclear_review(gaps).is_some() => Vec::new(),
            Need::Unproven(gaps) => gaps.iter().map(ToString::to_string).collect(),
            Need::NotFinished { left, points } => details(left, points),
            Need::RoundsUsed(open) | Need::NotCleanWithTeam(open) | Need::Disputed(open) => {
                named(open.iter())
            }
            Need::NoProgress { sign, open } => {
                // The question says that this is done.
                let is_undone =
                    |open: &&Open| *sign == Standstill::Undone && matches!(open, Open::Undo { .. });
                named(open.iter().filter(|open| !is_undone(open)))
            }
            Need::CheckElsewhere { name, more, .. } if !more.is_empty() => iter::once(name)
                .chain(more)
                .map(|name| check(name))
                .collect(),
            Need::LinesLost { files, .. } => {
                let files = by_file(files).into_iter();
                files
                    .map(|(name, _)| format!("\"{}\"", without_quotes(name)))
                    .collect()
            }
            _ => Vec::new(),
        };
        unless_said(all, &need.to_string())
    }
}

impl LeftOver {
    /// The same as [`Hold::unsaid`] for what a work leaves behind.
    pub fn unsaid(&self) -> Vec<String> {
        unsaid(self.texts().collect(), &self.to_string())
    }

    /// The same as [`Hold::details`] for what a work leaves behind.
    pub fn details(&self) -> Vec<String> {
        unless_said(details(self, &[]), &self.to_string())
    }

    fn texts(&self) -> impl Iterator<Item = String> {
        wishes(&self.orders).chain(wishes(&self.done))
    }
}

fn unsaid(mut texts: Vec<String>, said: &str) -> Vec<String> {
    let is_said = |text: &String| said.contains(&format!("\"{}\"", without_quotes(text)));
    texts.retain(|text| !text.trim().is_empty() && !is_said(text));
    texts
}

fn unless_said(all: Vec<String>, said: &str) -> Vec<String> {
    if all.iter().all(|one| said.contains(one.as_str())) {
        return Vec::new();
    }
    all
}

fn texts(need: &Need) -> Vec<String> {
    match need {
        Need::StepFailed { why: text, .. }
        | Need::PriceUnknown { why: text, .. }
        | Need::Login(text)
        | Need::ReviewerLogin(text)
        | Need::GaveUp(text)
        | Need::NoTidyUp(text)
        | Need::NotChecked(text)
        | Need::ChecksNotSettled { why: text, .. }
        | Need::CheckNeedsYou(text)
        | Need::CheckElsewhere { name: text, .. } => vec![text.clone()],
        Need::NotReady(answer) => about_story(answer),
        Need::LinesLost { files, .. } => reasons(files),
        Need::ChecksOpen(list) => agree::both_sides(list),
        Need::NotReadable(parts) => vec![parts.join(", ")],
        Need::RoundsUsed(open)
        | Need::NoProgress { open, .. }
        | Need::NotCleanWithTeam(open)
        | Need::Disputed(open) => wishes(open).collect(),
        Need::NotFinished { left, points } => left.texts().chain(wishes(points)).collect(),
        Need::Stalled(_)
        | Need::ChecksUnread
        | Need::StepLimit { .. }
        | Need::UsageLimit
        | Need::StepUnclear(_)
        | Need::TestsRed
        | Need::NoChange
        | Need::WorkLimit(_)
        | Need::TokensUsed { .. }
        | Need::RerunsUsed { .. }
        | Need::MergesUsed
        | Need::ReviewsUsed
        | Need::TrialsUsed
        | Need::ForeignCommit
        | Need::PrClosed(_)
        | Need::ConflictUnclear
        | Need::Unproven(_)
        | Need::WaitedTooLong(_)
        | Need::PartDropped { .. }
        | Need::PartGone { .. }
        // The page has them with what the agent says.
        | Need::NotesRefused(_) => Vec::new(),
    }
}

/// Why the agent has left these files without something of the main branch. A single one needs
/// no name, because the question has it.
fn reasons(left: &[LeftWithout]) -> Vec<String> {
    let files = by_file(left);
    let is_only = files.len() == 1;
    let named = |(name, reasons): (&str, Vec<&str>)| {
        let named = reasons.into_iter().map(|reason| {
            if is_only {
                reason.to_owned()
            } else {
                format!("{name}: {reason}")
            }
        });
        named.collect::<Vec<_>>()
    };
    files.into_iter().flat_map(named).collect()
}

/// Each file once, with all that the agent has said about it. One file can lack lines and have
/// others that neither side has.
pub(super) fn by_file(left: &[LeftWithout]) -> Vec<(&str, Vec<&str>)> {
    let mut files: Vec<(&str, Vec<&str>)> = Vec::new();
    for one in left {
        let name = one.file.name.as_str();
        let known = files.iter().position(|(known, _)| *known == name);
        let at = known.unwrap_or_else(|| {
            files.push((name, Vec::new()));
            files.len() - 1
        });
        let reasons = &mut files[at].1;
        reasons.extend(one.reason.as_deref().filter(|new| !reasons.contains(new)));
    }
    files
}

/// Why the story isn't ready, and then the questions.
fn about_story(answer: &ReadyAnswer) -> Vec<String> {
    let why = match &answer.readiness {
        Readiness::Unclear(why) | Readiness::TooBig(why) => Some(why),
        Readiness::Unknown | Readiness::Ready => None,
    };
    why.into_iter().chain(&answer.questions).cloned().collect()
}

/// What the user wants of these points, in their words or in those that they picked.
fn wishes(points: &[Open]) -> impl Iterator<Item = String> {
    points.iter().filter_map(|point| match point {
        Open::Wish { text, .. } => Some(text.clone()),
        Open::Picked { comment, .. } => Some(comment.text.clone()),
        Open::Noted { note, .. } => Some(note.in_words()),
        _ => None,
    })
}

fn details(left: &LeftOver, points: &[Open]) -> Vec<String> {
    let mut all = named(left.orders.iter().chain(points).chain(&left.done));
    let commit = left.commit.as_ref();
    all.extend(commit.map(|commit| format!("the commit \"{}\"", without_quotes(&commit.0))));
    all.extend((left.change == Change::Yes).then(|| "uncommitted changes".into()));
    all
}

/// In characters, of what the user wants.
const LONGEST_WISH: usize = 100;
/// Of what an agent had to settle, so many checks and so many wishes are named. A change can
/// break every check of a big repo.
const MOST_NAMED: usize = 3;

/// What an agent had to settle: these points, and our own tests if they had failed. Short, and
/// safe to show.
pub fn in_few_words(points: &[Open], had_failed_tests: bool) -> Vec<String> {
    let wishes = points.iter().filter_map(|point| match point {
        Open::Wish { text, .. } => Some(your_words(text)),
        _ => None,
    });
    let mut all: Vec<String> = wishes.collect();
    if all.len() > MOST_NAMED + 1 {
        let more = all.split_off(MOST_NAMED).len();
        all.push(format!("{more} more things that you told it"));
    }
    all.extend(had_failed_tests.then(|| "the tests that failed".into()));
    let checks = points.iter().filter_map(|point| match point {
        Open::Check { name, .. } => Some(in_quotes(name)),
        _ => None,
    });
    let checks: Vec<String> = checks.collect();
    all.extend(match &checks[..] {
        [] => None,
        [only] => Some(format!("the check {only}")),
        [first @ .., last] if first.len() <= MOST_NAMED => {
            Some(format!("the checks {} and {last}", first.join(", ")))
        }
        many => {
            let (named, rest) = many.split_at(MOST_NAMED);
            let named = named.join(", ");
            Some(format!("the checks {named} and {} more", rest.len()))
        }
    });
    let others = points.iter();
    all.extend(named(
        others.filter(|point| !matches!(point, Open::Check { .. })),
    ));
    all
}

fn your_words(text: &str) -> String {
    let text = cut_after(&without_quotes(text), LONGEST_WISH);
    format!("your words \"{text}\"")
}

fn check(name: &str) -> String {
    format!("the check \"{}\"", without_quotes(name))
}

/// The checks by their names. Of the others only an ID is known here, so they are counted.
fn named<'a>(points: impl Iterator<Item = &'a Open>) -> Vec<String> {
    let points: Vec<&Open> = points.collect();
    let checks = points.iter().filter_map(|point| match point {
        Open::Check { name, .. } => Some(check(name)),
        _ => None,
    });
    let count = |is_it: fn(&Open) -> bool, one: &str, more: &str| match points
        .iter()
        .filter(|point| is_it(point))
        .count()
    {
        0 => None,
        1 => Some(one.to_owned()),
        number => Some(more.replace("{}", &number.to_string())),
    };
    let others = [
        count(
            |open| matches!(open, Open::Undo { .. }),
            "undoing a weakened check",
            "undoing {} weakened checks",
        ),
        count(
            |open| matches!(open, Open::Weakened(_)),
            "a weakened check",
            "{} weakened checks",
        ),
        count(
            |open| matches!(open, Open::Remark(_)),
            "a comment of an AI",
            "{} comments of AIs",
        ),
        count(
            |open| matches!(open, Open::Finding(id) if !id.is_of_trial()),
            "a finding of our review",
            "{} findings of our review",
        ),
        count(
            |open| matches!(open, Open::Finding(id) if id.is_of_trial()),
            "a finding from trying the app",
            "{} findings from trying the app",
        ),
        count(
            |open| matches!(open, Open::Conflict(_)),
            "a conflict",
            "{} conflicts",
        ),
        count(
            |open| matches!(open, Open::Lost(_)),
            "a file that lacks something of the main branch",
            "{} files that lack something of the main branch",
        ),
        count(
            |open| matches!(open, Open::Picked { .. }),
            "a comment that you picked",
            "{} comments that you picked",
        ),
        count(
            |open| matches!(open, Open::Noted { .. }),
            "a note of yours on a line",
            "{} notes of yours on lines",
        ),
    ];
    checks.chain(others.into_iter().flatten()).collect()
}
