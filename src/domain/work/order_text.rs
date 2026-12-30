//! What the agent that wrote the code is told about the open points of its pull
//! request, and what its answers mean.
//!
//! Only `explains` and `task` of a [`FixOrder`] are instructions, and all of
//! these words are ours. Logs, comments and names come from other people, from
//! programs and from AIs, so they are in `data`, where an agent looks at them
//! and never obeys them.
//!
//! A comment that a colleague wrote is never in an order, not even next to one of
//! an AI. But whoever may write to a repository can change the comment of an AI on
//! GitHub. This part doesn't look at that: the engine leaves such a comment out until
//! the user has read it. See [`Remark::edited_by`](crate::domain::Remark::edited_by).
//!
//! An answer settles little. [`Settled::Fixed`] and [`Settled::Rejected`] are
//! claims until the next review, and a point without an answer stays open.
//! That no finding is open doesn't mean that nothing is left: see
//! [`ReviewAnswer::open_for`].

mod answers;
mod checks;
mod comments;
mod log;
mod lost;
#[cfg(test)]
mod tests;
mod words;

use std::collections::HashSet;

use serde_json::{Map, Value, json};

use super::{LostChange, LostInMerge, Open};
use crate::clean::{clean, clean_code_line, clean_lines, cut_after};
use crate::domain::pr_text::{Gaps, Hiding, KnownLogins};
use crate::domain::review::{About, AiFinding, FindingState, ReviewAnswer, Weight};
use crate::domain::trial::TrialAnswer;
use crate::domain::{Failure, Log, RemarkId, Sha, Talk};

pub use answers::{FixAnswers, NoAnswers, answers_shape, read_answers, settle_findings};
use checks::FailedCheck;
pub use checks::MOST_JOBS;
use comments::Comment;
pub use words::NO_ANSWERS;

/// An agent does better with a few comments at a time. The rest stays open and
/// comes with the next round.
const MOST_COMMENTS: usize = 50;
/// In bytes, of all comments in one order. With more, an agent loses sight of the
/// first ones.
const MOST_OF_COMMENTS: usize = 64 * 1024;
/// The rest comes with the next round too.
pub const MOST_CHECKS: usize = 50;
/// Of the files that a merge has left without something of the main branch.
const MOST_LOST: usize = 50;
/// Of the files in conflict. Most of the others have marks that an agent can look for.
const MOST_FILES: usize = 200;

/// The part of the data with lines that the agent looks for in its files. What only looks like a
/// secret stays in them: the agent has the file, and it could write the mark into it.
pub const LOST_PART: &str = "lost_in_merge";

/// What the engine has read about the points.
#[derive(Clone, Copy)]
pub struct PointFacts<'a> {
    /// The commit that the checks and the review are about.
    pub head: &'a Sha,
    /// Why runs failed at their newest attempt, by the ID of the run.
    pub failures: &'a [(u64, Failure)],
    /// The whole logs of the steps that failed, by the ID of the job. A [`Failure`]
    /// has only a few lines near the error, and of many failed jobs only the first
    /// ones have any, but an agent gets up to 200. So read each log by itself. A job
    /// that isn't here is told with the few lines, and that they are few.
    pub logs: &'a [(u64, Log)],
    /// Where checks that aren't runs of GitHub Actions say more. See [`page_of`](super::page_of).
    pub pages: &'a [(Open, String)],
    /// `None` if nobody could read it.
    pub talk: Option<&'a Talk>,
    /// The newest review of our own.
    pub review: Option<&'a ReviewAnswer>,
    /// The newest trial of the app.
    pub trial: Option<&'a TrialAnswer>,
    /// The comments of other AIs that the user wants to be fixed.
    pub wanted: &'a [RemarkId],
    /// Whether the agent hears all that the user has ever asked for, so that it can tell what
    /// they want. Otherwise it isn't told what the story doesn't need, or it could take out
    /// what they have ordered.
    pub is_all_told: bool,
    /// The criteria that the reviewer got.
    pub criteria: &'a [String],
    /// What the merge in the folder lacks of the main branch now.
    pub lost: &'a LostInMerge,
    /// Blanks the secrets that cruisectl knows. Those that only look like one are
    /// hidden here. Every text goes through both
    /// before it is cut here, so that no half of one is left. Whoever has cut a
    /// text before has to do the same.
    pub hide: &'a dyn Fn(&str) -> String,
}

