//! The user's notes on lines for an agent in a terminal.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::Frame;
use ratatui::layout::Rect;
use uuid::Uuid;

use super::fields::Fields;
use super::noted::NoteList;
use super::start::page::{LEAST_INSIDE, Page, hint};
use super::{Form, FormStep};
use crate::domain::work::{LONGEST_NOTED, MOST_NOTED, Noted};
use crate::domain::{Content, Pr, PrId, ReviewDraft, Session};
use crate::protocol::DraftRequest;
use crate::ui::app::hints::Hint;
use crate::ui::screens::View;
use crate::ui::text::clean;

const NOT_READ: &str = "Wait until your notes are here.";
const NOTHING: &str = "Take at least one note along.";
const TOO_MANY: &str = "An agent gets at most 30 notes at once. Leave some out.";
const TOO_LONG: &str = "These notes are too long for one message. Leave some out.";
const HOW: &str = "They go into its terminal as one message. You see it first, and send it there \
    with Enter.";

const SEND: &str = "Show the message";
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
    /// Only the row that shows the message. While it rests, the notes have the keys.
    last: Fields,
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
        last: Fields::default().and_send(),
        problem: None,
    })
}

impl SessionForm {
    fn hints(&self) -> Vec<Hint> {
        let has_notes = !self.notes.is_empty();
        let is_in_notes = has_notes && self.last.is_resting();
        let is_given = is_in_notes && self.notes.given_at_cursor().is_some();
        [
            self.last.send_hint(SEND).filter(|_| has_notes),
            has_notes.then(|| hint("Tab", "Next", KeyCode::Tab)),
            is_in_notes.then(|| hint("Space", self.notes.verb(), KeyCode::Char(' '))),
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
            send: self.last.send_row(SEND).filter(|_| !self.notes.is_empty()),
            hints: &self.hints(),
        };
        let area = page.draw(frame, area, view);
        self.notes.draw(frame, area, self.last.is_resting(), view);
    }

    fn is_answer(&self, key: KeyEvent) -> bool {
        self.last.sends(key)
    }

    fn on_key(&mut self, key: KeyEvent) -> FormStep {
        if self.last.sends(key) {
            return self.send();
        }
        self.problem = None;
        match (key.code, self.notes.given_at_cursor()) {
            (KeyCode::Esc, _) => return FormStep::Close,
            (KeyCode::Tab | KeyCode::BackTab, _) if !self.notes.is_empty() => {
                self.last.on_tab_beside(key);
            }
            (KeyCode::Up, _) if self.last.is_at_send() => self.last.rest(),
            _ if self.last.is_at_send() => {}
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
        let next = self.notes.take(answer);
        if self.notes.is_empty() {
            self.last.rest();
        }
        next
    }

    fn on_look(&mut self, content: &Content) {
        if let Content::Changes(changes) = content {
            self.notes.look(changes);
        }
    }
}
