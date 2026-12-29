//! A note on lines of the change. It stays on this computer until the review goes out.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::Rect;

use super::{CHANGED, FromHint, NEW_COMMITS, NOT_PLACED, NOT_READ, NotedCode, Notes, Seen};
use crate::domain::folder_changes::{FolderChanges, FolderOwner};
use crate::domain::{
    Changes, Content, Deed, LineRemark, NotesOf, PrId, ReviewDraft, ReviewKind, Sha, Subject,
    in_quotes,
};
use crate::protocol::DraftRequest;
use crate::ui::app::hints::Hint;
use crate::ui::forms::fields::{EDIT, Fields, one_row};
use crate::ui::forms::start::page::{LEAST_INSIDE, Page, hint};
use crate::ui::forms::{Form, FormStep, Opened};
use crate::ui::hits::Target;
use crate::ui::screens::View;

pub const NO_CODE: &str = "Go to a line of code in Changes first.";
const TEXT: &str = "Text";
const VERB: &str = "Save";
const EMPTY: &str = "Write something first.";
const STAYS_HERE: &str = "It stays on this computer until you send your review.";
const STAYS_WITH_FOLDER: &str = "It stays on this computer until you give it to the agent, or send your \
    review once there is a pull request.";
const STAYS_WITH_WORK: &str = "It stays on this computer. Once there is a pull request, you can \
    give it to the agent or send it in your review.";
const LINES_GONE: &str =
    "These lines have changed since you looked. Copy your text, close this and look at them first.";
const LINES_LOST: &str = "Its lines aren't in the changes any more. You can still change the \
    note, or delete it.";
const NO_FOLDER: &str = "The work folder is gone or on another branch now. Copy your text if you \
    still need it.";
const OLDER: &str = "You wrote this about an older commit. Check that it still fits.";
const DELETE: KeyEvent = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL);

/// `lines` has no text yet. With the first of them as in [`Seen::named`].
pub(super) fn open(
    on: NotedCode,
    seen: &Seen,
    (lines, named): (LineRemark, Option<String>),
) -> Opened {
    let (hint, own) = (seen.hint.as_ref(), seen.own.as_ref());
    let words = hint.map(|hint| &hint.words);
    let text = words.or(own.map(|own| &own.note.body));
    let text = text.map_or("", String::as_str);
    Opened::Form(Box::new(NoteForm {
        on,
        head: seen.head.clone(),
        lines,
        named,
        fields: Fields::default().long(TEXT, text).and_send(),
        hint: hint.map(FromHint::new),
        was: own.map(|own| own.note.clone()),
        is_lost: own.is_some_and(|own| own.is_lost),
        notes: Notes::Asked,
        seen: None,
        outdated: None,
        is_saving: false,
        waiting: None,
        is_of_older: false,
        problem: None,
    }))
}

#[derive(Debug)]
enum Change {
    Save(LineRemark),
    Delete,
}

#[derive(Debug)]
struct NoteForm {
    on: NotedCode,
    head: Sha,
    lines: LineRemark,
    /// The first line with names for what is hidden in it. Never a part of the note.
    named: Option<String>,
    fields: Fields,
    hint: Option<FromHint>,
    /// The note that this one replaces. The user has seen its text.
    was: Option<LineRemark>,
    /// Whether the lines of that one are gone.
    is_lost: bool,
    notes: Notes,
    /// The newest changes of the work folder, for notes that come later than these.
    seen: Option<Box<Changes>>,
    /// Why the lines aren't those that the user has seen.
    outdated: Option<&'static str>,
    is_saving: bool,
    /// What to save once the engine has heard that the other notes moved.
    waiting: Option<Change>,
    /// Whether the text was written about an older commit.
    is_of_older: bool,
    problem: Option<&'static str>,
}

