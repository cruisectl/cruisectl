//! The user's notes on lines for an agent in a terminal.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::Rect;
use uuid::Uuid;

use super::noted::NoteList;
use super::start::page::{LEAST_INSIDE, Page, hint};
use super::{Form, FormStep};
use crate::domain::work::{LONGEST_NOTED, MOST_NOTED, Noted};
use crate::domain::{Content, Pr, PrId, ReviewDraft, Session};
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

const NONE: &str = "You have no notes here. Write some on lines in the Changes tab first.";

/// What goes into a terminal once the user has seen it.
#[derive(Debug, Clone, PartialEq)]
pub struct Giving {
    pub session: Uuid,
    pub pr: PrId,
    pub notes: Vec<Noted>,
}

#[derive(Debug)]
struct SessionForm {
    session: Uuid,
    pr: PrId,
    title: String,
    about: Vec<String>,
    notes: NoteList,
    problem: Option<&'static str>,
}

/// `story` is safe to show.
pub fn open(session: &Session, pr: &Pr, story: &str) -> Box<dyn Form> {
    let place = format!("{} #{}", clean(&pr.id.repo), pr.id.number);
    Box::new(SessionForm {
        session: session.id,
        pr: pr.id.clone(),
        title: format!("Give {} your notes on {story}", clean(&session.agent)),
        about: vec![format!("Your notes on lines of {place}. {HOW}")],
        notes: NoteList::for_terminal(session.id, &pr.id, Some(&pr.head)),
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
        self.problem = if self.notes.is_awaited() {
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
        if self.problem.is_some() {
            return FormStep::Stay;
        }
        FormStep::Give(Box::new(Giving {
            session: self.session,
            pr: self.pr.clone(),
            notes,
        }))
    }
}

impl Form for SessionForm {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        let is_empty = self.notes.is_empty() && self.notes.height() == 0;
        let mut about = self.about.clone();
        if is_empty && !self.notes.is_awaited() {
            about = vec![NONE.into()];
        }
        let page = Page {
            title: &self.title,
            about: &about,
            least_inside: LEAST_INSIDE,
            problem: self.problem,
            send: None,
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
                let of = self.pr.clone().into();
                return FormStep::Draft(DraftRequest::Forget { of, note });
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

    fn first_draft(&self) -> Option<DraftRequest> {
        self.notes.request()
    }

    fn on_draft(&mut self, answer: Result<Option<&ReviewDraft>, &str>) -> FormStep {
        self.notes.take(answer)
    }

    fn on_look(&mut self, content: &Content) {
        if let Content::Changes(changes) = content {
            self.notes.look(changes);
        }
    }
}
