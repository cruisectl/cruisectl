//! One thing to answer: its question, and the list or the text for it.

use std::cell::Cell;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::text::{Line, Span};

use super::list::List;
use crate::ui::app::dialogs::SKIP;
use crate::ui::app::hints::{Hint, place};
use crate::ui::app::keys::is_plain;
use crate::ui::app::questions::{AROUND, INNER, draw_box, rows_of};
use crate::ui::app::shown::Shown;
use crate::ui::app::unheard;
use crate::ui::hits::{Hits, Pane, Target};
use crate::ui::screens::prompt::input::Input;
use crate::ui::signs::LOOK;
use crate::ui::text::{clean, width, wrap};
use crate::ui::theme::Theme;

/// The rows for the question. The list below needs the others.
const MOST_ROWS: usize = 4;
/// The rows below a question to scroll: a blank one, the text, and what is wrong
/// with it.
const BELOW: usize = 3;
/// Before a text to type, and the columns for the text with its cursor.
const SIGN: &str = "> ";
const VISIBLE: usize = INNER - 3;
const EMPTY: &str = "Please type something.";

/// One thing to answer.
#[derive(Debug)]
pub(in crate::ui::app) struct Page {
    pub asks: Asks,
    pub title: &'static str,
    /// Each paragraph starts on a row of its own.
    question: Vec<String>,
    pub entry: Entry,
    /// Whether the user can read all of a long question.
    is_whole: bool,
    /// The first visible row of the question.
    offset: usize,
    /// The last possible offset, going by the last frame.
    last_offset: Cell<usize>,
    /// Nothing counts before.
    pub shown: Shown,
    /// Why the last key or click did nothing.
    pub unheard: Option<String>,
}

#[derive(Debug)]
pub(in crate::ui::app) enum Asks {
    Way,
    /// For the field with this ID.
    Field(String),
}

#[derive(Debug)]
pub(in crate::ui::app) enum Entry {
    List(List),
    Text {
        input: Input,
        /// Whether nothing is an answer too.
        is_optional: bool,
        /// What is wrong with the text, since the last `Enter`.
        problem: Option<String>,
    },
}

impl Page {
    pub fn new(asks: Asks, title: &'static str, question: &str, entry: Entry) -> Self {
        Self {
            asks,
            title,
            question: vec![clean(question.trim())],
            entry,
            is_whole: false,
            offset: 0,
            last_offset: Cell::new(0),
            shown: Shown::default(),
            unheard: None,
        }
    }

    /// With all lines of the question. What has no room can be scrolled to.
    pub fn whole(asks: Asks, title: &'static str, question: &str, entry: Entry) -> Self {
        Self {
            question: question.trim().lines().map(clean).collect(),
            is_whole: true,
            ..Self::new(asks, title, "", entry)
        }
    }

    /// As if it was never shown.
    pub fn again(self) -> Self {
        Self {
            shown: Shown::default(),
            ..self
        }
    }

    /// Whether the entry may get this key. If not, the page says why.
    pub fn takes(&mut self, event: KeyEvent, now: Timestamp, is_undo: bool) -> bool {
        self.unheard = if !self.entry.knows(event) {
            Some(unheard::others(&self.entry.hints(is_undo)))
        } else if self.entry.is_answer(event) && !self.shown.takes_answers(now) {
            Some(unheard::too_soon(event))
        } else {
            None
        };
        self.unheard.is_none()
    }

    /// For a key that came before the page takes any.
    pub fn on_early_key(&mut self, event: KeyEvent, is_undo: bool) {
        let entry = &self.entry;
        let ends_it = event.code == KeyCode::Esc || is_undo && entry.is_skip(event);
        let is_letter = !event
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let has_more = self.last_offset.get() > 0;
        self.unheard = match (entry, event.code) {
            _ if ends_it => Some(unheard::too_soon(event)),
            (Entry::List(list), _) if list.knows(event) => Some(unheard::too_soon(event)),
            (Entry::List(_), _) => Some(unheard::others(&entry.hints(is_undo))),
            (_, KeyCode::Enter) => Some(unheard::too_soon(event)),
            (_, KeyCode::Down | KeyCode::Up) if has_more => Some(unheard::too_soon(event)),
            (_, KeyCode::Char(_)) if is_letter => Some(unheard::LETTER.into()),
            // It would do nothing later either.
            _ => None,
        };
    }

