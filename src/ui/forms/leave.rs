//! Where the user says that what the reviewer has found is good enough as it is. It shows all
//! of that at once, since the answer is about all of it.

use std::cell::Cell;

use crossterm::event::{KeyCode, KeyEvent};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::Line;

use super::fields::{EDIT, Fields};
use super::settle::words::{Agents, Text, of_left};
use super::start::page::{LEAST_INSIDE, Page, hint};
use super::{Form, FormStep};
use crate::domain::pr_text::fits_as_reason;
use crate::domain::work::{ToSettle, Unsettled, UserWish, WorkId, WorkPage, WorkRequest, WorkView};
use crate::domain::{Content, Subject};
use crate::ui::app::hints::Hint;
use crate::ui::screens::View;
use crate::ui::text::clean;

/// For the reason, with a row above it that says who reads it, and an empty one.
const ROWS_OF_REASON: u16 = 4;
/// For the title, the problem, the row that sends it, the keys and an empty one.
const FIXED_ROWS: u16 = 5;
/// The name of the only field.
const REASON: &str = "Reason";
const SEND: &str = "Send";
/// Most findings that are left after some rounds need no words of their own.
const USUAL: &str = "Good enough for now";
const PUBLIC: &str = "Others can read your reason in the pull request.";

const NOT_HERE: &str = "Wait until all of it is here.";
const NOT_READ: &str = "Read it to the end first.";
const EMPTY: &str = "Write why this is fine.";
const TOO_LONG: &str = "The pull request shows at most 300 characters of it. Make it shorter.";
const OTHER: &str = "The question is another one now. Read it before you send your reason.";
const CHANGED: &str = "Something else is shown now. Read it before you send your reason.";
const SETTLED: &str = "This isn't asked any more, so there is nothing left to answer.";

#[derive(Debug)]
struct LeaveForm {
    work: WorkId,
    title: String,
    /// The program that wrote the code.
    writer: Option<String>,
    /// Since when the work asks this. The engine refuses an answer to another question.
    seen: Timestamp,
    asked: Option<ToSettle>,
    texts: Vec<Text>,
    /// The first visible row of them, and the last one that can be the first.
    top: Cell<usize>,
    last_top: Cell<usize>,
    /// How many rows of them are visible.
    room: Cell<usize>,
    /// Whether their end was on the screen.
    is_read: Cell<bool>,
    /// The user has to see it before their next key counts.
    is_new: bool,
    /// Only the reason, and the row that sends it.
    reason: Fields,
    problem: Option<&'static str>,
    /// Nobody asks this any more.
    is_over: bool,
}

/// `story` is its name, and it is safe to show.
pub fn open(work: &WorkView, story: &str) -> Box<dyn Form> {
    Box::new(LeaveForm {
        work: work.id,
        title: format!("Good enough as it is? {story}"),
        writer: work.agent.clone(),
        seen: work.since,
        asked: None,
        texts: Vec::new(),
        top: Cell::default(),
        last_top: Cell::default(),
        room: Cell::new(1),
        is_read: Cell::default(),
        is_new: false,
        reason: Fields::default()
            .long_or(REASON, USUAL, "Say why this is fine.")
            .and_send(),
        problem: None,
        is_over: false,
    })
}

impl LeaveForm {
    /// Something else to read has to be read anew, and before that nobody can send anything.
    fn refresh(&mut self) {
        let texts = match self.asked.as_ref() {
            Some(ToSettle {
                since,
                what: Unsettled::Left(dispute),
            }) if *since == self.seen && !self.is_over => {
                let agents = Agents {
                    writer: self.writer.clone(),
                    reviewer: dispute.by.clone(),
                };
                of_left(dispute, &agents)
            }
            _ => Vec::new(),
        };
        if texts == self.texts {
            return;
        }
        if !self.texts.is_empty() && !texts.is_empty() {
            self.problem = Some(CHANGED);
        }
        self.texts = texts;
        self.top.set(0);
        self.is_read.set(false);
        self.is_new = true;
    }

    fn send(&mut self) -> FormStep {
        let reason = self.reason.text(REASON).trim().to_owned();
        self.problem = if self.is_over {
            Some(SETTLED)
        } else if self.texts.is_empty() {
            Some(NOT_HERE)
        } else if !self.is_read.get() {
            Some(NOT_READ)
        } else if !clean(&reason).contains(char::is_alphanumeric) {
            Some(EMPTY)
        } else if !fits_as_reason(&reason) {
            Some(TOO_LONG)
        } else {
            return FormStep::Tell(Box::new(WorkRequest::Tell {
                work: self.work,
                seen: self.seen,
                what: UserWish::LeaveRest(reason),
            }));
        };
        FormStep::Stay
    }

