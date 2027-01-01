//! Folding the files and the conversations of a pull request, and selecting lines.

use std::collections::BTreeMap;
use std::iter::repeat;
use std::ops::RangeInclusive;

use uuid::Uuid;

use super::answers::{self, Answers};
use super::doc::{About, Doc, Link};
use super::folder::ChangesOf;
use super::hints::Hints;
use super::own_review::{self, OwnReviews};
use super::pager::Pager;
use super::review::{self, Folds};
use super::since::Shown;
use super::subject::Subject;
use super::{Detail, Prepared, Tab, changes, words};
use crate::domain::replies::{Proposal, Proposed, PutReplyAway};
use crate::domain::{
    ChangeBody, Changes, FileChange, HintLine, LineRemark, Pr, PrId, PutAway, Remark, Row, Sha,
    Side, Snapshot, Talk, Thread, ThreadId,
};
use crate::ui::Cmd;
use crate::ui::app::Effect;
use crate::ui::forms::review::{OwnNote, Seen, Wish};
use crate::ui::forms::text::{Said, name};
use crate::ui::forms::{self, Wanted};

const DO_IT: &str = "Do it";
const NO_CODE: &str = "Go to a line of code first.";
// Why a text can't be a note on lines, for the form of a comment.
const NO_LINE: &str = "For a note on the code, go to a line first.";
const ONLY_IN_NEW: &str = "This line can't have a note here. Press Esc and then {only_new} to \
    see all changes.";
const TOO_FAR: &str = "A note can only be about lines of one part of a file.";
const NO_FILE_ANY_MORE: &str = "This file isn't in the changes any more.";
const FILE_IS_OLD: &str = "This file isn't among the new changes. Press {only_new} to see all \
    changes.";
const LINE_IS_OLD: &str = "This line isn't among the new changes. Press {only_new} to see all \
    changes.";
const ODD_NAME: &str = "This file has signs in its name that can't be shown, so it can't have a \
    note.";

/// What the user picked in the changes.
#[derive(Default)]
pub(super) struct Picked {
    files: BTreeMap<ChangesOf, changes::Folds>,
    folds: BTreeMap<PrId, Folds>,
    /// What our own reviewers have found.
    findings: own_review::Folds,
    /// The other end of the selection than the cursor. It ends with the lines
    /// that the user saw, so it never means others.
    from: Option<Pager>,
}

impl Picked {
    pub fn files(&self, of: &ChangesOf) -> Option<&changes::Folds> {
        self.files.get(of)
    }

    pub fn folds(&self, pr: &PrId) -> Option<&Folds> {
        self.folds.get(pr)
    }

    pub fn has_selection(&self) -> bool {
        self.from.is_some()
    }

    /// `false` if nothing was selected.
    pub fn end_selection(&mut self) -> bool {
        self.from.take().is_some()
    }
}

impl Detail {
    /// Whether the command is one for the changes, at a place where it works.
    pub(super) fn picks(&self, cmd: Cmd, subject: &Subject) -> bool {
        match cmd {
            Cmd::Open if self.tab == Tab::Review => {
                self.thread_at_cursor(subject).is_some()
                    || self.finding_at_cursor(subject).is_some()
            }
            Cmd::Open => match self.about_cursor(subject) {
                Some(About::Hint(index)) => self.place_of_hint(index).is_some(),
                about => about.is_some(),
            },
            Cmd::SelectLines | Cmd::Copy => {
                self.picked.from.is_some()
                    || matches!(self.about_cursor(subject), Some(About::Line { .. }))
            }
            _ => false,
        }
    }

