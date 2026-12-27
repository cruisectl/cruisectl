//! What became of the notes that the user had on single lines.

use std::collections::{BTreeMap, HashMap};

use uuid::Uuid;

use crate::clean::{clean, clean_code, clean_lines};
use crate::domain::Sha;
use crate::domain::work::{
    NoteEnd, Noted, Open, OrderId, RefusedNote, SeenNote, Settled, StepEnd, StepRecord, Work, Yield,
};
use crate::store::{StepLine, StepPart, StepResult};

/// Nobody reads more, and a work can go on for weeks.
const MOST: usize = 30;

/// What the steps show about a note.
struct Told<'a> {
    note: &'a Noted,
    /// `None` as long as no agent has come to its end with it.
    end: Option<End<'a>>,
    /// An agent was cut short with it and may have changed something for it.
    may_have_begun: bool,
}

impl<'a> Told<'a> {
    fn of(note: &'a Noted) -> Self {
        Self {
            note,
            end: None,
            may_have_begun: false,
        }
    }

    /// An agent has come to its end with it and says this. `is_same` if no file has changed.
    fn hear(&mut self, how: Option<&'a Settled>, is_same: bool) {
        let words = match how {
            None => {
                self.end = Some(End::Rejected(None));
                return;
            }
            Some(Settled::Rejected(reason)) => {
                self.end = Some(End::Rejected(Some(reason)));
                return;
            }
            Some(Settled::Fixed) => None,
            Some(Settled::Changed(words)) => Some(words.as_str()),
        };
        if !is_same || self.may_have_begun {
            let commit = None;
            self.end = Some(End::Changed { words, commit });
        } else if !matches!(self.end, Some(End::Changed { .. })) {
            self.end = Some(End::SameFiles);
        }
    }
}

enum End<'a> {
    Rejected(Option<&'a str>),
    Changed {
        words: Option<&'a str>,
        commit: Option<&'a Sha>,
    },
    /// The agent calls it done, but has changed nothing.
    SameFiles,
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
    let earlier = notes.len().saturating_sub(MOST);
    let shown = notes.into_iter().skip(earlier).map(|(id, told)| {
        let end = if let Some(RefusedNote { reason, .. }) = refused(id) {
            NoteEnd::Refused(reason.as_deref().and_then(words))
        } else if open.contains(&id) && !work.phase.is_over() {
            NoteEnd::Open
        } else {
            settled(told.end)
        };
        let note = told.note;
        SeenNote {
            place: format!("{}{}", clean_code(&note.note.place()), note.doubt()),
            text: clean_lines(&note.note.body).trim().to_owned(),
            end,
        }
    });
    (shown.collect(), earlier)
}

fn settled(end: Option<End<'_>>) -> NoteEnd {
    match end {
        None | Some(End::SameFiles) => NoteEnd::Dropped,
        Some(End::Rejected(reason)) => NoteEnd::Left(reason.and_then(words)),
        Some(End::Changed {
            words: said,
            commit,
        }) => NoteEnd::Changed {
            words: said.and_then(words),
            commit: commit.map(Sha::short),
        },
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

/// All notes that an agent was told of, with what came of them last.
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
        if let Some(Yield::Commit(Some(sha))) = what {
            commit(&mut notes, sha);
        }
        if let Some(record) = steps.get(&line.step) {
            end_step(&mut notes, record, what);
        }
    }
    notes
}

fn commit<'a>(notes: &mut BTreeMap<OrderId, Told<'a>>, sha: &'a Sha) {
    for told in notes.values_mut() {
        if let Some(End::Changed { commit, .. }) = &mut told.end {
            commit.get_or_insert(sha);
        }
    }
}

/// `what` is `None` if the step didn't come to its end.
fn end_step<'a>(
    notes: &mut BTreeMap<OrderId, Told<'a>>,
    record: &StepRecord,
    what: Option<&'a Yield>,
) {
    let told = record.before.told.iter();
    for (point, (id, _)) in told.filter_map(|point| Some((point, noted(point)?))) {
        let Some(note) = notes.get_mut(&id) else {
            continue;
        };
        match what {
            Some(Yield::Files {
                tree,
                answers,
                not_told,
                ..
            }) if !not_told.contains(point) => {
                let answer = answers.iter().find(|answer| answer.point == *point);
                let is_same = record.before.tree.as_ref() == Some(tree);
                note.hear(answer.map(|answer| &answer.how), is_same);
            }
            Some(_) => {}
            None => note.may_have_begun = true,
        }
    }
}
