//! The comments of AIs, and the findings of our own reviewer.

use serde_json::{Value, json};

use super::{NotTold, PointFacts, Texts, is_small, needs_code};
use crate::domain::proof::CriterionId;
use crate::domain::review::{
    About, AiFinding, Decision, LONGEST_COMMENT, PlaceFound, ReviewAnswer, Said,
};
use crate::domain::trial::TrialFinding;
use crate::domain::work::{FindingId, Noted, Open, Picked};
use crate::domain::{Remark, RemarkId, Sha, Side, TalkAnswers};

/// In characters. A longer one is hardly about one thing.
const LONGEST: usize = LONGEST_COMMENT;
/// The newest ones say how it stands.
const MOST_REPLIES: usize = 5;
/// In characters.
const LONGEST_REPLY: usize = 1_000;
/// In characters. The agent has the file, so it only has to find the place.
const LONGEST_CODE: usize = 1_000;
const OLD_PLACE: &str = "The lines may have changed since, so the place may be another one";

/// Which comments come first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Rank {
    Wanted,
    /// Of our own reviewer, which knows the story.
    Finding,
    Remark,
    /// A finding for which nobody would start an agent.
    Small,
    /// A part of the change that the story doesn't need. Nobody would start an agent for it
    /// alone either, and what is wrong comes first.
    Needless,
}

pub(super) struct Comment {
    pub rank: Rank,
    /// Without its number.
    data: Value,
}

impl Comment {
    fn new(rank: Rank, mut data: Value) -> Self {
        match rank {
            Rank::Wanted => data["user_wants"] = true.into(),
            Rank::Small => data["small"] = true.into(),
            // Taking it out can be more than a small change.
            Rank::Finding | Rank::Remark | Rank::Needless => {}
        }
        Self { rank, data }
    }

    /// In bytes, about as it is sent.
    pub fn size(&self) -> usize {
        self.data.to_string().len()
    }

    pub fn told(&self, number: u64) -> Value {
        let mut told = self.data.clone();
        told["number"] = number.into();
        told
    }
}

pub(super) fn finding(
    id: &FindingId,
    known: &PointFacts,
    texts: &Texts,
) -> Result<Comment, NotTold> {
    if id.is_of_trial() {
        return tried(id, known, texts);
    }
    let (finding, review) = open_finding(id, known)?;
    if needs_code(finding) {
        Ok(told_finding(finding, review, known, texts))
    } else {
        Err(NotTold::Description)
    }
}

/// What the app has shown when an agent tried it.
fn tried(id: &FindingId, known: &PointFacts, texts: &Texts) -> Result<Comment, NotTold> {
    let trial = known.trial.filter(|trial| trial.commit == *known.head);
    let trial = trial.ok_or(NotTold::NotRead)?;
    let mut all = trial.findings.iter();
    let one = all.find(|one| one.finding.id == *id);
    let one = one.ok_or(NotTold::NotRead)?;
    if one.finding.starts_round() {
        let data = of_trial(one, &trial.commit, known, texts);
        Ok(Comment::new(rank_of(&one.finding), data))
    } else {
        Err(NotTold::Settled)
    }
}

fn of_trial(one: &TrialFinding, tried: &Sha, known: &PointFacts, texts: &Texts) -> Value {
    let mut data = of_finding(&one.finding, tried, known, texts);
    data["steps"] = texts.lines(one.steps.iter().map(Said::as_str)).into();
    if let Some(output) = &one.output {
        data["output"] = texts.line(output.as_str()).into();
    }
    if let Some(picture) = &one.picture {
        data["picture"] = picture.as_str().into();
    }
    data
}

fn rank_of(finding: &AiFinding) -> Rank {
    if finding.decision == Some(Decision::Wants) {
        Rank::Wanted
    } else {
        Rank::Finding
    }
}

fn open_finding<'a>(
    id: &FindingId,
    known: &PointFacts<'a>,
) -> Result<(&'a AiFinding, &'a ReviewAnswer), NotTold> {
    let review = known.review.ok_or(NotTold::NotRead)?;
    let open = review.open_for(known.head).ok_or(NotTold::NotRead)?;
    let mut all = review.findings.iter();
    let finding = all.find(|one| one.id == *id).ok_or(NotTold::NotRead)?;
    if open.contains(id) {
        Ok((finding, review))
    } else {
        Err(NotTold::Settled)
    }
}