    /// The visible rows of what there is to read.
    fn visible(&self, area: Rect) -> Vec<String> {
        let columns = usize::from(area.width);
        let rows = self.texts.iter().flat_map(|text| text.rows(columns));
        let rows: Vec<String> = rows.collect();
        let room = usize::from(area.height).max(1);
        self.room.set(room);
        self.last_top.set(rows.len().saturating_sub(room));
        self.top.set(self.top.get().min(self.last_top.get()));
        if !rows.is_empty() && self.top.get() == self.last_top.get() {
            self.is_read.set(true);
        }
        rows.into_iter().skip(self.top.get()).take(room).collect()
    }

    fn hints(&self) -> Vec<Hint> {
        let top = self.top.get();
        let first = [
            self.reason.send_hint(SEND),
            (top < self.last_top.get()).then(|| hint("PgDn", "Read on", KeyCode::PageDown)),
            (top > 0).then(|| hint("PgUp", "Up", KeyCode::PageUp)),
        ];
        let first = first.into_iter().flatten();
        let last = hint("Esc", "Close", KeyCode::Esc);
        first.chain(self.reason.hints()).chain([last]).collect()
    }
}

impl Form for LeaveForm {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        // The hints name what can be scrolled, so the rows have to be known before.
        let for_reason = ROWS_OF_REASON + 1;
        let visible = self.visible(Rect {
            height: area.height.saturating_sub(FIXED_ROWS + for_reason),
            ..area
        });
        let page = Page {
            title: &self.title,
            about: &[],
            least_inside: LEAST_INSIDE,
            problem: self.problem,
            send: self.reason.send_row(SEND),
            hints: &self.hints(),
        };
        let inside = page.draw(frame, area, view);
        let row = Constraint::Length(1);
        let rows = [
            Constraint::Fill(1),
            row,
            row,
            Constraint::Length(ROWS_OF_REASON - 1),
        ];
        let [text, _, above, reason] = Layout::vertical(rows).areas(inside);
        for (row, line) in visible.into_iter().zip(text.rows()) {
            frame.render_widget(Line::raw(row), line);
        }
        frame.render_widget(Line::styled(PUBLIC, view.theme.warning()), above);
        self.reason.draw(frame, reason, view);
    }

    fn on_key(&mut self, key: KeyEvent) -> FormStep {
        if self.reason.sends(key) {
            return self.send();
        }
        if key == EDIT {
            return FormStep::Edit(self.reason.text(REASON).into());
        }
        // A row stays, so that nobody loses the place.
        let page = self.room.get().saturating_sub(1).max(1);
        let top = self.top.get();
        match key.code {
            KeyCode::Esc => return FormStep::Close,
            KeyCode::PageDown => self.top.set((top + page).min(self.last_top.get())),
            KeyCode::PageUp => self.top.set(top.saturating_sub(page)),
            _ => {
                let before = self.reason.text(REASON).len();
                self.reason.on_key(key);
                if self.reason.text(REASON).len() != before && !self.is_over {
                    self.problem = None;
                }
            }
        }
        FormStep::Stay
    }

    fn is_answer(&self, key: KeyEvent) -> bool {
        self.reason.sends(key)
    }

    fn asks_anew(&mut self) -> bool {
        std::mem::take(&mut self.is_new)
    }

    fn on_point(&mut self, text: &str, limit: usize, column: usize) {
        self.reason.on_point(text, limit, column);
    }

    fn on_paste(&mut self, text: &str) {
        self.reason.paste_long(text);
    }

    fn on_text(&mut self, text: String) {
        self.reason.edited(text);
    }

    fn first_look(&self) -> Option<Subject> {
        Some(Subject::Work(self.work))
    }

    fn on_look(&mut self, content: &Content) {
        if let Content::Work(page) = content {
            let WorkPage { to_settle, .. } = &**page;
            self.asked.clone_from(to_settle);
            self.refresh();
        }
    }

    fn has_unkept_text(&self) -> bool {
        !matches!(self.reason.text(REASON).trim(), "" | USUAL)
    }

    fn on_works(&mut self, works: &[WorkView]) -> bool {
        let work = works.iter().find(|work| work.id == self.work);
        let open = work.filter(|work| work.can_leave_rest());
        let is_as_seen = match open {
            Some(work) => work.since == self.seen && !self.is_over,
            None => self.is_over,
        };
        if is_as_seen {
            return false;
        }
        self.is_over = open.is_none();
        self.reason.let_send(!self.is_over);
        self.seen = open.map_or(self.seen, |work| work.since);
        self.refresh();
        self.problem = Some(if self.is_over { SETTLED } else { OTHER });
        // Its page has to be read once more.
        true
    }

    fn waits_for(&self) -> &'static str {
        "Waiting for the engine."
    }
}