/// The path is not ours, so it can't pass for a part of the title.
fn title(note: &LineRemark) -> String {
    let path = in_quotes(&note.path);
    match note.from {
        Some(from) => format!("{path}, lines {from}-{}", note.line),
        None => format!("{path}, line {}", note.line),
    }
}

impl NoteForm {
    fn pr(&self) -> Option<&PrId> {
        match &self.on.of {
            NotesOf::Pr(pr) => Some(pr),
            NotesOf::Folder(_) => None,
        }
    }

    fn is_in_folder(&self) -> bool {
        matches!(self.on.of, NotesOf::Folder(_))
    }

    /// Whether an agent works by itself there, which gets notes only on its pull request.
    fn is_of_work(&self) -> bool {
        matches!(
            self.on.changes,
            Subject::FolderChanges(FolderOwner::Work(_))
        )
    }

    /// An agent can go on in the folder all the time, so the note goes along with its lines.
    /// The error says why a new one can't. One that is known already can always be changed.
    fn follow(&mut self, found: Option<&FolderChanges>) -> Result<(), &'static str> {
        let found = found.filter(|found| self.on.of == NotesOf::Folder(found.noted_branch()));
        let Some(FolderChanges { changes, .. }) = found else {
            self.is_lost = self.was.is_some();
            return if self.is_lost { Ok(()) } else { Err(NO_FOLDER) };
        };
        if let Some(lines) = self.lines.now_in(changes) {
            self.lines = lines;
            self.is_lost = false;
        } else if self.was.is_some() {
            self.is_lost = true;
        } else if changes.head != self.head {
            return Err(LINES_GONE);
        }
        self.head = changes.head.clone();
        self.notes.place(changes);
        self.seen = Some(Box::new(changes.clone()));
        self.take_known();
        Ok(())
    }

    /// The note that is open here, as this computer has it, or else what these lines have. Also
    /// whether its lines are gone.
    fn known(&self) -> Option<(LineRemark, bool)> {
        let draft = self.notes.draft()?;
        let (lines, lost) = (draft.lines.iter(), draft.lost.iter());
        let mut all = lines
            .map(|note| (note, false))
            .chain(lost.map(|note| (note, true)));
        let found = all.find(|(note, is_lost)| match &self.was {
            Some(was) => note.id == was.id,
            None => !is_lost && note.is_at(&self.lines),
        });
        found.map(|(note, is_lost)| (note.clone(), is_lost))
    }

    /// Shows what the lines have already. If the user was faster, or another window has another
    /// text by now, both stay: nobody has seen here what would be replaced.
    fn take_known(&mut self) {
        let Some((note, is_lost)) = self.known() else {
            return;
        };
        match &self.was {
            Some(was) if was.body == note.body => {}
            Some(was) if self.text() == was.body.trim() => self.fields.set(TEXT, &note.body),
            None if self.hint.is_some() => self.put_before(&note.body),
            None if self.text().is_empty() => self.fields.set(TEXT, &note.body),
            _ => return,
        }
        self.is_lost = is_lost;
        self.was = Some(note);
    }

    fn has_new_text(&self) -> bool {
        let is_new = self.was.as_ref().map(|was| was.body.trim()) != Some(self.text());
        let hint = self.hint.as_ref();
        let is_given = hint.is_some_and(|hint| hint.is_all_of(self.text()));
        is_new && !is_given && !self.text().is_empty()
    }

    fn text(&self) -> &str {
        self.fields.text(TEXT).trim()
    }

    fn note(&self) -> LineRemark {
        LineRemark {
            body: self.text().into(),
            ..self.lines.clone()
        }
    }

    /// The note replaces this one, so its words have to be in it.
    fn put_before(&mut self, own: &str) {
        let text = self.text().to_string();
        let both = self.hint.as_mut().and_then(|hint| hint.behind(own, &text));
        if let Some(both) = both {
            self.fields.set(TEXT, &both);
        }
    }

    /// Lets the engine keep this one instead of the older one there, or take that out.
    fn keep(&mut self, change: Change) -> FormStep {
        // The engine finds one that it has without its lines.
        let is_known = self.is_in_folder() && self.was.is_some();
        self.problem = if is_known {
            None
        } else if self.outdated.is_some() {
            self.outdated
        } else {
            match self.notes {
                Notes::Asked => Some(NOT_READ),
                Notes::Older(_) => Some(NOT_PLACED),
                Notes::Here(..) => None,
            }
        };
        if self.problem.is_some() {
            return FormStep::Stay;
        }
        if let Some(step) = self.notes.to_move() {
            self.waiting = Some(change);
            return step;
        }
        self.is_saving = true;
        let now = match change {
            Change::Save(note) => Some(Box::new(note)),
            Change::Delete => None,
        };
        FormStep::Draft(DraftRequest::Note {
            of: self.on.of.clone(),
            head: self.head.clone(),
            was: self.was.clone().map(Box::new),
            now,
            is_lost: self.is_lost,
        })
    }

    fn save(&mut self) -> FormStep {
        if self.text().is_empty() {
            self.problem = Some(EMPTY);
            return FormStep::Stay;
        }
        self.keep(Change::Save(self.note()))
    }

    fn hints(&self) -> Vec<Hint> {
        let save = self.fields.send_hint(VERB);
        let delete = Hint::new("Ctrl+x", "Delete", Target::Key(DELETE));
        let delete = self.was.is_some().then_some(delete);
        let close = hint("Esc", "Cancel", KeyCode::Esc);
        let fields = self.fields.hints();
        save.into_iter()
            .chain(delete)
            .chain(fields)
            .chain([close])
            .collect()
    }
}