    /// Why one of these commands does nothing here.
    pub(super) fn why_not_picked(&self) -> &'static str {
        if self.tab == Tab::Changes {
            NO_CODE
        } else {
            "Use this in the Changes tab or an open terminal."
        }
    }

    /// What `Enter` does in the changes and on a run, for a hint.
    pub fn name_of_open(&self, s: &Snapshot) -> Option<&'static str> {
        let name = self.name_of_logs(s).or_else(|| self.name_of_file(s));
        name.or_else(|| match &self.links(s)?.first()?.1 {
            Link::Step(_) => Some(DO_IT),
            Link::Part(_) => Some("See why"),
            Link::Picture(..) => Some("Open the picture"),
            Link::Web(_) | Link::Story(_) => None,
        })
    }

    /// What `Enter` does on a step of the page, with its words there.
    pub(in crate::ui) fn step_at_cursor(&self, s: &Snapshot) -> Option<(Cmd, &'static str)> {
        let links = self.links(s)?;
        let [(_, Link::Step(cmd))] = &links[..] else {
            return None;
        };
        let steps = self.steps.borrow();
        let step = steps.iter().find(|step| step.cmd == *cmd);
        Some((*cmd, step.map_or(DO_IT, |step| step.what)))
    }

    /// The screen with the logs of the run under the cursor, or with the proof there, if it
    /// has one.
    pub(super) fn name_of_logs(&self, s: &Snapshot) -> Option<&'static str> {
        let wanted = forms::wanted(Cmd::Open, &self.form_place(s), s);
        let id = match wanted? {
            Wanted::Failure(id) => id,
            Wanted::Proof(_) => return Some("Proof"),
            Wanted::HalfMerge(seen) => return Some(seen.name()),
            _ => return None,
        };
        let run = s.runs.iter().find(|run| run.id == id)?;
        let has_failed = run.state.has_failed();
        Some(if has_failed { "Reason" } else { "Logs" })
    }

    fn name_of_file(&self, s: &Snapshot) -> Option<&'static str> {
        let subject = Subject::find(&self.item, s)?;
        if let Some((thread, _)) = self.thread_at_cursor(&subject) {
            let is_folded = self.has_folded(&subject, thread);
            return Some(if is_folded { "Unfold" } else { "Fold" });
        }
        if let Some((_, is_folded)) = self.finding_at_cursor(&subject) {
            return Some(if is_folded { "Unfold" } else { "Fold" });
        }
        if self.said_between(&subject).is_some() {
            return Some("Go to the comment");
        }
        match self.about_cursor(&subject)? {
            About::Listed(_) => Some("Go to the file"),
            About::Hint(index) => Some(match self.place_of_hint(index)? {
                (_, Some(_)) => "Go to the line",
                (_, None) => "Go to the file",
            }),
            About::File(_) | About::Line { .. } => {
                let file = self.file_at_cursor(&subject)?;
                let is_folded = self.is_folded(file);
                Some(if is_folded { "Unfold" } else { "Fold" })
            }
        }
    }

    /// Whether `Enter` folds something, goes to a file or shows logs.
    pub(in crate::ui) fn opens_file(&self, s: &Snapshot) -> bool {
        self.name_of_open(s).is_some()
    }

    pub(super) fn pick(&mut self, cmd: Cmd, subject: &Subject) -> Vec<Effect> {
        match cmd {
            Cmd::Open if self.tab == Tab::Review => self.turn_thread(subject),
            Cmd::Open => match (self.said_between(subject), self.about_cursor(subject)) {
                (Some(thread), _) => self.go_to_thread(thread, subject),
                (None, Some(About::Hint(index))) => self.go_to_hint(index, subject),
                _ => self.open_file(subject),
            },
            Cmd::SelectLines if !self.picked.end_selection() => {
                let doc = self.doc(subject);
                let mut from = self.pagers[Tab::Changes.index()].clone();
                let index = from.index(&doc);
                from.go_to(&doc, index);
                self.picked.from = Some(from);
            }
            Cmd::Copy => {
                let lines = self.picked_lines(subject);
                let code: Vec<&str> = lines.iter().map(|row| row.code().0).collect();
                let notice = copied(&lines);
                let effect = Effect::Copy(code.join("\n"));
                self.picked.end_selection();
                self.notice = Some(notice);
                return vec![effect];
            }
            _ => {}
        }
        Vec::new()
    }

    /// Goes from the list to the file, or folds the one with the cursor.
    fn open_file(&mut self, subject: &Subject) {
        let Some(file) = self.file_at_cursor(subject) else {
            return;
        };
        let (path, part) = (file.path.clone(), changes::part(file));
        let is_listed = matches!(self.about_cursor(subject), Some(About::Listed(_)));
        let is_folded = self.is_folded(file);
        if !is_listed && let Some(of) = self.changes_of() {
            self.picked.end_selection();
            let folds = self.picked.files.entry(of).or_default();
            folds.insert(path, !is_folded);
            self.prepared = Prepared::default();
        }
        let doc = self.doc(subject);
        if let Some(row) = doc.start(&part) {
            self.pagers[Tab::Changes.index()].jump(&doc, row);
        }
    }

    fn place_of_hint(&self, index: usize) -> Option<(&str, Option<HintLine>)> {
        Hints::of(&self.looks, self.pr()?)?.place(index)
    }

    /// Goes to the line that a hint is about, or else to its file, and says so if that isn't
    /// here.
    fn go_to_hint(&mut self, index: usize, subject: &Subject) {
        let (Some((path, line)), Some(shown)) = (self.place_of_hint(index), self.shown_changes())
        else {
            return;
        };
        let is_new = matches!(shown, Shown::Only { .. });
        // Removed lines have the numbers of another version there.
        let known = line.filter(|line| !is_new || line.side == Side::New);
        let mut files = shown
            .changes()
            .into_iter()
            .flat_map(|x| &x.files)
            .enumerate();
        let Some((at, file)) = files.find(|(_, file)| file.path == path && shown.has(path)) else {
            let why = if is_new {
                FILE_IS_OLD
            } else {
                NO_FILE_ANY_MORE
            };
            self.notice = Some(why.into());
            return;
        };
        let found = known.and_then(|line| line.find_in(file));
        if is_new && line.is_some() && found.is_none() {
            self.notice = Some(LINE_IS_OLD.into());
            return;
        }
        let (path, part) = (file.path.clone(), changes::part(file));
        let is_hidden = found.is_some() && self.is_folded(file);
        self.picked.end_selection();
        if is_hidden && let Some(of) = self.changes_of() {
            let folds = self.picked.files.entry(of).or_default();
            folds.insert(path, false);
            self.prepared = Prepared::default();
        }
        let doc = self.doc(subject);
        let row = found.and_then(|(hunk, line)| {
            let about = About::Line {
                file: at,
                hunk,
                line,
            };
            doc.rows.iter().position(|row| row.about == Some(about))
        });
        if let Some(row) = row.or_else(|| doc.start(&part)) {
            self.pagers[Tab::Changes.index()].jump(&doc, row);
        }
    }

    /// Folds the conversation with the cursor, or shows all of it.
    fn turn_thread(&mut self, subject: &Subject) {
        if let Some((part, is_folded)) = self.finding_at_cursor(subject) {
            self.picked.findings.insert(part.clone(), !is_folded);
            self.show_in_review(&part, subject);
            return;
        }
        let found = self.thread_at_cursor(subject).map(|(thread, _)| {
            let is_folded = self.has_folded(subject, thread);
            (thread.id.clone(), review::part_of(thread), is_folded)
        });
        let Some(((id, part, is_folded), pr)) = found.zip(self.pr().cloned()) else {
            return;
        };
        let folds = self.picked.folds.entry(pr).or_default();
        folds.insert(id, !is_folded);
        self.show_in_review(&part, subject);
    }

    /// Draws the page anew, with the cursor on this part.
    fn show_in_review(&mut self, part: &str, subject: &Subject) {
        self.prepared = Prepared::default();
        let doc = self.doc(subject);
        if let Some(row) = doc.start(part) {
            self.pagers[Tab::Review.index()].jump(&doc, row);
        }
    }

    /// The name of its rows, and whether it is folded.
    fn finding_at_cursor(&self, subject: &Subject) -> Option<(String, bool)> {
        let (_, pr) = self.shown_pr(subject).filter(|_| self.tab == Tab::Review)?;
        let doc = self.doc(subject);
        let row = doc.rows.get(self.pagers[self.tab.index()].index(&doc))?;
        let own = OwnReviews::of(subject, pr, Some(&self.picked.findings));
        let is_folded = own.is_folded_at(&row.part, &self.looks)?;
        Some((row.part.clone(), is_folded))
    }

    fn has_folded(&self, subject: &Subject, thread: &Thread) -> bool {
        let Some((_, pr)) = self.shown_pr(subject) else {
            return false;
        };
        let reader = self.reader(subject, pr);
        let posted = self.looks.posted(&pr.id, reader.me);
        posted.is_some_and(|posted| reader.has_folded(posted, thread))
    }

    /// Who reads the comments, and what they have folded.
    pub(super) fn reader<'a>(&'a self, subject: &Subject<'a>, pr: &'a Pr) -> review::Reader<'a> {
        review::Reader {
            me: subject.snapshot.github_me.as_ref(),
            folds: self.picked.folds(&pr.id),
            answers: Answers::of(&self.looks, pr),
            own: OwnReviews::of(subject, pr, Some(&self.picked.findings)),
        }
    }

    fn talk(&self) -> Option<&Talk> {
        let pr = self.pr().filter(|_| self.tab == Tab::Review)?;
        self.looks.talk(pr)
    }

    /// Also the remark, if the cursor is on one.
    fn thread_at_cursor(&self, subject: &Subject) -> Option<(&Thread, Option<&Remark>)> {
        let talk = self.talk()?;
        let doc = self.doc(subject);
        let row = doc.rows.get(self.pagers[self.tab.index()].index(&doc))?;
        review::at_part(talk, &row.part)
    }

    /// What the keys for a remark are about. Above the remarks of a conversation, that is
    /// the first one that waits.
    pub(super) fn said_at_cursor(&self, s: &Snapshot) -> Option<Said> {
        let subject = Subject::find(&self.item, s)?;
        let (thread, remark) = self.thread_at_cursor(&subject)?;
        let answer = self.answer_at_cursor(&subject);
        let mut waiting = thread.remarks.iter().filter(|_| answer.is_some());
        let mut remarks = thread.remarks.iter();
        let remark = remark
            .or_else(|| waiting.find(|remark| remark.waits_for_author()))
            .or_else(|| remarks.find(|remark| remark.open))
            .or(thread.remarks.first())?;
        let me = s.github_me.as_ref();
        let posted = self.looks.posted(self.pr()?, me)?;
        let draft = answer.and_then(|(answers, proposal)| match &proposal.what {
            Proposed::Reply(words) if !proposal.is_away => {
                let is_older = answers.is_older(proposal, thread);
                Some(posted.draft_for(remark, thread, words, is_older))
            }
            _ => None,
        });
        Some(Said {
            thread: thread.id.clone(),
            kind: thread.kind,
            place: thread.place.clone(),
            is_resolved: thread.is_resolved,
            can: thread.can,
            seen: thread.remarks.iter().map(Remark::as_seen).collect(),
            remark: remark.clone(),
            is_mine: me.is_some_and(|me| me.id == remark.author.id),
            has_pending_review: posted.talk.has_pending_review,
            to_post: draft.or_else(|| posted.answer_to(remark, thread)),
        })
    }

    /// The answer of an AI that the cursor is on.
    fn answer_at_cursor(&self, subject: &Subject) -> Option<(Answers<'_>, &Proposal)> {
        let talk = self.talk()?;
        let (_, pr) = self.shown_pr(subject)?;
        let answers = Answers::of(&self.looks, pr)?;
        let doc = self.doc(subject);
        let row = doc.rows.get(self.pagers[self.tab.index()].index(&doc))?;
        let mut threads = talk.threads.iter();
        let thread = threads.find(|thread| answers::part(&thread.id) == row.part)?;
        Some((answers, answers.to(thread)?))
    }

    /// What the key to reject does with the answer of an AI under the cursor: it goes away, or
    /// comes back.
    pub(in crate::ui) fn answer_to_turn(&self, s: &Snapshot) -> Option<PutReplyAway> {
        let (_, proposal) = self.answer_at_cursor(&Subject::find(&self.item, s)?)?;
        Some(PutReplyAway {
            pr: self.pr().cloned()?,
            thread: proposal.thread().clone(),
            what: proposal.what.clone(),
            is_away: !proposal.is_away,
        })
    }

    /// The remark that these keys are about if a person has written it, and its pull request.
    pub(in crate::ui) fn comment_to_give(&self, s: &Snapshot) -> Option<(PrId, Said)> {
        let said = self.said_at_cursor(s)?;
        let pr = self.pr().cloned()?;
        (!said.remark.from_ai).then_some((pr, said))
    }

    /// What this key does to the remark under the cursor, for a hint. `None` if that is
    /// nothing.
    pub(in crate::ui) fn name_in_talk(&self, cmd: Cmd, s: &Snapshot) -> Option<&'static str> {
        if !forms::can_say(cmd) {
            return None;
        }
        if cmd == Cmd::Stop
            && let Some(wish) = self.answer_to_turn(s)
        {
            return Some(name_of_turn(wish.is_away));
        }
        let wanted = forms::wanted(cmd, &self.form_place(s), s)?;
        let Wanted::Text(_, wish, said) = wanted else {
            return None;
        };
        name(wish, said.as_deref())
    }

    /// The files in front, with their places in the list.
    fn files(&self) -> Vec<&FileChange> {
        let shown = self.shown_changes().filter(|_| self.tab == Tab::Changes);
        let Some((shown, changes)) = shown.and_then(|shown| Some((shown.changes()?, shown))) else {
            return Vec::new();
        };
        let files = shown.files.iter();
        files.filter(|file| changes.has(&file.path)).collect()
    }

    /// How many files in front show only their names, so that a search misses
    /// what is in them.
    pub(super) fn folded_count(&self) -> usize {
        let files = self.files().into_iter();
        files.filter(|file| self.is_folded(file)).count()
    }

    /// A search has to see everything.
    pub(super) fn unfold_all(&mut self, subject: &Subject) {
        if let Some((_, pr)) = self.shown_pr(subject).filter(|_| self.tab == Tab::Review) {
            let own = OwnReviews::of(subject, pr, None);
            let all = own.parts(&self.looks).into_iter().map(|part| (part, false));
            let all: own_review::Folds = all.collect();
            if self.picked.findings != all {
                self.picked.findings = all;
                self.prepared = Prepared::default();
            }
        }
        if let (Some(talk), Some(pr)) = (self.talk(), self.pr().cloned()) {
            let folds = talk.threads.iter().map(|thread| (thread.id.clone(), false));
            let folds: Folds = folds.collect();
            if self.picked.folds.insert(pr, folds.clone()) != Some(folds) {
                self.prepared = Prepared::default();
            }
            return;
        }
        let Some(of) = self.changes_of().filter(|_| self.tab == Tab::Changes) else {
            return;
        };
        let folded = self.files().into_iter().filter(|file| self.is_folded(file));
        let open: changes::Folds = folded.map(|file| (file.path.clone(), false)).collect();
        if !open.is_empty() {
            self.picked.files.entry(of).or_default().extend(open);
            self.prepared = Prepared::default();
        }
    }

    /// The selected rows of the open tab. Not all of them have to be code.
    pub(super) fn selection(&self, doc: &Doc) -> Option<RangeInclusive<usize>> {
        let from = self
            .picked
            .from
            .as_ref()
            .filter(|_| self.tab == Tab::Changes)?;
        let (from, to) = (from.index(doc), self.pagers[self.tab.index()].index(doc));
        Some(from.min(to)..=from.max(to))
    }

    /// The selected lines, or else the one with the cursor.
    fn picked_lines(&self, subject: &Subject) -> Vec<&Row> {
        let picked = self.picked_places(subject).into_iter();
        picked.filter_map(|about| self.line(about)).collect()
    }

    /// What the selected rows stand for. A note below a line stands for that one too.
    fn picked_places(&self, subject: &Subject) -> Vec<About> {
        let doc = self.doc(subject);
        let at = self.pagers[Tab::Changes.index()].index(&doc);
        let rows = self.selection(&doc).unwrap_or(at..=at);
        let rows = doc.rows.get(rows).unwrap_or_default();
        let mut places: Vec<About> = rows.iter().filter_map(|row| row.about).collect();
        places.dedup();
        places
    }

    /// What a review or a note here is about. `None` if no changes are in front.
    pub(super) fn seen_at_cursor(&self, s: &Snapshot) -> Option<Seen> {
        let subject = Subject::find(&self.item, s)?;
        if self.tab != Tab::Changes {
            return None;
        }
        if let Some((head, own)) = self.own_note_at_cursor(&subject) {
            return Some(self.seen_note(head, own));
        }
        let changes = self.changes().or_else(|| self.changes_in_folder())?;
        let hint = self
            .hints_here()
            .zip(self.hint_at_cursor(&subject))
            .and_then(|(hints, index)| hints.seen(index, changes));
        let (lines, hint) = match hint {
            Some((lines, hint)) => (lines, Some(hint)),
            None => (self.note_at_cursor(changes, &subject), None),
        };
        let written = lines.as_ref().ok().filter(|_| hint.is_none());
        let own = written.and_then(|lines| {
            let drafts = self.placed_notes(&subject).into_iter();
            let mut notes = drafts.flat_map(|draft| draft.lines.into_iter().zip(repeat(draft.of)));
            notes.find(|(note, _)| note.is_at(lines))
        });
        if let Some((note, of)) = own {
            let is_lost = false;
            let own = OwnNote { of, note, is_lost };
            return Some(self.seen_note(changes.head.clone(), own));
        }
        Some(Seen {
            head: changes.head.clone(),
            named: self.name_of_first(&lines),
            lines,
            hint,
            own: None,
        })
    }

    fn seen_note(&self, head: Sha, own: OwnNote) -> Seen {
        let lines = Ok(LineRemark {
            id: Uuid::nil(),
            written_at: None,
            body: String::new(),
            ..own.note.clone()
        });
        Seen {
            head,
            named: self.name_of_first(&lines).filter(|_| !own.is_lost),
            lines,
            hint: None,
            own: Some(own),
        }
    }

    /// The first of these lines, if something is hidden in it.
    fn name_of_first(&self, lines: &Result<LineRemark, &'static str>) -> Option<String> {
        let changes = self.changes().or_else(|| self.changes_in_folder())?;
        let first = lines.as_ref().ok()?.first_row(changes)?;
        first.named.clone()
    }

    /// The note whose text has the cursor, with what stands for its files. Selected lines count
    /// more.
    fn own_note_at_cursor(&self, subject: &Subject) -> Option<(Sha, OwnNote)> {
        if self.picked.has_selection() {
            return None;
        }
        let doc = self.doc(subject);
        let row = doc.rows.get(self.pagers[self.tab.index()].index(&doc))?;
        let id = row.note?;
        self.placed_notes(subject).into_iter().find_map(|draft| {
            let lines = draft.lines.into_iter().map(|note| (note, false));
            let mut all = lines.chain(draft.lost.into_iter().map(|note| (note, true)));
            let (note, is_lost) = all.find(|(note, _)| note.id == id)?;
            let of = draft.of;
            Some((draft.head, OwnNote { of, note, is_lost }))
        })
    }

    fn hints_here(&self) -> Option<Hints<'_>> {
        Hints::of(&self.looks, self.pr()?)
    }

    /// In the list above the files or between the code. Selected lines count more.
    fn hint_at_cursor(&self, subject: &Subject) -> Option<usize> {
        if self.tab != Tab::Changes || self.picked.has_selection() {
            return None;
        }
        let doc = self.doc(subject);
        let row = doc.rows.get(self.pagers[self.tab.index()].index(&doc))?;
        match row.about {
            Some(About::Hint(index)) => Some(index),
            _ => row.hint,
        }
    }

    /// What the key to reject does with the hint under the cursor: it goes away, or comes
    /// back.
    pub(in crate::ui) fn hint_to_turn(&self, s: &Snapshot) -> Option<PutAway> {
        let index = self.hint_at_cursor(&Subject::find(&self.item, s)?)?;
        let (head, place) = self.hints_here()?.risky(index)?;
        Some(PutAway {
            pr: self.pr().cloned()?,
            head: head.clone(),
            place: place.clone(),
            is_away: !place.is_away,
        })
    }

    fn note_at_cursor(
        &self,
        changes: &Changes,
        subject: &Subject,
    ) -> Result<LineRemark, &'static str> {
        let places = self.picked_places(subject).into_iter();
        let lines = places.filter_map(|about| match about {
            About::Line { file, hunk, .. } => Some(((file, hunk), self.line(about)?)),
            _ => None,
        });
        let (parts, rows): (Vec<_>, Vec<_>) = lines.unzip();
        let first = parts.first().ok_or(NO_LINE)?;
        if parts.iter().any(|part| part != first) {
            return Err(TOO_FAR);
        }
        let (file, rows) = match self.shown_changes() {
            Some(Shown::Only { new, .. }) => {
                let path = &new.files.get(first.0).ok_or(NO_LINE)?.path;
                rows_in(changes, path, &rows).ok_or(ONLY_IN_NEW)?
            }
            _ => (changes.files.get(first.0).ok_or(NO_LINE)?, rows),
        };
        // Neither GitHub nor an agent would find the file by the name that is shown.
        if file.has_odd_path {
            return Err(ODD_NAME);
        }
        let note = LineRemark::about(&file.path, &rows, "").ok_or(NO_LINE)?;
        Ok(note.within(file))
    }

    /// What this key does to the code in front of the user, for a hint.
    pub fn name_in_code(&self, cmd: Cmd, s: &Snapshot) -> Option<&'static str> {
        if !forms::can_say(cmd) {
            return None;
        }
        if cmd == Cmd::Stop
            && let Some(wish) = self.hint_to_turn(s)
        {
            return Some(name_of_turn(wish.is_away));
        }
        let wanted = forms::wanted(cmd, &self.form_place(s), s)?;
        if let Wanted::FolderNote(folder, seen) = &wanted {
            let seen = seen.as_ref().filter(|seen| seen.lines.is_ok())?;
            let has_place = folder.branch.is_some() || seen.own.is_some();
            return has_place.then_some(name_of_note(seen));
        }
        let Wanted::Review(id, wish, Some(seen)) = wanted else {
            return None;
        };
        let pr = s.prs.iter().find(|pr| pr.id == id && pr.is_open())?;
        let is_mine = s.github_me.as_ref().is_some_and(|me| me.id == pr.author.id);
        match wish {
            Wish::Note if seen.hint.as_ref().is_some_and(|hint| hint.is_for_text) => {
                Some("Into the review")
            }
            Wish::Note => seen.lines.is_ok().then(|| name_of_note(&seen)),
            Wish::Approve => Some(if is_mine { "Review" } else { "Approve" }),
            Wish::RequestChanges => (!is_mine).then_some("Request changes"),
            Wish::SendToTeam => None,
        }
    }

    pub fn end_selection(&mut self) {
        self.picked.end_selection();
    }

    fn line(&self, about: About) -> Option<&Row> {
        let About::Line { file, hunk, line } = about else {
            return None;
        };
        match &self.shown_changes()?.changes()?.files.get(file)?.body {
            ChangeBody::Rows(hunks) => hunks.get(hunk)?.lines.get(line),
            _ => None,
        }
    }

    pub(super) fn about_cursor(&self, subject: &Subject) -> Option<About> {
        if self.tab != Tab::Changes {
            return None;
        }
        let doc = self.doc(subject);
        let index = self.pagers[self.tab.index()].index(&doc);
        doc.rows.get(index)?.about
    }

    fn file_at_cursor(&self, subject: &Subject) -> Option<&FileChange> {
        let index = self.about_cursor(subject)?.file()?;
        self.shown_changes()?.changes()?.files.get(index)
    }

    fn is_folded(&self, file: &FileChange) -> bool {
        let of = self.changes_of();
        let folds = of.and_then(|of| self.picked.files(&of));
        changes::is_folded(file, folds)
    }

    /// Whether something in the changes is as old as it says.
    pub(super) fn has_comments(&self, pr: &PrId) -> bool {
        let talk = self.looks.talk(pr);
        talk.is_some_and(|talk| !talk.threads.is_empty())
    }

    /// The conversation between the code that the cursor is on.
    fn said_between(&self, subject: &Subject) -> Option<ThreadId> {
        if self.tab != Tab::Changes {
            return None;
        }
        let doc = self.doc(subject);
        let index = self.pagers[self.tab.index()].index(&doc);
        doc.rows.get(index)?.said.clone()
    }

    /// Shows all of it in the Review tab, where it can be answered.
    fn go_to_thread(&mut self, id: ThreadId, subject: &Subject) {
        let Some(pr) = self.pr().cloned() else {
            return;
        };
        let mut threads = self.looks.talk(&pr).into_iter().flat_map(|x| &x.threads);
        let Some(part) = threads.find(|x| x.id == id).map(review::part_of) else {
            return;
        };
        self.picked.end_selection();
        self.picked.folds.entry(pr).or_default().insert(id, false);
        self.tab = Tab::Review;
        self.show_in_review(&part, subject);
    }

    pub(super) fn changes(&self) -> Option<&Changes> {
        self.looks.changes(self.pr()?)
    }
}

