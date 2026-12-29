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
use crate::ui::app::questions::{SIGNS, rows_of, with_sign};
use crate::ui::app::shown::Shown;
use crate::ui::app::unheard;
use crate::ui::below;
use crate::ui::hits::{Hits, Pane, Target};
use crate::ui::screens::prompt::input::Input;
use crate::ui::signs::LOOK;
use crate::ui::text::{clean, width, wrap};
use crate::ui::theme::Theme;

/// The rows for the question. The list below needs the others.
const MOST_ROWS: usize = 4;
/// The rows around a question to scroll: the title, a blank one, the text, the word about a
/// key, and the keys.
const AROUND: usize = 5;
/// Before a text to type.
const SIGN: &str = "> ";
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
        let is_early = !self.shown.takes_answers(now);
        let is_list = matches!(self.entry, Entry::List(_));
        if is_early && (is_list || event.code == KeyCode::Enter) {
            // Whoever goes on with what they did before never gets to an answer. Typing a
            // text is none.
            self.shown.wait_again(now);
        }
        self.unheard = if !self.entry.knows(event) {
            Some(unheard::others(&self.entry.hints(is_undo)))
        } else if is_early && (is_list || self.entry.is_answer(event)) {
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

    /// For the key that leaves out an undo, and undoes one in the list behind.
    pub fn on_early_skip(&mut self, event: KeyEvent, now: Timestamp) {
        self.shown.wait_again(now);
        self.unheard = Some(unheard::too_soon(event));
    }

    pub fn on_early_click(&mut self, now: Timestamp) {
        self.shown.wait_again(now);
        self.unheard = Some(unheard::CLICK.into());
    }

    /// It only moves in a list. Nobody means an answer with it, but `Enter` can follow.
    pub fn on_wheel(&mut self, key: KeyCode, now: Timestamp) {
        let is_early = !self.shown.takes_answers(now);
        if let Entry::List(list) = &mut self.entry {
            if is_early {
                self.shown.wait_again(now);
                self.unheard = Some(unheard::WHEEL.into());
                return;
            }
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

    /// Puts the cursor on the entry with this ID. `false` if there is none, or if the click
    /// came too soon.
    pub fn select(&mut self, id: &str, now: Timestamp) -> bool {
        if !self.shown.takes_answers(now) {
            self.on_early_click(now);
            return false;
        }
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

    /// The rows that it needs in a window of this width, of `most`.
    pub fn height(&self, width: u16, most: u16) -> u16 {
        let entry = match &self.entry {
            Entry::List(list) => list.len(),
            Entry::Text { .. } => 1 + self.problem_rows(width).len(),
        };
        // A blank row below the question, the word about a key, and the keys.
        let lines = self.question_rows(width, most).len() + 1 + entry + 2;
        below::height(lines).min(most)
    }

    /// The rows for the question, one entry and all around them.
    pub fn least(&self, width: u16) -> u16 {
        let entry = 1 + self.problem_rows(width).len();
        below::height(self.question_rows(width, u16::MAX).len() + 1 + entry + 2)
    }

    /// Draws it into `area`, over the whole width.
    pub fn draw(
        &self,
        frame: &mut Frame,
        area: Rect,
        theme: Theme,
        title: &str,
        hints: &[Hint],
        hits: &Hits,
    ) {
        let columns = below::columns(area.width);
        let is_start = self.offset.min(self.last_offset.get()) == 0;
        let question = self.question_rows(area.width, area.height);
        let mut lines = with_sign(question, is_start, theme);
        lines.push(Line::default());
        let above = lines.len();
        let mut cursor = None;
        let keys = match &self.entry {
            Entry::List(list) => {
                let room = usize::from(area.height).saturating_sub(above + 3);
                lines.extend(list.lines(room, columns, theme));
                list.keys(hints, columns, theme)
            }
            Entry::Text { input, .. } => {
                let (before, after) = input.visible(visible(columns));
                cursor = Some(width(SIGN) + width(before));
                let sign = Span::styled(SIGN, theme.here());
                lines.push(Line::from(vec![
                    sign,
                    Span::raw(format!("{before}{after}")),
                ]));
                let rows = self.problem_rows(area.width).into_iter();
                lines.extend(rows.map(|row| Line::styled(row, theme.warning())));
                hints.iter().flat_map(|hint| hint.draw(theme)).collect()
            }
        };
        lines.push(unheard::row(self.unheard.as_deref(), theme));
        lines.push(keys);
        let last = lines.len() - 1;
        let inside = below::draw_lines(frame, area, title, theme.warning(), lines);
        if let Some(column) = cursor {
            let [x, y] = [column, above].map(|cells| u16::try_from(cells).unwrap_or(0));
            frame.set_cursor_position(Position::new(inside.x + x, inside.y + y));
        }
        hits.add(area, Target::Pane(Pane::Dialog));
        let mut entry = inside.rows().skip(above);
        match &self.entry {
            Entry::List(list) => list.place(hits, entry.take(list.visible())),
            Entry::Text { input, .. } => {
                let text = Target::Input {
                    text: input.text().into(),
                    limit: visible(columns),
                };
                if let Some(row) = entry.next() {
                    hits.add_row(row, [(width(SIGN), None), (columns, Some(text))]);
                }
            }
        }
        if let Some(row) = inside.rows().nth(last) {
            place(hits, row, hints);
        }
    }

    fn problem_rows(&self, width: u16) -> Vec<String> {
        let Entry::Text { problem, .. } = &self.entry else {
            return Vec::new();
        };
        let columns = below::columns(width);
        let rows = problem.iter().flat_map(|problem| wrap(problem, columns));
        rows.collect()
    }

    /// The visible rows of the question in a window of this width. One that is too long ends
    /// with a sign for that, if it isn't one to scroll.
    fn question_rows(&self, width: u16, height: u16) -> Vec<String> {
        let columns = below::columns(width).saturating_sub(SIGNS);
        let question = self.question.iter();
        let mut rows: Vec<_> = question.flat_map(|line| rows_of(line, columns)).collect();
        let around = AROUND + self.problem_rows(width).len();
        let room = usize::from(height).saturating_sub(around).max(1);
        if self.is_whole {
            let visible = rows.len().min(room);
            let last = rows.len() - visible;
            self.last_offset.set(last);
            let from = self.offset.min(last);
            rows = rows[from..from + visible].to_vec();
        } else if rows.len() > MOST_ROWS.min(room) {
            rows.truncate(MOST_ROWS.min(room) - 1);
            rows.push("…".into());
        }
        rows
    }

    /// Whether the question had more rows than the last frame.
    pub fn scrolls(&self) -> bool {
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

/// The columns for a text to type, without its sign and the cursor behind it.
fn visible(columns: usize) -> usize {
    columns.saturating_sub(width(SIGN) + 1)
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