impl Form for NoteForm {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        let columns = usize::from(area.width);
        let mut lines = self.lines.code.lines();
        let first = lines.next().unwrap_or_default();
        let code = one_row(self.named.as_deref().unwrap_or(first), columns);
        let more = match lines.count() {
            0 => None,
            1 => Some("And 1 more line.".to_string()),
            count => Some(format!("And {count} more lines.")),
        };
        let older = self.is_of_older.then(|| OLDER.into());
        let lost = self.is_lost.then(|| LINES_LOST.into());
        let hint = self.hint.iter().flat_map(FromHint::about);
        let about = [Some(code), more, older, lost].into_iter().flatten();
        let stays = match self.on.of {
            NotesOf::Pr(_) => STAYS_HERE,
            NotesOf::Folder(_) if self.is_of_work() => STAYS_WITH_WORK,
            NotesOf::Folder(_) => STAYS_WITH_FOLDER,
        };
        let about: Vec<_> = about.chain(hint).chain([stays.into()]).collect();
        let page = Page {
            title: &format!("Note on {}", title(&self.lines)),
            about: &about,
            least_inside: LEAST_INSIDE,
            problem: self.problem.or(self.outdated),
            send: self.fields.send_row(VERB),
            hints: &self.hints(),
        };
        let inside = page.draw(frame, area, view);
        self.fields.draw(frame, inside, view);
    }

    fn is_answer(&self, key: KeyEvent) -> bool {
        self.fields.sends(key)
    }

    fn on_key(&mut self, key: KeyEvent) -> FormStep {
        self.problem = None;
        if key.code == KeyCode::Esc {
            return FormStep::Close;
        } else if self.fields.sends(key) {
            return self.save();
        } else if key == DELETE && self.was.is_some() {
            return self.keep(Change::Delete);
        } else if let Some(text) = self.fields.to_edit().filter(|_| key == EDIT) {
            return FormStep::Edit(text);
        }
        self.fields.on_key(key);
        FormStep::Stay
    }

    fn on_point(&mut self, text: &str, limit: usize, column: usize) {
        self.fields.on_point(text, limit, column);
    }

    fn fields(&mut self) -> Option<&mut Fields> {
        Some(&mut self.fields)
    }

    fn on_paste(&mut self, text: &str) {
        self.fields.on_paste(text);
    }

    fn on_text(&mut self, text: String) {
        self.fields.edited(text);
    }

    /// Its agent may have gone on since the page has looked.
    fn first_look(&self) -> Option<Subject> {
        self.is_in_folder().then(|| self.on.changes.clone())
    }

    fn first_draft(&self) -> Option<DraftRequest> {
        Some(DraftRequest::Read(self.on.of.clone()))
    }

    fn on_draft(&mut self, answer: Result<Option<&ReviewDraft>, &str>) -> FormStep {
        let is_saving = std::mem::take(&mut self.is_saving);
        let Ok(draft) = answer else {
            // The app says why, and the text is still here.
            self.waiting = None;
            if is_saving && self.is_in_folder() {
                // The notes may be about newer files, and only a new look finds the lines there.
                (self.notes, self.seen) = (Notes::Asked, None);
                return FormStep::Draft(DraftRequest::Read(self.on.of.clone()));
            }
            return FormStep::Stay;
        };
        if is_saving {
            return FormStep::Done;
        }
        let (notes, mut next) = Notes::take(draft, &self.on, &self.head);
        self.notes = notes;
        if let (Notes::Older(_), Some(changes)) = (&self.notes, &self.seen) {
            self.notes.place(changes);
            next = FormStep::Stay;
        } else if self.is_in_folder() && self.seen.is_none() {
            // After a refusal, the user can't save again before that.
            next = FormStep::LookNow(self.on.changes.clone());
        }
        match (self.waiting.take(), &next) {
            (Some(change), FormStep::Stay) => self.keep(change),
            // Another window was faster, so the notes have to find their places again.
            (Some(_), _) => {
                self.problem = Some(CHANGED);
                next
            }
            (None, _) => {
                self.take_known();
                next
            }
        }
    }

    fn on_look(&mut self, content: &Content) {
        let was_there = self.notes.draft().is_some();
        // It may no longer be so.
        self.problem = self.problem.filter(|_| self.problem != self.outdated);
        if let (NotesOf::Folder(_), Content::FolderChanges(found)) = (&self.on.of, content) {
            // What is on its way to the engine names the files from before.
            if self.waiting.is_none() && !self.is_saving {
                self.outdated = self.follow(found.as_deref()).err();
            }
        } else {
            let is_same = self.notes.look(content, &self.head);
            self.outdated = (!is_same).then_some(NEW_COMMITS);
        }
        self.fields.let_send(self.outdated.is_none());
        if !was_there {
            self.take_known();
        }
    }

    fn has_unkept_text(&self) -> bool {
        self.is_in_folder() && self.has_new_text()
    }

    fn holds(&self) -> Option<Deed> {
        let deed = Deed::Review {
            pr: self.pr()?.clone(),
            head: self.head.clone(),
            verdict: ReviewKind::Comment,
            body: String::new(),
            lines: vec![self.note()],
        };
        self.has_new_text().then_some(deed)
    }

    fn on_kept(&mut self, deed: &Deed) -> bool {
        let Deed::Review {
            pr,
            verdict: ReviewKind::Comment,
            body,
            lines,
            head,
        } = deed
        else {
            return false;
        };
        let [note] = &lines[..] else {
            return false;
        };
        let is_new = *head == self.head && note.is_at(&self.lines);
        // New commits can have moved the lines, so the same code has to do.
        let of = |note: &LineRemark| (note.path.clone(), note.side, note.code.clone());
        let is_older = *head != self.head && of(note) == of(&self.lines);
        let is_ours = Some(pr) == self.pr() && body.is_empty() && (is_new || is_older);
        if is_ours {
            if let Some(hint) = &mut self.hint {
                hint.has_kept = true;
                self.put_before(&note.body);
            } else {
                self.fields.set(TEXT, &note.body);
            }
            self.is_of_older = is_older;
        }
        is_ours
    }
}