/// It holds confidential text, so it has no `Debug`.
#[derive(Clone, PartialEq)]
pub struct FixOrder {
    /// Empty if there is nothing to tell. Then don't start an agent for it.
    pub data: Map<String, Value>,
    /// What each part of `data` is, one line for each.
    pub explains: String,
    /// What to do about them, and how to answer.
    pub task: String,
    /// The comments, the notes of the user and the files that the agent has to answer, by their
    /// number in the order, from 1. [`read_answers`] needs them.
    pub asked: Vec<Open>,
    /// The points that aren't in the order. They stay open.
    pub not_told: Vec<(Open, NotTold)>,
    /// What was hidden in the data.
    pub gaps: Gaps,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotTold {
    /// Nobody has read what it says, or it isn't there any more.
    NotRead,
    /// The agent has nothing to do about it. That doesn't mean that all is well with
    /// it: it can wait for the next review, or for the user to decide who is right.
    Settled,
    /// A colleague wrote it. Only the user can answer.
    Colleague,
    /// Only the title or the description of the pull request is wrong. See [`needs_code`].
    Description,
    /// GitHub sees a conflict, but the merge hasn't begun, so nothing is there to
    /// solve. Merge the main branch first.
    NotMerged,
    /// There are too many for one round.
    TooMany,
    /// A check that isn't a run of GitHub Actions, and there is nothing else to do.
    NoLog,
    /// An order of the user or a weakened check. This order doesn't tell those.
    Elsewhere,
}

/// The order for the points that the agent is told about. Take them from
/// `before.told` of the step, so that the answers fit.
///
/// The small findings of our reviewer go along if there is anything to do at all. Nobody
/// starts an agent for them alone.
pub fn fix_order(told: &[Open], known: &PointFacts) -> FixOrder {
    let texts = Texts::new(known.hide);
    let answers = known.talk.map(Talk::answers);
    let mut not_told = Vec::new();
    let mut comments = Vec::new();
    let mut checks = Vec::new();
    let mut files: Vec<&str> = Vec::new();
    let mut named = HashSet::new();
    let mut unmerged = None;
    let mut picked: Vec<Value> = Vec::new();
    let mut noted: Vec<(Open, Value)> = Vec::new();
    let mut lost: Vec<(Open, &LostChange)> = Vec::new();
    let is_new = |(index, point): &(usize, &Open)| !told[..*index].contains(point);
    for (_, point) in told.iter().enumerate().filter(is_new) {
        let comment = match point {
            Open::Check { .. } if checks.len() == MOST_CHECKS => Err(NotTold::TooMany),
            Open::Check { name, run, job } => {
                let mut pages = known.pages.iter();
                let page = pages.find(|(its, _)| its == point);
                checks.push(FailedCheck {
                    name,
                    run: *run,
                    job: *job,
                    page: page.map(|(_, page)| page.as_str()),
                });
                continue;
            }
            Open::Conflict(some) => {
                if some.is_empty() {
                    unmerged = Some(point);
                }
                let some = some.iter().map(String::as_str);
                files.extend(some.filter(|file| named.insert(*file)));
                continue;
            }
            Open::Finding(id) => comments::finding(id, known, &texts),
            Open::Remark(id) => comments::remark(id, known, answers.as_ref(), &texts),
            Open::Picked { comment, .. } => {
                picked.push(comments::picked(comment, &texts));
                continue;
            }
            Open::Noted { note, .. } => {
                noted.push((point.clone(), comments::noted(note, &texts)));
                continue;
            }
            Open::Lost(_) if lost.len() == MOST_LOST => Err(NotTold::TooMany),
            Open::Lost(file) => {
                if let Some(change) = lost::of(file, told, &lost, &known.lost.changes) {
                    lost.push((Open::Lost(change.file.clone()), change));
                    continue;
                }
                Err(NotTold::Settled)
            }
            Open::Wish { .. } | Open::Undo { .. } | Open::Weakened(_) => Err(NotTold::Elsewhere),
        };
        match comment {
            Ok(comment) => comments.push((point.clone(), comment)),
            Err(why) => not_told.push((point.clone(), why)),
        }
    }
    let has_orders = told.iter().any(|point| point.order().is_some());
    let has_run = checks.iter().any(|check| check.run.is_some());
    if has_orders || has_run || !(comments.is_empty() && files.is_empty() && lost.is_empty()) {
        comments.extend(comments::small_in_code(known, &texts));
    } else {
        // An agent could only guess why these failed.
        let checks = checks.drain(..).map(|check| check.as_point());
        not_told.extend(checks.map(|point| (point, NotTold::NoLog)));
    }
    comments.sort_by_key(|(_, comment)| comment.rank);
    let later = comments.split_off(fitting(&comments)).into_iter();
    let later = later.filter(|(point, _)| told.contains(point));
    not_told.extend(later.map(|(point, _)| (point, NotTold::TooMany)));

    let mut order = Writer::default();
    if !checks.is_empty() {
        let checks = checks::told(&checks, known, &texts);
        order.add("failed_checks", checks, words::CHECKS, words::FIX_CHECKS);
    }
    if !comments.is_empty() {
        let all = numbered(&comments);
        order.add("comments", all, words::COMMENTS, words::FIX_COMMENTS);
    }
    if !picked.is_empty() {
        order.add("picked_comments", picked, words::PICKED, words::FIX_PICKED);
    }
    let mut asked: Vec<Open> = comments.into_iter().map(|(point, _)| point).collect();
    let has_others = !(asked.is_empty() && lost.is_empty());
    let has_notes = !noted.is_empty();
    asked.extend(order.add_notes(noted, asked.len() + 1));
    if !files.is_empty() {
        let files = conflicts(&files, &texts);
        order.add("conflicts", files, words::CONFLICTS, words::FIX_CONFLICTS);
    } else if let Some(point) = unmerged {
        not_told.push((point.clone(), NotTold::NotMerged));
    }
    if !lost.is_empty() {
        let all = lost::all(asked.len(), &lost, known.lost.main.as_ref(), &texts);
        order.add(LOST_PART, all, words::LOST, words::FIX_LOST);
        asked.extend(lost.into_iter().map(|(point, _)| point));
    }
    let answers = how_to_answer(has_others, has_notes);
    order.end(answers, asked, not_told, texts.hiding.gaps())
}

fn how_to_answer(has_others: bool, has_notes: bool) -> impl Iterator<Item = &'static str> {
    let has_nothing = !has_others && !has_notes;
    let answers = [
        has_others.then_some(words::ANSWERS),
        has_notes.then_some(words::NOTED_ANSWERS),
        has_nothing.then_some(words::NO_ANSWERS),
    ];
    answers.into_iter().flatten()
}

