//! The user's notes on lines for an agent in a terminal.

use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use uuid::Uuid;

use super::noted::NoteList;
use super::start::page::{Page, hint};
use super::{Form, FormStep};
use crate::domain::folder_changes::FolderOwner;
use crate::domain::work::{LONGEST_NOTED, MOST_NOTED, Noted};
use crate::domain::{Content, NotesOf, Pr, ReviewDraft, Session, Subject};
use crate::protocol::DraftRequest;
use crate::ui::app::hints::Hint;
use crate::ui::hits::Target;
use crate::ui::screens::View;
use crate::ui::text::clean;

const NOT_READ: &str = "Wait until your notes are here.";
const NOTHING: &str = "Take at least one note along.";
const TOO_MANY: &str = "An agent gets at most 30 notes at once. Leave some out.";
const TOO_LONG: &str = "These notes are too long for one message. Leave some out.";
const HOW: &str = "They go into its terminal as one message. You see it first, and send it there \
    with Enter.";

const NOT_GIVEN: &str = "To delete this note, go to it in the Changes tab, and press c there.";
const NO_FOLDER: &str = "Its work folder isn't there any more, so it gets no notes on it.";
const NONE: &str = "You have no notes here. Write some on lines in the Changes tab first.";
/// The page can show notes of another branch, which aren't about the files there now.
const NONE_ON_BRANCH: &str = "You have no notes on the branch that this agent is on now. Write \
    some on lines in the Changes tab first.";

/// What goes into a terminal once the user has seen it.
#[derive(Debug, Clone, PartialEq)]
pub struct Giving {
    pub session: Uuid,
    pub of: NotesOf,
    pub notes: Vec<Noted>,
    /// When an agent got those of them that it had already.
    pub given: HashMap<Uuid, Timestamp>,
}

impl Giving {
    /// Whether each of the notes is still there as the user has seen it. They can be in the
    /// draft of a pull request by now that has just opened.
    pub fn is_still_so(&self, drafts: &[ReviewDraft]) -> bool {
        let is_so = |one: &Noted| match self.given.get(&one.note.id) {
            Some(at) => {
                let mut given = drafts.iter().flat_map(|draft| &draft.given);
                given.any(|given| given.at == *at && given.note.is_same(&one.note))
            }
            None => {
                let mut new = drafts
                    .iter()
                    .flat_map(|draft| draft.lines.iter().chain(&draft.lost));
                new.any(|note| note.is_same(&one.note))
            }
        };
        self.notes.iter().all(is_so)
    }
}

#[derive(Debug)]
struct SessionForm {
    session: Uuid,
    /// Set if the notes are about its work folder.
    folder: Option<Subject>,
    /// Whether that isn't there any more.
    is_gone: bool,
    /// Whether it has just told its branch.
    must_read: bool,
    title: String,
    about: Vec<String>,
    notes: NoteList,
    problem: Option<&'static str>,
}

/// `story` is safe to show. Without a pull request, the notes are about the work folder.
pub fn open(session: &Session, pr: Option<&Pr>, story: &str) -> Box<dyn Form> {
    let place = pr.map_or("the files in its work folder".into(), |pr| {
        format!("{} #{}", clean(&pr.id.repo), pr.id.number)
    });
    let owner = FolderOwner::Session(session.id);
    Box::new(SessionForm {
        session: session.id,
        folder: pr.is_none().then_some(Subject::FolderChanges(owner)),
        is_gone: false,
        must_read: false,
        title: format!("Give {} your notes on {story}", clean(&session.agent)),
        about: vec![format!("Your notes on lines of {place}. {HOW}")],
        notes: match pr {
            Some(pr) => NoteList::for_terminal(session.id, &pr.id, Some(&pr.head)),
            None => NoteList::for_terminal_in_folder(session.id),
        },
        problem: None,
    })
}

impl SessionForm {
    fn hints(&self) -> Vec<Hint> {
        let send = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL);
        let has_notes = !self.notes.is_empty();
        let is_given = self.notes.given_at_cursor().is_some();
        [
            has_notes.then(|| Hint::new("Ctrl+s", "Show the message", Target::Key(send))),
            has_notes.then(|| hint("Space", self.notes.verb(), KeyCode::Char(' '))),
            is_given.then(|| hint("x", "Delete", KeyCode::Char('x'))),
            Some(hint("Esc", "Cancel", KeyCode::Esc)),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    fn send(&mut self) -> FormStep {
        let notes = self.notes.chosen();
        let length = |one: &Noted| one.note.body.chars().count();
        self.problem = if self.is_gone {
            Some(NO_FOLDER)
        } else if self.notes.is_awaited() {
            Some(NOT_READ)
        } else if notes.is_empty() {
            Some(NOTHING)
        } else if notes.len() > MOST_NOTED {
            Some(TOO_MANY)
        } else if notes.iter().map(length).sum::<usize>() > LONGEST_NOTED {
            Some(TOO_LONG)
        } else {
            None
        };
        match self.notes.of().filter(|_| self.problem.is_none()) {
            Some(of) => FormStep::Give(Box::new(Giving {
                session: self.session,
                of: of.clone(),
                notes,
                given: self.notes.given_at(),
            })),
            None => FormStep::Stay,
        }
    }
}

impl Form for SessionForm {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        let is_empty = self.notes.is_empty() && self.notes.height() == 0;
        let mut about = self.about.clone();
        if is_empty && !self.notes.is_awaited() {
            let none = self.folder.as_ref().map_or(NONE, |_| NONE_ON_BRANCH);
            about = vec![none.into()];
        }
        let page = Page {
            title: &self.title,
            about: &about,
            problem: self.problem.or(self.is_gone.then_some(NO_FOLDER)),
            hints: &self.hints(),
        };
        let area = page.draw(frame, area, view);
        self.notes.draw(frame, area, true, view);
    }

    fn on_key(&mut self, key: KeyEvent) -> FormStep {
        if key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Char('s') {
            return self.send();
        }
        self.problem = None;
        match (key.code, self.notes.given_at_cursor()) {
            (KeyCode::Esc, _) => return FormStep::Close,
            (KeyCode::Char('x'), Some(note)) => {
                if let Some(of) = self.notes.of().cloned() {
                    return FormStep::Draft(DraftRequest::Forget { of, note });
                }
            }
            (KeyCode::Char('x'), None) if !self.notes.is_empty() => {
                self.problem = Some(NOT_GIVEN);
            }
            _ => self.notes.on_key(key),
        }
        FormStep::Stay
    }

    fn on_choice(&mut self, id: &str, is_double: bool) -> FormStep {
        if !is_double {
            self.notes.on_choice(id);
            self.problem = None;
        }
        FormStep::Stay
    }

    fn first_look(&self) -> Option<Subject> {
        self.folder.clone()
    }

    fn draft_after_look(&mut self) -> Option<DraftRequest> {
        let must_read = std::mem::take(&mut self.must_read);
        self.notes.request().filter(|_| must_read)
    }

    fn first_draft(&self) -> Option<DraftRequest> {
        self.notes.request()
    }

    fn on_draft(&mut self, answer: Result<Option<&ReviewDraft>, &str>) -> FormStep {
        self.notes.take(answer)
    }

    fn on_look(&mut self, content: &Content) {
        match content {
            Content::Changes(changes) => self.notes.look(changes),
            Content::FolderChanges(Some(found)) => {
                self.is_gone = false;
                self.must_read |= self.notes.is_new_folder(found.noted_branch());
                self.notes.look(&found.changes);
            }
            Content::FolderChanges(None) => self.is_gone = true,
            _ => {}
        }
    }
}
