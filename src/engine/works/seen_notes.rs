//! What became of the notes that the user had on single lines.

use std::collections::{BTreeMap, HashMap};

use uuid::Uuid;

use crate::clean::{clean, clean_lines};
use crate::domain::Sha;
use crate::domain::work::{
    MOST_SEEN_NOTES, NoteEnd, Noted, Open, OrderId, RefusedNote, SeenNote, Settled, StepEnd,
    StepRecord, Work, Yield,
};
use crate::store::{StepLine, StepPart, StepResult};

/// What the steps show about a note.
struct Told<'a> {
    note: &'a Noted,
    /// `None` as long as no agent has come to its end with it.
    answer: Option<Answered<'a>>,
}

impl<'a> Told<'a> {
    fn of(note: &'a Noted) -> Self {
        Self { note, answer: None }
    }
}

/// What an agent said about a note last.
enum Answered<'a> {
    /// It did nothing about it. `None` if it gave no clear answer.
    Rejected(Option<&'a str>),
    /// It says that it is done. Only the work knows whether any file has changed for it.
    Fixed {
        words: Option<&'a str>,
        /// The first commit after that.
        commit: Option<&'a Sha>,
    },
}

impl<'a> Answered<'a> {
    fn of(how: Option<&'a Settled>) -> Self {
        let fixed = |words| Self::Fixed {
            words,
            commit: None,
        };
        match how {
            None => Self::Rejected(None),
            Some(Settled::Rejected(reason)) => Self::Rejected(Some(reason)),
            Some(Settled::Fixed) => fixed(None),
            Some(Settled::Changed(words)) => fixed(Some(words.as_str())),
        }
    }
}

/// The newest ones in the order in which the user sent them, and how many came before them.
pub(super) fn seen_notes(work: &Work, lines: &[StepLine]) -> (Vec<SeenNote>, usize) {
    let mut notes = told_in(lines);
    let refused = |id: OrderId| work.refused_notes.iter().find(|one| one.id == id);
    let mut open = Vec::new();
    for (id, note) in work.open.iter().filter_map(noted) {
        notes.entry(id).or_insert_with(|| Told::of(note));
        open.push(id);
    }
    let earlier = notes.len().saturating_sub(MOST_SEEN_NOTES);
    let shown = notes.into_iter().skip(earlier).map(|(id, told)| {
        let end = if let Some(RefusedNote { reason, .. }) = refused(id) {
            let reason = reason.as_deref().and_then(words);
            if work.phase.is_over() {
                NoteEnd::Left(reason)
            } else {
                NoteEnd::Refused(reason)
            }
        } else if open.contains(&id) && !work.phase.is_over() {
            NoteEnd::Open
        } else {
            settled(told.answer.as_ref(), work.has_done(id))
        };
        let note = told.note;
        SeenNote {
            place: format!("{}{}", note.note.place(), note.doubt()),
            text: clean_lines(&note.note.body).trim().to_owned(),
            end,
        }
    });
    (shown.collect(), earlier)
}

/// What an agent says is never enough for a change.
fn settled(answer: Option<&Answered<'_>>, is_done: bool) -> NoteEnd {
    match answer {
        Some(Answered::Rejected(reason)) => NoteEnd::Left((*reason).and_then(words)),
        Some(Answered::Fixed {
            words: said,
            commit,
        }) if is_done => NoteEnd::Changed {
            words: said.and_then(words),
            commit: commit.map(Sha::short),
        },
        _ => NoteEnd::Dropped,
    }
}

/// `None` if nothing is left that can be shown.
fn words(text: &str) -> Option<String> {
    let text = clean(text);
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn noted(point: &Open) -> Option<(OrderId, &Noted)> {
    match point {
        Open::Noted { id, note } => Some((*id, note)),
        _ => None,
    }
}

/// All notes that an agent was told of, with what it said about them last.
fn told_in(lines: &[StepLine]) -> BTreeMap<OrderId, Told<'_>> {
    let mut notes: BTreeMap<OrderId, Told<'_>> = BTreeMap::new();
    let mut steps: HashMap<Uuid, &StepRecord> = HashMap::new();
    for line in lines {
        let result = match &line.part {
            StepPart::Began(record) => {
                for (id, note) in record.before.told.iter().filter_map(noted) {
                    // The newest one knows best whether the code has changed since.
                    let known = notes.entry(id).or_insert_with(|| Told::of(note));
                    known.note = note;
                }
                steps.insert(line.step, record);
                continue;
            }
            StepPart::Ended { result, .. } => result,
        };
        let what = match result {
            StepResult::Said(StepEnd::Done(what)) | StepResult::Seen(what) => Some(what),
            _ => None,
        };
        if let Some(Yield::Commit(Some(sha)) | Yield::CommitWithout { commit: sha, .. }) = what {
            commit(&mut notes, sha);
        }
        if let (Some(record), Some(what)) = (steps.get(&line.step), what) {
            hear(&mut notes, record, what);
        }
    }
    notes
}

fn commit<'a>(notes: &mut BTreeMap<OrderId, Told<'a>>, sha: &'a Sha) {
    for told in notes.values_mut() {
        if let Some(Answered::Fixed { commit, .. }) = &mut told.answer {
            commit.get_or_insert(sha);
        }
    }
}

fn hear<'a>(notes: &mut BTreeMap<OrderId, Told<'a>>, record: &StepRecord, what: &'a Yield) {
    let Yield::Files {
        answers, not_told, ..
    } = what
    else {
        return;
    };
    let heard = record.before.told.iter();
    for point in heard.filter(|point| !not_told.contains(point)) {
        let told = noted(point).and_then(|(id, _)| notes.get_mut(&id));
        if let Some(told) = told {
            let answer = answers.iter().find(|answer| answer.point == *point);
            told.answer = Some(Answered::of(answer.map(|answer| &answer.how)));
        }
    }
}