fn told_finding(
    finding: &AiFinding,
    review: &ReviewAnswer,
    known: &PointFacts,
    texts: &Texts,
) -> Comment {
    let data = of_finding(finding, &review.commit, known, texts);
    Comment::new(rank_of(finding), data)
}

/// The open findings among these points that only other words can settle, and the small ones
/// of that kind.
pub(super) fn about_words(
    told: &[Open],
    known: &PointFacts,
    texts: &Texts,
) -> Vec<(Open, Comment)> {
    let open = told.iter().filter_map(|point| {
        let Open::Finding(id) = point else {
            return None;
        };
        let (finding, review) = open_finding(id, known).ok()?;
        let comment = || told_finding(finding, review, known, texts);
        (!needs_code(finding)).then(|| (point.clone(), comment()))
    });
    let mut all: Vec<(Open, Comment)> = open.collect();
    if !all.is_empty() {
        all.extend(small(known, texts, |one| !needs_code(one)));
    }
    all
}

/// The small ones that need a change of the code, also those of the newest trial.
pub(super) fn small_in_code(known: &PointFacts, texts: &Texts) -> Vec<(Open, Comment)> {
    let mut all = small(known, texts, needs_code);
    all.extend(small_of_trial(known, texts));
    all
}

fn small_of_trial(known: &PointFacts, texts: &Texts) -> Vec<(Open, Comment)> {
    let trial = known.trial.filter(|trial| trial.commit == *known.head);
    let Some(trial) = trial else {
        return Vec::new();
    };
    let small = trial.findings.iter().filter(|one| is_small(&one.finding));
    let told = small.map(|one| {
        let data = of_trial(one, &trial.commit, known, texts);
        let point = Open::Finding(one.finding.id.clone());
        (point, Comment::new(Rank::Small, data))
    });
    told.collect()
}

/// The small findings of the newest review that `is_meant` takes.
fn small(
    known: &PointFacts,
    texts: &Texts,
    is_meant: fn(&AiFinding) -> bool,
) -> Vec<(Open, Comment)> {
    let review = known.review.filter(|review| review.commit == *known.head);
    let Some(review) = review else {
        return Vec::new();
    };
    let may_go = |one: &&AiFinding| known.is_all_told || one.about != About::NotNeeded;
    let small = (review.findings.iter()).filter(|one| is_small(one) && is_meant(one));
    let small = small.filter(may_go);
    let told = small.map(|one| {
        let data = of_finding(one, &review.commit, known, texts);
        let rank = if one.about == About::NotNeeded {
            Rank::Needless
        } else {
            Rank::Small
        };
        let comment = Comment::new(rank, data);
        (Open::Finding(one.id.clone()), comment)
    });
    told.collect()
}

fn of_finding(finding: &AiFinding, looked_at: &Sha, known: &PointFacts, texts: &Texts) -> Value {
    let mut data = json!({ "text": texts.line(finding.words.as_str()) });
    if finding.about == About::NotNeeded {
        data["not_needed"] = true.into();
    }
    if let Some(more) = &finding.more {
        data["added"] = texts.line(more.as_str()).into();
    }
    if let Some(criterion) = criterion(finding, known.criteria, texts) {
        data["criterion"] = texts.start_of_line(&criterion, LONGEST).into();
    }
    if let Some(place) = &finding.place {
        add_place(&mut data, &place.path, place.line, texts);
        let note = match place.found {
            PlaceFound::Yes => None,
            PlaceFound::NoFile => Some("The pull request doesn't change such a file"),
            PlaceFound::NoLine => Some("The file has no such line"),
            PlaceFound::Unread => Some("Nobody could look whether the file has this line"),
        };
        // The newest review was unsure about it, so the place is an older one.
        let is_old = finding.seen != *looked_at;
        let notes: Vec<_> = note
            .into_iter()
            .chain(is_old.then_some(OLD_PLACE))
            .collect();
        if !notes.is_empty() {
            data["note"] = notes.join(". ").into();
        }
    }
    data
}