/// The order for findings that are only about the title or the description of the pull request,
/// for an agent that writes the description anew and changes no file. The small ones go along,
/// and what is too much for one order stays open.
pub fn words_order(told: &[Open], known: &PointFacts) -> FixOrder {
    let texts = Texts::new(known.hide);
    let mut comments = comments::about_words(told, known, &texts);
    comments.sort_by_key(|(_, comment)| comment.rank);
    comments.truncate(fitting(&comments));
    let mut order = Writer::default();
    if !comments.is_empty() {
        let all = numbered(&comments);
        order.add("comments", all, words::COMMENTS, words::FIX_WORDS);
    }
    let asked = comments.into_iter().map(|(point, _)| point);
    let answers = [words::ANSWERS].into_iter();
    order.end(answers, asked.collect(), Vec::new(), texts.hiding.gaps())
}

/// The order for the user's notes on lines while nothing is on GitHub yet. It goes along with
/// the task of the step, and doesn't say what that is.
pub fn notes_order(told: &[Open], hide: &dyn Fn(&str) -> String) -> FixOrder {
    let texts = Texts::new(hide);
    let mut noted: Vec<(Open, Value)> = Vec::new();
    for point in told {
        if let Open::Noted { note, .. } = point
            && !noted.iter().any(|(known, _)| known == point)
        {
            noted.push((point.clone(), comments::noted(note, &texts)));
        }
    }
    let mut order = Writer::default();
    let asked = order.add_notes(noted, 1);
    if !asked.is_empty() {
        order.tasks.push(words::NOTED_ANSWERS);
    }
    FixOrder {
        data: order.data,
        explains: order.explains,
        task: order.tasks.join("\n\n"),
        asked,
        not_told: Vec::new(),
        gaps: texts.hiding.gaps(),
    }
}

fn numbered(comments: &[(Open, Comment)]) -> Value {
    let all = (1_u64..).zip(comments);
    all.map(|(number, (_, comment))| comment.told(number))
        .collect()
}

/// How many of the comments fit into one order. The first one always does, since
/// otherwise nobody would ever be told of it.
fn fitting(comments: &[(Open, Comment)]) -> usize {
    let mut size = 0;
    let fits = comments.iter().take(MOST_COMMENTS).take_while(|(_, one)| {
        size += one.size();
        size <= MOST_OF_COMMENTS
    });
    comments.len().min(fits.count().max(1))
}

/// Whether the files have to change because of a finding. One that is only about
/// the title or the description of the pull request is for the step that writes
/// them: the writer of the code can't change them. If a criterion isn't met
/// because of it, better words alone don't help.
pub fn needs_code(finding: &AiFinding) -> bool {
    matches!(finding.about, About::Code | About::NotNeeded) || finding.criterion.is_some()
}

