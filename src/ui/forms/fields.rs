//! Several fields one below the other, of which one has the keys, or the last row, which sends
//! them.

use std::cmp::Ordering;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::ui::app::hints::Hint;
use crate::ui::hits::{Hits, Target};
use crate::ui::screens::View;
use crate::ui::screens::post::Area;
use crate::ui::screens::prompt::input::Input;
use crate::ui::signs;
use crate::ui::text::{clean, fit, pad, width};
use crate::ui::theme::Theme;

/// Before the number of a row of a long text, in what a click names. No line of text can
/// look like that. The name of a short text stands between two of them.
const ROW: char = '\n';
const GAP: &str = "   ";
/// Before each row, for the sign of the cursor.
const MARGIN: u16 = 2;
/// What `Enter` says on the last field.
const THEN_SEND: &str = "To send it, press Tab and then Enter.";
/// So many rows more than one the long text gets before what stands above it is left out.
const MORE_OF_TEXT: u16 = 2;
/// Stands in an empty text.
const MARKDOWN: &str = "Markdown.";
/// Stands in an empty line without the keys, so that nobody takes it for one that is missing.
const EMPTY: &str = "empty";

/// The app takes `F2` for the first one.
const SEND_KEYS: &str = "Ctrl+s or F2";
/// Stands there instead once somebody has typed on the last row.
const TYPED_BESIDE: &str = "Shift+Tab goes back, Ctrl+s or F2 does it.";
pub const SEND: KeyEvent = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL);
pub const EDIT: KeyEvent = KeyEvent::new(KeyCode::Char('e'), KeyModifiers::CONTROL);