/// The words of the criterion that isn't met because of it. A key can go through several.
fn criterion(finding: &AiFinding, criteria: &[String], texts: &Texts) -> Option<String> {
    let id = finding.criterion.as_ref()?;
    let mut all = criteria.iter();
    let place = all.position(|text| CriterionId::of(text) == *id)?;
    Some(texts.hiding.one_of(criteria, place))
}

/// `answers` are those in the same talk.
pub(super) fn remark(
    id: &RemarkId,
    known: &PointFacts,
    answers: Option<&TalkAnswers>,
    texts: &Texts,
) -> Result<Comment, NotTold> {
    let threads = known.talk.iter().flat_map(|talk| &talk.threads);
    let mut all = threads.flat_map(|thread| thread.remarks.iter().map(move |one| (thread, one)));
    let (thread, remark) = all.find(|(_, one)| one.id == *id).ok_or(NotTold::NotRead)?;
    if !remark.from_ai {
        return Err(NotTold::Colleague);
    }
    if remark.is_settled() {
        return Err(NotTold::Settled);
    }
    let (text, is_whole) = texts.start(&remark.text, LONGEST);
    if text.trim().is_empty() {
        return Err(NotTold::NotRead);
    }
    let mut data = with_text(&text, is_whole && !remark.is_cut);
    if let Some(answers) = answers {
        add_replies(&mut data, answers, remark, texts);
    }
    if let Some(place) = &thread.place {
        add_place(&mut data, &place.path, place.line, texts);
        if thread.is_outdated {
            data["note"] = OLD_PLACE.into();
        }
    }
    let rank = if known.wanted.contains(id) {
        Rank::Wanted
    } else {
        Rank::Remark
    };
    Ok(Comment::new(rank, data))
}

/// A comment of a person that the user has picked.
pub(super) fn picked(comment: &Picked, texts: &Texts) -> Value {
    let (text, is_whole) = texts.start(&comment.text, LONGEST);
    let mut data = with_text(&text, is_whole && !comment.is_cut);
    if let Some(place) = &comment.place {
        add_place(&mut data, &place.path, place.line, texts);
    }
    data
}

/// A note of the user. Nothing of its text is cut.
pub(super) fn noted(noted: &Noted, texts: &Texts) -> Value {
    let note = &noted.note;
    let mut data = json!({ "text": texts.whole(&note.body).trim_end() });
    add_place(&mut data, &note.path, Some(note.line), texts);
    if let Some(from) = note.from {
        data["from_line"] = from.into();
    }
    if note.side == Side::Old {
        data["removed"] = true.into();
    }
    // A draft of an old version doesn't know it.
    if !note.code.is_empty() {
        data["code"] = texts.start(&note.code, LONGEST_CODE).0.into();
    }
    if let Some(commit) = noted.commit.as_ref().and_then(Sha::commit) {
        data["commit"] = texts.line(&commit.0).into();
    }
    if noted.may_not_fit {
        data["may_not_fit"] = true.into();
    }
    if noted.is_wanted {
        data["user_wants"] = true.into();
    }
    data
}

fn with_text(text: &str, is_whole: bool) -> Value {
    let mut data = json!({ "text": text });
    if !is_whole {
        data["missing"] = "The end of the text is missing".into();
    }
    data
}

/// What people have answered since, which can speak against it.
fn add_replies(data: &mut Value, answers: &TalkAnswers, remark: &Remark, texts: &Texts) {
    let unread = answers.unread(&remark.id);
    if unread > 0 {
        data["unread_replies"] = unread.into();
    }
    let replies = answers.to(&remark.id).into_iter();
    let replies = replies.filter(|one| one.has_words());
    let replies = replies.map(|one| texts.start(&one.text, LONGEST_REPLY).0);
    let replies: Vec<String> = replies.collect();
    if replies.is_empty() {
        return;
    }
    let more = replies.len().saturating_sub(MOST_REPLIES);
    data["replies"] = replies[more..].to_vec().into();
    if more > 0 {
        data["more_replies"] = more.into();
    }
}

fn add_place(data: &mut Value, path: &str, line: Option<u32>, texts: &Texts) {
    data["file"] = texts.line(path).into();
    if let Some(line) = line {
        data["line"] = line.into();
    }
}