fn name_of_note(seen: &Seen) -> &'static str {
    match seen.own {
        Some(_) => "Change note",
        None => "Note",
    }
}

/// For what an AI said.
fn name_of_turn(is_away: bool) -> &'static str {
    if is_away { "Put away" } else { "Bring back" }
}

/// The same rows of the whole pull request, since a note is about these. The numbers of
/// removed lines mean another version there.
fn rows_in<'a>(
    changes: &'a Changes,
    path: &str,
    rows: &[&Row],
) -> Option<(&'a FileChange, Vec<&'a Row>)> {
    let file = changes.files.iter().find(|file| file.path == path)?;
    let ChangeBody::Rows(hunks) = &file.body else {
        return None;
    };
    let same = |row: &&Row| {
        let number = row.new?;
        let mut parts = hunks.iter().enumerate();
        parts.find_map(|(part, hunk)| {
            let mut lines = hunk.lines.iter();
            let line = lines.find(|x| x.new == Some(number) && x.text == row.text)?;
            Some((part, line))
        })
    };
    let found: Option<Vec<_>> = rows.iter().map(same).collect();
    let (parts, rows): (Vec<_>, Vec<_>) = found?.into_iter().unzip();
    let is_one = parts.iter().all(|part| Some(part) == parts.first());
    is_one.then_some((file, rows))
}

/// What to say about copied lines.
fn copied(lines: &[&Row]) -> String {
    let what = match lines {
        [line] => words::count(line.code().0.chars().count(), "character", "characters"),
        lines => format!("{} lines", lines.len()),
    };
    let cut = lines.iter().filter(|line| line.code().1).count();
    let missing = match cut {
        0 => String::new(),
        1 if lines.len() == 1 => " The line was too long and is cut.".into(),
        1 => " One was too long and is cut.".into(),
        cut => format!(" {cut} were too long and are cut."),
    };
    let hidden = if lines.iter().any(|line| line.is_missing_some()) {
        " Hidden characters were left out."
    } else {
        ""
    };
    format!("Copied {what}.{missing}{hidden}")
}