#[derive(Debug)]
enum Value {
    Line(Input),
    /// One of these, by its place.
    Choice(Vec<&'static str>, usize),
    /// Takes all the rows that are left, so it is always the last one. The other text stands
    /// there as long as it is empty.
    Text(Area, &'static str),
}

#[derive(Debug)]
struct Field {
    name: &'static str,
    value: Value,
}

#[derive(Debug, Default)]
pub struct Fields {
    all: Vec<Field>,
    /// The place of the one with the keys. Behind them all it is the row that sends them, if
    /// there is one.
    focus: usize,
    has_send: bool,
    /// Somebody has typed on the last row. They think that they are still in a text, so their
    /// next `Enter` would send the half of it.
    is_typed_beside: bool,
}

impl Fields {
    #[must_use]
    pub fn line(self, name: &'static str, text: &str) -> Self {
        let mut input = Input::default();
        input.set(text.into());
        self.with(name, Value::Line(input))
    }

    #[must_use]
    pub fn choice(self, name: &'static str, options: Vec<&'static str>, chosen: usize) -> Self {
        self.with(name, Value::Choice(options, chosen))
    }

    #[must_use]
    pub fn long(self, name: &'static str, text: &str) -> Self {
        self.long_or(name, text, MARKDOWN)
    }

    /// `empty` stands there before the first letter.
    #[must_use]
    pub fn long_or(self, name: &'static str, text: &str, empty: &'static str) -> Self {
        self.with(name, Value::Text(Area::new(text.into()), empty))
    }

    /// The last one is a row that sends them, for terminals that keep `Ctrl+s` for themselves.
    #[must_use]
    pub fn and_send(self) -> Self {
        // Without a field, nothing has the keys at first. An Enter too many would send it.
        let focus = self.focus.max(usize::from(self.all.is_empty()));
        Self {
            has_send: true,
            focus,
            ..self
        }
    }

    /// None of them has the keys, because something else in the form has them.
    pub fn rest(&mut self) {
        self.focus = self.all.len() + 1;
    }

    /// The first one has the keys.
    pub fn begin(&mut self) {
        self.focus = 0;
    }

    pub fn is_resting(&self) -> bool {
        self.focus > self.all.len()
    }

    /// Tab, or back, in a form with something above them that takes the keys as well.
    pub fn on_tab_beside(&mut self, key: KeyEvent) {
        let is_end = if key.code == KeyCode::BackTab {
            self.focus == 0
        } else {
            self.focus + 1 == self.stops()
        };
        if is_end {
            self.rest();
        } else {
            self.on_key(key);
        }
    }

    pub fn is_at_send(&self) -> bool {
        self.has_send && self.focus == self.all.len()
    }

    /// Whether this key sends them.
    pub fn sends(&self, key: KeyEvent) -> bool {
        let is_enter = key.code == KeyCode::Enter && key.modifiers.is_empty();
        key == SEND || (is_enter && self.is_at_send() && !self.is_typed_beside)
    }

    /// Whether they can go out at all. If not, there is no last row, and its keys go back to
    /// the last field.
    pub fn let_send(&mut self, can_send: bool) {
        if !can_send && self.is_at_send() {
            self.focus = self.all.len().saturating_sub(1);
        }
        self.has_send = can_send;
    }

    /// The hint for that. `what` is the verb that the last row has too.
    pub(in crate::ui) fn send_hint(&self, what: &'static str) -> Option<Hint> {
        let is_enter = self.is_at_send() && !self.is_typed_beside;
        let key = if is_enter { "Enter" } else { "Ctrl+s" };
        let hint = Hint::new(key, what, Target::Key(SEND));
        self.has_send.then_some(hint)
    }

    /// Why `Enter` doesn't go on from here. Whoever holds it, or presses it once too often,
    /// would send them from the last row, and not every terminal tells that a key is held.
    pub fn stops_enter(&self, key: KeyEvent) -> Option<&'static str> {
        let is_last = self.has_send && self.focus + 1 == self.all.len();
        let is_text = matches!(self.all.last()?.value, Value::Text(..));
        (key.code == KeyCode::Enter && is_last && !is_text).then_some(THEN_SEND)
    }

    /// So many rows they need, to show each one with a row of the long text.
    pub fn least_rows(&self) -> u16 {
        let gap = self.all.len() > 1 && self.has_text();
        u16::try_from(self.all.len() + usize::from(gap)).unwrap_or(u16::MAX)
    }

    /// The same with some rows more for the long text, if there is one.
    pub fn good_rows(&self) -> u16 {
        let more = if self.has_text() { MORE_OF_TEXT } else { 0 };
        self.least_rows().saturating_add(more)
    }

    fn has_text(&self) -> bool {
        let is_long = |field: &Field| matches!(field.value, Value::Text(..));
        self.all.iter().any(is_long)
    }

    pub fn send_row(&self, what: &'static str) -> Option<SendRow> {
        self.has_send.then(|| SendRow {
            what,
            has_focus: self.is_at_send(),
            is_typed_beside: self.is_at_send() && self.is_typed_beside,
        })
    }

    fn stops(&self) -> usize {
        self.all.len() + usize::from(self.has_send)
    }

    fn with(mut self, name: &'static str, value: Value) -> Self {
        // It may come while the keys are on the last row, and they stay there.
        self.focus += usize::from(self.is_at_send());
        self.all.push(Field { name, value });
        self
    }

    /// The keys go to this one now.
    #[must_use]
    pub fn at(mut self, name: &str) -> Self {
        self.focus = self.place(name).unwrap_or(self.focus);
        self
    }

    fn place(&self, name: &str) -> Option<usize> {
        self.all.iter().position(|field| field.name == name)
    }

    /// Empty if there is no such text.
    pub fn text(&self, name: &str) -> &str {
        match self.place(name).map(|at| &self.all[at].value) {
            Some(Value::Line(input)) => input.text(),
            Some(Value::Text(area, _)) => area.text(),
            Some(Value::Choice(..)) | None => "",
        }
    }

    pub fn set(&mut self, name: &str, text: &str) {
        let Some(at) = self.place(name) else {
            return;
        };
        match &mut self.all[at].value {
            Value::Line(input) => input.set(text.into()),
            Value::Text(area, _) => *area = Area::new(text.into()),
            Value::Choice(..) => {}
        }
    }

    pub fn chosen(&self, name: &str) -> Option<usize> {
        match &self.all[self.place(name)?].value {
            Value::Choice(_, at) => Some(*at),
            _ => None,
        }
    }

    /// Takes a choice away, and says what was chosen. If it had the keys, the first field gets
    /// them.
    pub fn take_choice(&mut self, name: &str) -> Option<usize> {
        let chosen = self.chosen(name)?;
        let at = self.place(name)?;
        self.all.remove(at);
        match self.focus.cmp(&at) {
            Ordering::Less => {}
            Ordering::Equal => self.focus = 0,
            Ordering::Greater => self.focus -= 1,
        }
        Some(chosen)
    }

    fn long_text(&mut self) -> Option<&mut Area> {
        self.all
            .iter_mut()
            .find_map(|field| match &mut field.value {
                Value::Text(area, _) => Some(area),
                _ => None,
            })
    }

    /// What the user's editor gets.
    pub fn to_edit(&self) -> Option<String> {
        self.all.iter().find_map(|field| match &field.value {
            Value::Text(area, _) => Some(area.text().into()),
            _ => None,
        })
    }

    /// The user doesn't know this text yet, so they read it from its start.
    pub fn read_from_start(&mut self) {
        if let Some(area) = self.long_text() {
            area.point(0, 0);
        }
    }

    /// Into the long text, wherever the keys are. They go there too.
    pub fn paste_long(&mut self, text: &str) {
        let is_long = |field: &Field| matches!(field.value, Value::Text(..));
        self.focus = self.all.iter().position(is_long).unwrap_or(self.focus);
        self.on_paste(text);
    }

    /// What came back from it.
    pub fn edited(&mut self, text: String) {
        if let Some(area) = self.long_text() {
            *area = Area::new(text);
        }
    }

    /// Scrolls the long text, wherever the keys are. They stay there, because whoever reads on
    /// doesn't look where they go.
    pub fn on_wheel(&mut self, key: KeyCode) {
        if let Some(area) = self.long_text() {
            area.on_key(key.into());
        }
    }

    pub fn on_key(&mut self, key: KeyEvent) {
        self.is_typed_beside =
            self.is_at_send() && !self.all.is_empty() && types_beside(key, self.is_typed_beside);
        let count = self.stops().max(1);
        let last = self.all.len().saturating_sub(1);
        let Some(field) = self.all.get_mut(self.focus) else {
            match key.code {
                KeyCode::Tab => self.focus = 0,
                // Without a last row, there is nothing between the last field and what is
                // beside them.
                KeyCode::BackTab | KeyCode::Up => {
                    self.focus = self.focus.min(self.stops()).saturating_sub(1);
                }
                _ => {}
            }
            return;
        };
        match (key.code, &mut field.value) {
            (KeyCode::Tab, _) => self.focus = (self.focus + 1) % count,
            (KeyCode::BackTab, _) => self.focus = (self.focus + count - 1) % count,
            (_, Value::Text(area, _)) => {
                // From its first row, the cursor goes on to the field above.
                if key.code == KeyCode::Up && area.place().row == 0 {
                    self.focus = self.focus.saturating_sub(1);
                } else {
                    area.on_key(key);
                }
            }
            (KeyCode::Enter, _) => self.focus = (self.focus + 1).min(last),
            (KeyCode::Down, _) => self.focus = (self.focus + 1).min(count - 1),
            (KeyCode::Up, _) => self.focus = self.focus.saturating_sub(1),
            (_, Value::Line(input)) => input.on_key(key),
            (KeyCode::Right | KeyCode::Char(' '), Value::Choice(options, at)) => {
                *at = (*at + 1) % options.len().max(1);
            }
            (KeyCode::Left, Value::Choice(options, at)) => {
                *at = (*at + options.len().max(1) - 1) % options.len().max(1);
            }
            (_, Value::Choice(..)) => {}
        }
    }

    /// `false` if the option isn't here.
    pub fn on_choice(&mut self, id: &str) -> bool {
        let named = self.all.iter_mut().enumerate();
        for (place, field) in named {
            if let Value::Choice(options, at) = &mut field.value {
                let found = options
                    .iter()
                    .position(|option| option_id(field.name, option) == id);
                if let Some(found) = found {
                    *at = found;
                    self.focus = place;
                    return true;
                }
            }
        }
        false
    }

    pub fn on_point(&mut self, text: &str, limit: usize, column: usize) {
        let row = text.strip_prefix(ROW).and_then(|row| row.parse().ok());
        for (place, field) in self.all.iter_mut().enumerate() {
            match (&mut field.value, row) {
                (Value::Text(area, _), Some(row)) => area.point(row, column),
                (Value::Line(input), None) if line_id(field.name, input.text()) == text => {
                    let text = input.text().to_string();
                    input.point(&text, limit, column);
                }
                _ => continue,
            }
            self.focus = place;
            return;
        }
    }

    pub fn on_paste(&mut self, text: &str) {
        match self.all.get_mut(self.focus).map(|field| &mut field.value) {
            Some(Value::Line(input)) => input.insert(text),
            Some(Value::Text(area, _)) => area.insert(text),
            Some(Value::Choice(..)) | None => {}
        }
    }

    /// The keys that work in all of them.
    pub(in crate::ui) fn hints(&self) -> Vec<Hint> {
        let is_choice = matches!(
            self.all.get(self.focus).map(|field| &field.value),
            Some(Value::Choice(..))
        );
        let hints = [
            (
                self.stops() > 1 || self.focus >= self.stops(),
                Hint::new("Tab", "Next", Target::key(KeyCode::Tab)),
            ),
            (
                is_choice,
                Hint::new("\u{2192}", "Change", Target::key(KeyCode::Right)),
            ),
            (
                self.to_edit().is_some() && !self.is_at_send(),
                Hint::new("Ctrl+e", "Editor", Target::Key(EDIT)),
            ),
        ];
        let hints = hints.into_iter().filter(|(works, _)| *works);
        hints.map(|(_, hint)| hint).collect()
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        let is_long = |field: &&Field| matches!(field.value, Value::Text(..));
        let names = self.all.iter().filter(|field| !is_long(field));
        let names = names.map(|field| width(field.name)).max().unwrap_or(0);
        let [margin, area] = beside_margin(area);
        let mut rows = area.rows().zip(margin.rows());
        for (place, field) in self.all.iter().enumerate() {
            let has_focus = place == self.focus;
            let style = if has_focus {
                view.theme.here()
            } else {
                view.theme.dim()
            };
            let name = Span::styled(format!("{}{GAP}", pad(field.name, names)), style);
            match &field.value {
                Value::Line(input) => {
                    let Some((row, sign)) = rows.next() else {
                        return;
                    };
                    draw_sign(frame, sign, has_focus, view.theme, view.hits);
                    draw_line(frame, row, (field.name, name), input, has_focus, view);
                }
                Value::Choice(options, at) => {
                    let Some((row, sign)) = rows.next() else {
                        return;
                    };
                    draw_choice(frame, row, name, (field.name, options, *at), view);
                    draw_sign(frame, sign, has_focus, view.theme, view.hits);
                }
                Value::Text(text, empty) => {
                    // A blank row stands above it if there is anything else.
                    let above = u16::from(place > 0);
                    let used = u16::try_from(place).unwrap_or(0) + above;
                    let below = |area: Rect| Rect {
                        y: area.y + used.min(area.height),
                        height: area.height.saturating_sub(used),
                        ..area
                    };
                    let row = draw_long(frame, below(area), (text, empty), has_focus, view);
                    let sign = below(margin).rows().nth(row.unwrap_or(0));
                    draw_sign(
                        frame,
                        sign.unwrap_or_default(),
                        row.is_some(),
                        view.theme,
                        view.hits,
                    );
                    return;
                }
            }
        }
    }
}

/// Whether the last row stays closed to `Enter` after this key on it, until another one shows
/// that the user knows where the keys go. `before` is what this was before the key.
pub fn types_beside(key: KeyEvent, before: bool) -> bool {
    match key.code {
        KeyCode::Char(_) | KeyCode::Backspace | KeyCode::Delete => true,
        KeyCode::Enter => before,
        _ => false,
    }
}

/// The row below the fields that sends them.
#[derive(Debug, Clone, Copy)]
pub struct SendRow {
    /// The verb.
    pub what: &'static str,
    pub has_focus: bool,
    /// See [`Fields`].
    pub is_typed_beside: bool,
}

impl SendRow {
    pub fn draw(self, frame: &mut Frame, row: Rect, theme: Theme, hits: &Hits) {
        let [sign, row] = beside_margin(row);
        draw_sign(frame, sign, self.has_focus, theme, hits);
        let style = if self.has_focus {
            theme.here()
        } else {
            Style::new()
        };
        let what = Span::styled(self.what, style);
        let keys = if self.is_typed_beside {
            Span::styled(format!("{GAP}{TYPED_BESIDE}"), theme.warning())
        } else {
            Span::styled(format!("{GAP}{SEND_KEYS}"), theme.dim())
        };
        let line = Line::from(vec![what, keys]);
        hits.add_row(row, [(line.width(), Some(Target::Key(SEND)))]);
        frame.render_widget(line, row);
    }
}

/// The column for the sign of the cursor, and the rest.
pub fn beside_margin(area: Rect) -> [Rect; 2] {
    Layout::horizontal([Constraint::Length(MARGIN), Constraint::Fill(1)]).areas(area)
}

/// The sign of the cursor, in the first row of its column.
pub fn draw_sign(frame: &mut Frame, area: Rect, has_focus: bool, theme: Theme, hits: &Hits) {
    if has_focus && !area.is_empty() {
        let row = Rect { height: 1, ..area };
        frame.render_widget(Span::styled(signs::CURSOR, theme.here()), row);
        hits.choose(row);
    }
}

fn option_id(name: &str, option: &str) -> String {
    format!("{name}: {option}")
}

/// Two short texts can be the same.
fn line_id(name: &str, text: &str) -> String {
    format!("{ROW}{name}{ROW}{text}")
}

fn draw_line(
    frame: &mut Frame,
    row: Rect,
    (of, name): (&str, Span<'static>),
    input: &Input,
    has_focus: bool,
    view: &View,
) {
    // The cursor behind the text needs a column too.
    let used = name.width();
    let limit = usize::from(row.width).saturating_sub(used + 1);
    let (before, after) = input.visible(limit);
    let column = to_u16(used + width(before));
    let value = if input.text().is_empty() && !has_focus {
        Span::styled(EMPTY, view.theme.dim())
    } else {
        Span::raw(format!("{before}{after}"))
    };
    let line = Line::from(vec![name, value]);
    frame.render_widget(line, row);
    if has_focus {
        frame.set_cursor_position(Position::new(row.x + column, row.y));
    }
    let text = Target::Input {
        text: line_id(of, input.text()),
        limit,
    };
    view.hits
        .add_row(row, [(used, None), (limit + 1, Some(text))]);
}

fn draw_choice(
    frame: &mut Frame,
    row: Rect,
    name: Span<'static>,
    (of, options, at): (&str, &[&'static str], usize),
    view: &View,
) {
    const BETWEEN: &str = "   ";
    let mut parts = vec![(name.width(), None)];
    let mut line = vec![name];
    for (place, option) in options.iter().enumerate() {
        let is_chosen = place == at;
        // Also without colors.
        let text = if is_chosen {
            format!("[{option}]")
        } else {
            format!(" {option} ")
        };
        let target = Target::Choice(option_id(of, option));
        parts.extend([(width(&text), Some(target)), (BETWEEN.len(), None)]);
        line.push(if is_chosen {
            Span::styled(text, view.theme.selected())
        } else {
            Span::raw(text)
        });
        line.push(BETWEEN.into());
    }
    frame.render_widget(Line::from(line), row);
    view.hits.add_row(row, parts);
}

/// Says if there is more below. Some of these texts are from others, and nobody should send
/// what they haven't seen. Returns the row in which the cursor is, if it has the keys.
fn draw_long(
    frame: &mut Frame,
    area: Rect,
    (text, empty): (&Area, &str),
    has_focus: bool,
    view: &View,
) -> Option<usize> {
    let columns = usize::from(area.width).saturating_sub(1);
    let all = text.count_rows(columns);
    if all <= usize::from(area.height) {
        return draw_text(frame, area, (text, empty), has_focus, view);
    }
    let [area, last] = Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(area);
    let below = all - text.view(columns, usize::from(area.height)).end;
    let more = match below {
        0 => String::new(),
        1 => "1 more row below".into(),
        _ => format!("{below} more rows below"),
    };
    frame.render_widget(Line::styled(fit(&more, columns), view.theme.dim()), last);
    draw_text(frame, area, (text, empty), has_focus, view)
}

/// Returns the row in which the cursor is, if it has the keys.
fn draw_text(
    frame: &mut Frame,
    area: Rect,
    (text, empty): (&Area, &str),
    has_focus: bool,
    view: &View,
) -> Option<usize> {
    if area.is_empty() {
        return None;
    }
    // The cursor behind the last letter needs a column too.
    let columns = usize::from(area.width).saturating_sub(1);
    let visible = text.view(columns, usize::from(area.height));
    let rows = text.rows();
    let row_at = |row: usize| Target::Input {
        text: format!("{ROW}{row}"),
        limit: columns,
    };
    view.hits.add(area, row_at(rows.len().saturating_sub(1)));
    if text.text().is_empty() {
        let line = Line::styled(fit(empty, columns), view.theme.dim());
        frame.render_widget(line, area);
    }
    for (at, row) in visible.clone().zip(area.rows()) {
        frame.render_widget(Line::raw(text.shown(&rows[at])), row);
        view.hits.add(row, row_at(at));
    }
    has_focus.then(|| {
        let place = text.place();
        let row = place.row.saturating_sub(visible.start);
        let x = (area.x + to_u16(place.column)).min(area.right().saturating_sub(1));
        frame.set_cursor_position(Position::new(x, area.y + to_u16(row)));
        row
    })
}

fn to_u16(number: usize) -> u16 {
    u16::try_from(number).unwrap_or(0)
}

/// A text of others in one row, with a sign at the end if it is longer.
pub fn one_row(text: &str, columns: usize) -> String {
    let words: Vec<_> = text.split_whitespace().collect();
    fit(&clean(&words.join(" ")), columns)
}