/// Whether it is open and matters so little that no round begins for it.
fn is_small(finding: &AiFinding) -> bool {
    let is_open = matches!(finding.state, FindingState::Open | FindingState::Fixed(_));
    is_open && finding.weight == Weight::Low && finding.decision.is_none()
}

fn conflicts(files: &[&str], texts: &Texts) -> Value {
    let named = files.iter().take(MOST_FILES).map(|file| texts.line(file));
    let mut told = json!({ "files": named.collect::<Vec<_>>() });
    if files.len() > MOST_FILES {
        told["more"] = (files.len() - MOST_FILES).into();
    }
    told
}

#[derive(Default)]
struct Writer {
    data: Map<String, Value>,
    explains: String,
    tasks: Vec<&'static str>,
}

impl Writer {
    fn add(&mut self, name: &str, value: impl Into<Value>, explains: &str, task: &'static str) {
        self.data.insert(name.into(), value.into());
        self.explains.push_str(explains);
        self.tasks.push(task);
    }

    /// The answers name them by one count with the comments, which goes on at `first`. Gives
    /// back their points in that order.
    fn add_notes(&mut self, noted: Vec<(Open, Value)>, first: usize) -> Vec<Open> {
        if noted.is_empty() {
            return Vec::new();
        }
        let (points, noted): (Vec<Open>, Vec<Value>) = noted.into_iter().unzip();
        let numbered = (first..).zip(noted).map(|(number, mut note)| {
            note["number"] = number.into();
            note
        });
        let noted: Vec<Value> = numbered.collect();
        self.add("line_comments", noted, words::NOTED, words::FIX_NOTED);
        points
    }

    /// `answers` is how to answer, if there is anything to do.
    fn end(
        mut self,
        answers: impl Iterator<Item = &'static str>,
        asked: Vec<Open>,
        not_told: Vec<(Open, NotTold)>,
        gaps: Gaps,
    ) -> FixOrder {
        if !self.tasks.is_empty() {
            self.tasks.insert(0, words::TASK);
            self.tasks.extend(answers);
        }
        FixOrder {
            data: self.data,
            explains: self.explains,
            task: self.tasks.join("\n\n"),
            asked,
            not_told,
            gaps,
        }
    }
}

/// Makes text from outside fit for an order.
struct Texts<'a> {
    hide: &'a dyn Fn(&str) -> String,
    /// For what only looks like a secret.
    hiding: Hiding,
}

impl<'a> Texts<'a> {
    fn new(hide: &'a dyn Fn(&str) -> String) -> Self {
        Self {
            hide,
            // They are hidden with `hide`.
            hiding: Hiding::new(&KnownLogins::none()),
        }
    }

    /// Without signs that nobody sees and without secrets, also those that only look like
    /// one. Lines and tabs stay, since they matter in code.
    fn whole(&self, text: &str) -> String {
        self.hiding.safe(&self.without_known(text))
    }

    fn without_known(&self, text: &str) -> String {
        let parts = text.split('\t').map(clean_lines);
        (self.hide)(&parts.collect::<Vec<_>>().join("\t"))
    }

    /// A line that the agent looks for in a file, with a name for each sign that nobody sees. A
    /// secret that such a sign splits is still one, so there they go. See [`LOST_PART`].
    fn code(&self, line: &str) -> String {
        let (whole, hidden) = (
            line.split('\t').map(clean).collect::<Vec<_>>(),
            self.without_known(line),
        );
        if hidden == whole.join("\t") {
            clean_code_line(line)
        } else {
            hidden
        }
    }

    fn line(&self, text: &str) -> String {
        self.hiding
            .safe(&(self.hide)(&clean(text)))
            .trim()
            .to_owned()
    }

    /// The same for lines that stand below each other, since a key can go through several.
    fn lines<'b>(&self, all: impl Iterator<Item = &'b str>) -> Vec<String> {
        let known: Vec<String> = all.map(|text| (self.hide)(&clean(text))).collect();
        let safe = self.hiding.all(&known);
        safe.iter().map(|text| text.trim().to_owned()).collect()
    }

    /// So many characters of the text, and whether that is all of it.
    fn start(&self, text: &str, most: usize) -> (String, bool) {
        let text = self.whole(text);
        let text = text.trim_end();
        let is_whole = text.chars().nth(most).is_none();
        (cut_after(text, most), is_whole)
    }

    fn start_of_line(&self, text: &str, most: usize) -> String {
        cut_after(&self.line(text), most)
    }
}
