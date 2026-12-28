//! A numbered list to pick one entry from.

use crate::ui::signs::CURSOR;
use std::cell::Cell;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::domain::Choice;
use crate::ui::app::hints::Hint;
use crate::ui::hits::{Hits, Target};
use crate::ui::text::{clean, fit, width};
use crate::ui::theme::Theme;

/// Entries that a single digit picks.
const NUMBERED: usize = 9;
/// Columns for the cursor, the number and the gaps behind both.
const BEFORE: usize = 5;

#[derive(Debug)]
pub(in crate::ui) struct List {
    options: Vec<Choice>,
    /// Nothing is selected at first, so that a stray `Enter` picks nothing.
    cursor: Option<usize>,
    /// The first visible entry, and how many are visible, as last drawn.
    top: Cell<usize>,
    visible: Cell<usize>,
}

/// What a key does to the list.
enum Step {
    To(usize),
    Pick(usize),
}

impl List {
    /// `None` without anything to pick.
    pub fn new(options: Vec<Choice>) -> Option<Self> {
        (!options.is_empty()).then(|| Self {
            options,
            cursor: None,
            top: Cell::new(0),
            visible: Cell::new(0),
        })
    }

    /// Jira's ID of the entry that was picked with this key.
    pub fn on_key(&mut self, event: KeyEvent) -> Option<String> {
        match self.step(event, self.visible.get())? {
            Step::To(index) => {
                self.cursor = Some(index);
                None
            }
            Step::Pick(index) => {
                self.cursor = Some(index);
                self.id(index)
            }
        }
    }

    /// Whether this key does something now. Before the first drawing, nobody knows
    /// which numbers have room, so each counts that could.
    pub fn knows(&self, event: KeyEvent) -> bool {
        let visible = match self.visible.get() {
            0 => NUMBERED,
            visible => visible,
        };
        self.step(event, visible).is_some()
    }

    fn step(&self, event: KeyEvent, visible: usize) -> Option<Step> {
        let last = self.options.len() - 1;
        let half = (visible / 2).max(1);
        let is_ctrl = event.modifiers == KeyModifiers::CONTROL;
        let down = |rows| self.cursor.map_or(0, |at| at + rows);
        let up = |rows| self.cursor.map_or(0, |at| at.saturating_sub(rows));
        let to = match event.code {
            KeyCode::Enter => return self.cursor.map(Step::Pick),
            KeyCode::Down => down(1),
            KeyCode::Up => up(1),
            KeyCode::Home => 0,
            KeyCode::End => last,
            KeyCode::Char('d') if is_ctrl => down(half),
            KeyCode::Char('u') if is_ctrl => up(half),
            _ if event.modifiers.intersects(!KeyModifiers::SHIFT) => return None,
            KeyCode::Char('j') => down(1),
            KeyCode::Char('k') => up(1),
            // The first g of gg is enough, and the second one changes nothing.
            KeyCode::Char('g') => 0,
            KeyCode::Char('G') => last,
            KeyCode::Char(c) => return self.numbered(c, visible).map(Step::Pick),
            _ => return None,
        };
        Some(Step::To(to.min(last)))
    }

    /// The keys that work now. The first one is such as `1-3` until `Enter` has
    /// something to choose.
    pub fn hints(&self) -> Vec<Hint> {
        let key = |keys: &str, what, code| Hint::new(keys, what, Target::key(code));
        let choose = match (self.cursor, self.options.len()) {
            (Some(_), _) => key("Enter", "Choose", KeyCode::Enter),
            (None, 1) => key("1", "Choose", KeyCode::Char('1')),
            // A click has to say which one.
            (None, count) => Hint {
                keys: format!("1-{}", count.min(NUMBERED)),
                what: "Choose",
                target: None,
            },
        };
        vec![choose, Hint::moves()]
    }

    /// Puts the cursor on the entry with this ID. `false` if there is none.
    pub fn select(&mut self, id: &str) -> bool {
        let index = self.options.iter().position(|option| option.via == id);
        self.cursor = index.or(self.cursor);
        index.is_some()
    }

    /// Makes the entries clickable that were drawn in these rows.
    pub fn place(&self, hits: &Hits, rows: impl Iterator<Item = Rect>) {
        let shown = self.options.iter().skip(self.top.get());
        let cursor = self.cursor.and_then(|at| at.checked_sub(self.top.get()));
        for (index, (option, row)) in shown.zip(rows).enumerate() {
            hits.add(row, Target::Choice(option.via.clone()));
            if cursor == Some(index) {
                hits.choose(row);
            }
        }
    }

    fn id(&self, index: usize) -> Option<String> {
        self.options.get(index).map(|option| option.via.clone())
    }

    /// Only an entry that can be seen.
    fn numbered(&self, c: char, visible: usize) -> Option<usize> {
        let number = usize::try_from(c.to_digit(10)?).ok()?;
        let index = number.checked_sub(1)?;
        let seen = self.top.get()..self.top.get() + visible;
        (seen.contains(&index) && index < self.options.len()).then_some(index)
    }

    /// How many entries there are.
    pub fn len(&self) -> usize {
        self.options.len()
    }

    /// The entries around the cursor that fit into `room` rows.
    pub fn lines(&self, room: usize, columns: usize, theme: Theme) -> Vec<Line<'static>> {
        let visible = room.clamp(1, self.options.len());
        let cursor = self.cursor.unwrap_or(0);
        let lowest = (cursor + 1).saturating_sub(visible);
        let highest = cursor.min(self.options.len() - visible);
        self.top
            .set(self.top.get().clamp(lowest, highest.max(lowest)));
        self.visible.set(visible);
        let shown = self.options.iter().enumerate();
        let shown = shown.skip(self.top.get()).take(visible);
        shown
            .map(|(index, option)| self.line(index, option, columns, theme))
            .collect()
    }

    fn line(&self, index: usize, option: &Choice, columns: usize, theme: Theme) -> Line<'static> {
        let number = if index < NUMBERED {
            format!("{}  ", index + 1)
        } else {
            "   ".into()
        };
        let label = clean(option.label.trim());
        let label = if label.is_empty() {
            "(no name)".into()
        } else {
            fit(&label, columns.saturating_sub(BEFORE))
        };
        if Some(index) == self.cursor {
            let cursor = Span::styled(CURSOR, theme.here());
            let text = Span::styled(format!("{number}{label}"), theme.selected());
            return Line::from(vec![cursor, Span::raw(" "), text]);
        }
        Line::from(vec![
            Span::raw("  "),
            Span::styled(number, theme.key()),
            Span::raw(label),
        ])
    }

    /// How many entries were drawn.
    pub fn visible(&self) -> usize {
        self.visible.get()
    }

    /// The keys, and at the right which entries are visible if not all are.
    pub fn keys(&self, hints: &[Hint], columns: usize, theme: Theme) -> Line<'static> {
        let mut line: Line = hints.iter().flat_map(|hint| hint.draw(theme)).collect();
        let position = self.position();
        let gap = columns.saturating_sub(line.width() + width(&position));
        if !position.is_empty() && gap > 0 {
            line.push_span(Span::raw(" ".repeat(gap)));
            line.push_span(Span::styled(position, theme.dim()));
        }
        line
    }

    fn position(&self) -> String {
        let (top, all) = (self.top.get(), self.options.len());
        let end = top + self.visible.get();
        if end - top == all {
            return String::new();
        }
        format!("{}-{end} of {all}", top + 1)
    }
}
