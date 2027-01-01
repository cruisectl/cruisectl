//! Where the user says that what the agents have found is good enough as it is. It shows all
//! of that at once, since the answer is about all of it.

use crossterm::event::{KeyCode, KeyEvent};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::Line;

use super::fields::{EDIT, Fields};
use super::reader::Reader;
use super::reason::{
    CHANGED, NOT_HERE, NOT_READ, PUBLIC, REASON, ROWS_OF_REASON, SETTLED, reason_field,
    why_not_public,
};
use super::settle::words::{Text, of_left};
use super::start::page::{LEAST_INSIDE, Page};
use super::{Form, FormStep};
use crate::domain::work::{ToSettle, Unsettled, UserWish, WorkId, WorkPage, WorkRequest, WorkView};
use crate::domain::{Content, Subject};
use crate::ui::app::hints::Hint;
use crate::ui::forms::notices::WAITS_FOR_ENGINE;
use crate::ui::screens::View;

/// For the title, the problem, the row that sends it, the keys and an empty one.
const FIXED_ROWS: u16 = 5;
const SEND: &str = "Send";
/// Most findings that are left after some rounds need no words of their own.
const USUAL: &str = "Good enough for now";

const OTHER: &str = "The question is another one now. Read it before you send your reason.";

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
    reader: Reader,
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
        reader: Reader::default(),
        is_new: false,
        reason: reason_field(USUAL),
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
            }) if *since == self.seen && !self.is_over => of_left(dispute, self.writer.as_ref()),
            _ => Vec::new(),
        };
        if texts == self.texts {
            return;
        }
        if !self.texts.is_empty() && !texts.is_empty() {
            self.problem = Some(CHANGED);
        }
        self.texts = texts;
        self.reader.start_anew();
        self.is_new = true;
    }

    fn send(&mut self) -> FormStep {
        let reason = self.reason.text(REASON).trim().to_owned();
        self.problem = if self.is_over {
            Some(SETTLED)
        } else if self.texts.is_empty() {
            Some(NOT_HERE)
        } else if !self.reader.is_read() {
            Some(NOT_READ)
        } else if let Some(why) = why_not_public(&reason) {
            Some(why)
        } else {
            return FormStep::Tell(Box::new(WorkRequest::Tell {
                work: self.work,
                seen: self.seen,
                what: UserWish::LeaveRest(reason),
            }));
        };
        FormStep::Stay
    }

    fn hints(&self) -> Vec<Hint> {
        let [below, above] = self.reader.hints();
        let first = [self.reason.send_hint(SEND), below, above];
        let first = first.into_iter().flatten();
        let last = Hint::key("Esc", "Close", KeyCode::Esc);
        first.chain(self.reason.hints()).chain([last]).collect()
    }
}

impl Form for LeaveForm {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        // The hints name what can be scrolled, so the rows have to be known before.
        let for_reason = ROWS_OF_REASON + 1;
        let room = Rect {
            height: area.height.saturating_sub(FIXED_ROWS + for_reason),
            ..area
        };
        let visible = self.reader.visible(&self.texts, room);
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
        match key.code {
            KeyCode::Esc => return FormStep::Close,
            KeyCode::PageDown | KeyCode::PageUp => self.reader.scroll(key),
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
        WAITS_FOR_ENGINE
    }
}