    pub fn on_early_click(&mut self) {
        self.unheard = Some(unheard::CLICK.into());
    }

    /// It only moves in a list. Nobody means an answer with it.
    pub fn on_wheel(&mut self, key: KeyCode) {
        if let Entry::List(list) = &mut self.entry {
            list.on_key(key.into());
            self.unheard = None;
        }
    }

    pub fn on_paste(&mut self, text: &str) {
        if let Entry::Text { input, problem, .. } = &mut self.entry {
            input.insert(text);
            *problem = None;
            self.unheard = None;
        }
    }

    /// Puts the cursor on the entry with this ID. `false` if there is none.
    pub fn select(&mut self, id: &str) -> bool {
        let is_there = match &mut self.entry {
            Entry::List(list) => list.select(id),
            Entry::Text { .. } => false,
        };
        if is_there {
            self.unheard = None;
        }
        is_there
    }

    /// Puts the cursor into the text at a visible column.
    pub fn point(&mut self, text: &str, limit: usize, column: usize) {
        if let Entry::Text { input, .. } = &mut self.entry {
            input.point(text, limit, column);
            self.unheard = None;
        }
    }

    pub fn draw(
        &self,
        frame: &mut Frame,
        body: Rect,
        theme: Theme,
        title: &str,
        hints: &[Hint],
    ) -> Rect {
        let mut lines = self.question_rows(body);
        lines.push(Line::default());
        let above = lines.len();
        let room = usize::from(body.height.saturating_sub(AROUND)).saturating_sub(above);
        let mut foot = String::new();
        let mut cursor = None;
        match &self.entry {
            Entry::List(list) => {
                lines.extend(list.lines(room, theme));
                foot = list.position();
            }
            Entry::Text { input, problem, .. } => {
                let (before, after) = input.visible(VISIBLE);
                cursor = Some(2 + width(before));
                let sign = Span::styled(SIGN, theme.here());
                lines.push(Line::from(vec![
                    sign,
                    Span::raw(format!("{before}{after}")),
                ]));
                let rows = problem.iter().flat_map(|problem| wrap(problem, INNER));
                lines.extend(rows.map(|row| Line::styled(row, theme.warning())));
            }
        }
        lines.push(unheard::row(self.unheard.as_deref(), theme));
        lines.push(hints.iter().flat_map(|hint| hint.draw(theme)).collect());
        let inside = draw_box(frame, body, theme, title, &foot, lines);
        if let Some(column) = cursor {
            let [x, y] = [column, above].map(|cells| u16::try_from(cells).unwrap_or(0));
            frame.set_cursor_position(Position::new(inside.x + x, inside.y + y));
        }
        inside
    }

    /// Makes clickable what was drawn inside of the box.
    pub fn place(&self, hits: &Hits, body: Rect, inside: Rect, hints: &[Hint]) {
        hits.add(inside, Target::Pane(Pane::Dialog));
        let entry = inside.rows().skip(self.question_rows(body).len() + 1);
        match &self.entry {
            Entry::List(list) => list.place(hits, entry.take(list.visible())),
            Entry::Text { input, .. } => {
                let text = Target::Input {
                    text: input.text().into(),
                    limit: VISIBLE,
                };
                let parts = [(width(SIGN), None), (INNER, Some(text))];
                entry
                    .take(1)
                    .for_each(|row| hits.add_row(row, parts.clone()));
            }
        }
        if let Some(row) = inside.rows().next_back() {
            place(hits, row, hints);
        }
    }

