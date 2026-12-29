//! A note on lines of the change. It stays on this computer until the review goes out.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::Rect;

use super::{CHANGED, FromHint, NEW_COMMITS, NOT_READ, NotedCode, Notes, SeenHint};
use crate::domain::folder_changes::FolderChanges;
use crate::domain::{
    Content, Deed, LineRemark, NotesOf, PrId, ReviewDraft, ReviewKind, Sha, in_quotes,
};
use crate::protocol::DraftRequest;
use crate::ui::app::hints::Hint;
use crate::ui::forms::fields::{EDIT, Fields, SEND, one_row};
use crate::ui::forms::start::page::{Page, hint};
use crate::ui::forms::{Form, FormStep, Opened};
use crate::ui::hits::Target;
use crate::ui::screens::View;

pub const NO_CODE: &str = "Go to a line of code in Changes first.";
const TEXT: &str = "Text";
const EMPTY: &str = "Write something first.";
const STAYS_HERE: &str = "It stays on this computer until you send your review.";
const STAYS_WITH_FOLDER: &str = "It stays on this computer until you give it to the agent, or send your \
    review once there is a pull request.";
const LINES_GONE: &str =
    "These lines have changed since you looked. Copy your text, close this and look at them first.";
const NO_FOLDER: &str = "The work folder is gone or on another branch now. Copy your text if you \
    still need it.";
const OLDER: &str = "You wrote this about an older commit. Check that it still fits.";
const DELETE: KeyEvent = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL);

/// `lines` has no text yet. With the first of them as in [`Seen::named`](super::Seen::named).
pub(super) fn open(
    on: NotedCode,
    head: &Sha,
    (lines, named): (LineRemark, Option<String>),
    hint: Option<&SeenHint>,
) -> Opened {
    let text = hint.map_or("", |hint| &hint.words);
    Opened::Form(Box::new(NoteForm {
        on,
        head: head.clone(),
        lines,
        named,
        fields: Fields::default().long(TEXT, text),
        hint: hint.map(FromHint::new),
        was: None,
        notes: Notes::Asked,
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
    /// What these lines have already.
    was: Option<LineRemark>,
    notes: Notes,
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

    /// An agent can go on in the folder all the time, so the note goes along with its lines.
    /// The error says why it can't.
    fn follow(&mut self, found: Option<&FolderChanges>) -> Result<(), &'static str> {
        let found = found.filter(|found| self.on.of == NotesOf::Folder(found.noted_branch()));
        let changes = &found.ok_or(NO_FOLDER)?.changes;
        if changes.head != self.head {
            self.lines = self.lines.now_in(changes).ok_or(LINES_GONE)?;
            self.head = changes.head.clone();
        }
        self.notes.place(changes);
        self.was = self.known().cloned();
        Ok(())
    }

    /// The note that these lines have already.
    fn known(&self) -> Option<&LineRemark> {
        let mut lines = self.notes.draft()?.lines.iter();
        lines.find(|note| note.is_at(&self.lines))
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

    /// Shows what the lines have already, unless the user was faster.
    fn show_old(&mut self) {
        self.was = self.known().cloned();
        let Some(own) = self.was.as_ref().map(|was| was.body.clone()) else {
            return;
        };
        if self.hint.is_some() {
            self.put_before(&own);
        } else if self.text().is_empty() {
            self.fields.set(TEXT, &own);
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
        self.problem = if self.outdated.is_some() {
            self.outdated
        } else if !matches!(self.notes, Notes::Here(..)) {
            Some(NOT_READ)
        } else {
            None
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
        let save = Hint::new("Ctrl+s", "Save", Target::Key(SEND));
        let delete = Hint::new("Ctrl+x", "Delete", Target::Key(DELETE));
        let delete = self.was.is_some().then_some(delete);
        let close = hint("Esc", "Cancel", KeyCode::Esc);
        let fields = self.fields.hints();
        [save]
            .into_iter()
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
        let hint = self.hint.iter().flat_map(FromHint::about);
        let about = [Some(code), more, older].into_iter().flatten();
        let stays = match self.on.of {
            NotesOf::Pr(_) => STAYS_HERE,
            NotesOf::Folder(_) => STAYS_WITH_FOLDER,
        };
        let about: Vec<_> = about.chain(hint).chain([stays.into()]).collect();
        let page = Page {
            title: &format!("Note on {}", title(&self.lines)),
            about: &about,
            problem: self.problem.or(self.outdated),
            hints: &self.hints(),
        };
        let inside = page.draw(frame, area, view);
        self.fields.draw(frame, inside, view);
    }

    fn on_key(&mut self, key: KeyEvent) -> FormStep {
        self.problem = None;
        if key.code == KeyCode::Esc {
            return FormStep::Close;
        } else if key == SEND {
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

    fn on_paste(&mut self, text: &str) {
        self.fields.on_paste(text);
    }

    fn on_text(&mut self, text: String) {
        self.fields.edited(text);
    }

    fn first_draft(&self) -> Option<DraftRequest> {
        Some(DraftRequest::Read(self.on.of.clone()))
    }

    fn on_draft(&mut self, answer: Result<Option<&ReviewDraft>, &str>) -> FormStep {
        let is_saving = std::mem::take(&mut self.is_saving);
        let Ok(draft) = answer else {
            // The app says why, and the text is still here.
            self.waiting = None;
            return FormStep::Stay;
        };
        if is_saving {
            return FormStep::Done;
        }
        let (notes, next) = Notes::take(draft, &self.on, &self.head);
        self.notes = notes;
        match (self.waiting.take(), &next) {
            (Some(change), FormStep::Stay) => self.keep(change),
            // Another window was faster, so the notes have to find their places again.
            (Some(_), _) => {
                self.problem = Some(CHANGED);
                next
            }
            (None, _) => {
                self.show_old();
                next
            }
        }
    }

    fn on_look(&mut self, content: &Content) {
        let was_there = self.notes.draft().is_some();
        if let (NotesOf::Folder(_), Content::FolderChanges(found)) = (&self.on.of, content) {
            // What is on its way to the engine names the files from before.
            if self.waiting.is_none() && !self.is_saving {
                self.outdated = self.follow(found.as_deref()).err();
            }
        } else {
            let is_same = self.notes.look(content, &self.head);
            self.outdated = (!is_same).then_some(NEW_COMMITS);
        }
        if !was_there {
            self.show_old();
        }
    }

    fn has_unkept_text(&self) -> bool {
        matches!(self.on.of, NotesOf::Folder(_)) && self.has_new_text()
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