    /// The visible rows of the question. One that is too long ends with a sign for
    /// that, if it isn't one to scroll.
    fn question_rows(&self, body: Rect) -> Vec<Line<'static>> {
        let question = self.question.iter();
        let mut rows: Vec<_> = question.flat_map(|line| rows_of(line)).collect();
        if self.is_whole {
            let room = usize::from(body.height).saturating_sub(usize::from(AROUND) + BELOW);
            let visible = rows.len().min(room.max(1));
            let last = rows.len() - visible;
            self.last_offset.set(last);
            let from = self.offset.min(last);
            rows = rows[from..from + visible].to_vec();
        } else if rows.len() > MOST_ROWS {
            rows.truncate(MOST_ROWS - 1);
            rows.push("…".into());
        }
        rows.into_iter().map(Line::raw).collect()
    }

    /// Whether the question has more rows than the last frame.
    pub fn scrolls(&self, body: Rect) -> bool {
        // This also finds out how far it goes.
        self.question_rows(body);
        self.last_offset.get() > 0
    }

    /// One row up or down. Other keys are for the answer.
    pub fn on_scroll_key(&mut self, event: KeyEvent) -> bool {
        let last = self.last_offset.get();
        let from = self.offset.min(last);
        self.offset = match event.code {
            KeyCode::Down => (from + 1).min(last),
            KeyCode::Up => from.saturating_sub(1),
            _ => return false,
        };
        true
    }
}

impl Entry {
    pub fn text() -> Self {
        Self::Text {
            input: Input::default(),
            is_optional: false,
            problem: None,
        }
    }

    /// With this text to begin with.
    pub fn filled(text: &str) -> Self {
        Self::with(text, false)
    }

    /// The same, but it can stay empty.
    pub fn optional(text: &str) -> Self {
        Self::with(text, true)
    }

    fn with(text: &str, is_optional: bool) -> Self {
        let mut input = Input::default();
        input.insert(text);
        Self::Text {
            input,
            is_optional,
            problem: None,
        }
    }

    /// The answer, once there is one.
    pub fn on_key(&mut self, event: KeyEvent) -> Option<String> {
        match self {
            Self::List(list) => list.on_key(event),
            Self::Text {
                input,
                is_optional,
                problem,
            } => {
                if event.code != KeyCode::Enter {
                    *problem = None;
                    input.on_key(event);
                    return None;
                }
                let text = input.text().trim();
                let is_missing = text.is_empty() && !*is_optional;
                *problem = is_missing.then(|| format!("{LOOK} {EMPTY}"));
                (!is_missing).then(|| text.to_string())
            }
        }
    }

    /// Whether this key does something here. In a text, nobody needs to hear that one
    /// wrote nothing.
    fn knows(&self, event: KeyEvent) -> bool {
        match self {
            Self::List(list) => list.knows(event),
            Self::Text { .. } => true,
        }
    }

    /// Whether this key would answer or say that something is missing.
    pub fn is_answer(&self, event: KeyEvent) -> bool {
        let is_digit = matches!(event.code, KeyCode::Char(c) if c.is_ascii_digit());
        event.code == KeyCode::Enter || (is_digit && matches!(self, Self::List(_)))
    }

    /// In a text, the usual key is a letter, and the other one deletes the text.
    pub fn is_skip(&self, event: KeyEvent) -> bool {
        match self {
            Self::List(_) => is_plain(event, SKIP),
            Self::Text { input, .. } => {
                let is_ctrl = event.modifiers == KeyModifiers::CONTROL;
                is_ctrl && event.code == KeyCode::Char(SKIP) && input.text().is_empty()
            }
        }
    }

    /// The keys that work now.
    pub fn hints(&self, is_undo: bool) -> Vec<Hint> {
        let key = |keys: &str, what, code| Hint::new(keys, what, Target::key(code));
        let (keys, skip) = match self {
            Self::List(list) => {
                let skip = key("u", "Skip", KeyCode::Char(SKIP));
                (list.hints(), Some(skip))
            }
            Self::Text { input, .. } => {
                let event = KeyEvent::new(KeyCode::Char(SKIP), KeyModifiers::CONTROL);
                let skip = Hint::new("Ctrl+u", "Skip", Target::Key(event));
                let skip = input.text().is_empty().then_some(skip);
                (vec![key("Enter", "Go on", KeyCode::Enter)], skip)
            }
        };
        let skip = skip.filter(|_| is_undo);
        let cancel = key("Esc", "Cancel", KeyCode::Esc);
        keys.into_iter().chain(skip).chain([cancel]).collect()
    }
}
