//! The menu of everything that the user can do: what is possible now, and why the rest
//! isn't. Typing searches in it.

use std::cell::Cell;

use crossterm::event::{KeyCode, KeyEvent};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};

use super::dialogs::Dialog;
use super::hints::{Hint, place};
use super::menu::Picked;
use super::possible::{Offers, is_general, is_move};
use super::shown::Shown;
use super::subject::Subject;
use super::{App, Effect};
use crate::ui::Cmd;
use crate::ui::below;
use crate::ui::entries::{Entry, entries};
use crate::ui::find::{Findable, Found, find};
use crate::ui::forms::start::list::{is_arrow, scrolled};
use crate::ui::hits::{Hits, Pane, Target};
use crate::ui::key::{Key, display};
use crate::ui::screens::prompt::input::Input;
use crate::ui::signs::CURSOR;
use crate::ui::text::{fit, pad, width};
use crate::ui::theme::Theme;

const SEARCH: &str = "Search ";
const NOT_NOW: &str = "Not possible now";
const NOTHING: &str = "Nothing fits. Try another word.";
/// Before the texts, with room for the cursor.
const INDENT: &str = "    ";
const GAP: usize = 2;
/// The longest reason, so that they all begin in one column.
const REASON: usize = 28;
/// Longer keys of the user give way to the text.
const LONGEST_KEY: usize = 14;

#[derive(Debug)]
struct Row {
    text: &'static str,
    /// In which other words it can be found.
    words: Vec<String>,
    commands: &'static [&'static str],
    keys: Vec<Vec<Key>>,
    /// Why it isn't possible now.
    why: Option<&'static str>,
    target: Target,
}

impl Row {
    fn findable(&self) -> Findable<'_> {
        let words = self.words.iter().map(String::as_str);
        Findable {
            texts: std::iter::once(self.text).chain(words).collect(),
            commands: self.commands,
            keys: &self.keys,
        }
    }

    /// What starts it without the menu.
    fn shown_key(&self) -> String {
        let key = self.keys.first().map(|keys| display(keys));
        let command = || self.commands.first().map(|name| format!(":{name}"));
        key.or_else(command).unwrap_or_default()
    }
}

#[derive(Debug)]
pub(super) struct AllActions {
    title: String,
    /// Those that are possible come first.
    rows: Vec<Row>,
    /// What the rows are for.
    subject: Subject,
    search: Input,
    /// The places of the rows that fit, in their order on the screen.
    found: Vec<usize>,
    /// Among `found`. Nothing is chosen at first, so that a stray `Enter` does nothing.
    cursor: Option<usize>,
    /// Whether the last key was an arrow, so that the user reads the rows.
    is_reading: bool,
    /// The first visible line of the last frame.
    top: Cell<usize>,
    shown: Shown,
}

enum Listed {
    Blank,
    Heading,
    /// A place in `found`.
    Row(usize),
}

impl AllActions {
    fn new(title: String, rows: Vec<Row>, subject: Subject) -> Self {
        Self {
            title,
            found: (0..rows.len()).collect(),
            rows,
            subject,
            search: Input::default(),
            cursor: None,
            is_reading: false,
            top: Cell::new(0),
            shown: Shown::default(),
        }
    }

    pub fn takes_answers(&self, now: Timestamp) -> bool {
        self.shown.takes_answers(now)
    }

    /// Letters count at once, because who knows the menu types on. Only what runs
    /// something has to wait for the first moment to pass.
    pub fn on_key(&mut self, event: KeyEvent, now: Timestamp) -> Picked {
        self.is_reading = is_arrow(event);
        match event.code {
            KeyCode::Esc => return Picked::Closed,
            KeyCode::Enter => return self.pick(now),
            KeyCode::Down => self.move_to(self.cursor.map_or(0, |at| at + 1)),
            KeyCode::Up => self.move_to(self.cursor.map_or(0, |at| at.saturating_sub(1))),
            // The key that opens it repeats while it is held down.
            KeyCode::Char(' ') if self.search.text().is_empty() => {}
            _ => self.edit(|search| search.on_key(event)),
        }
        Picked::Nothing
    }

    pub fn on_paste(&mut self, text: &str) {
        self.is_reading = false;
        self.edit(|search| search.insert(text));
    }

    pub fn point(&mut self, text: &str, limit: usize, column: usize) {
        self.is_reading = false;
        self.search.point(text, limit, column);
    }

    /// Chooses the row with this ID. `false` if it isn't there any more.
    pub fn select(&mut self, id: &str) -> bool {
        let row = id.parse::<usize>().ok();
        let at = self.found.iter().position(|found| Some(*found) == row);
        self.cursor = at.or(self.cursor);
        at.is_some()
    }

    fn pick(&self, now: Timestamp) -> Picked {
        let row = self.cursor.and_then(|at| self.found.get(at));
        let row = row.and_then(|row| self.rows.get(*row));
        match row.filter(|_| self.takes_answers(now)) {
            Some(row) => Picked::Target(row.target.clone(), Box::new(self.subject.clone())),
            None => Picked::Nothing,
        }
    }

    fn move_to(&mut self, at: usize) {
        let last = self.found.len().checked_sub(1);
        self.cursor = last.map(|last| at.min(last));
    }

    fn edit(&mut self, change: impl FnOnce(&mut Input)) {
        let before = self.search.text().to_string();
        change(&mut self.search);
        if self.search.text() != before {
            self.look_for_it();
        }
    }

    fn look_for_it(&mut self) {
        let all: Vec<_> = self.rows.iter().map(Row::findable).collect();
        let Found { places, is_guess } = find(self.search.text(), &all);
        // The best one, even if it isn't possible now. Else `Enter` would do something
        // that was meant less.
        let best = places.first().copied();
        let is_meant = !is_guess && !self.search.text().trim().is_empty();
        let is_possible = |row: &usize| self.rows[*row].why.is_none();
        let (possible, others): (Vec<_>, Vec<_>) = places.into_iter().partition(is_possible);
        self.found = [possible, others].concat();
        let chosen = self.found.iter().position(|row| Some(*row) == best);
        self.cursor = chosen.filter(|_| is_meant);
        self.top.set(0);
    }

    fn listed(&self) -> Vec<Listed> {
        let is_possible = |row: &&usize| self.rows[**row].why.is_none();
        let possible = self.found.iter().filter(is_possible).count();
        let mut listed: Vec<_> = (0..possible).map(Listed::Row).collect();
        if possible < self.found.len() {
            if possible > 0 {
                listed.push(Listed::Blank);
            }
            listed.push(Listed::Heading);
            listed.extend((possible..self.found.len()).map(Listed::Row));
        }
        listed
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, theme: Theme, now: Timestamp, hits: &Hits) {
        self.shown.note(now);
        let inside = below::draw(frame, area, &self.title, theme.here());
        hits.add(area, Target::Pane(Pane::Dialog));
        let row = Constraint::Length(1);
        let rows = [row, row, Constraint::Fill(1), row, row];
        let [search, _, list, _, keys] = Layout::vertical(rows).areas(inside);
        self.draw_search(frame, search, theme, hits);
        if self.found.is_empty() {
            frame.render_widget(
                Line::styled(format!("{INDENT}{NOTHING}"), theme.dim()),
                list,
            );
        } else {
            self.draw_list(frame, list, theme, hits);
        }
        let hints = Self::hints();
        place(hits, keys, &hints);
        let line: Line = hints.iter().flat_map(|hint| hint.draw(theme)).collect();
        frame.render_widget(line, keys);
    }

    fn draw_search(&self, frame: &mut Frame, area: Rect, theme: Theme, hits: &Hits) {
        let is_searched = !self.search.text().trim().is_empty();
        let count = format!("{} of {}", self.found.len(), self.rows.len());
        let count = if is_searched { count } else { String::new() };
        // The cursor behind the text needs a column too.
        let taken = width(SEARCH) + 1 + GAP + width(&count);
        let limit = usize::from(area.width).saturating_sub(taken);
        let (before, after) = self.search.visible(limit);
        let line = Line::from(vec![
            Span::styled(SEARCH, theme.key()),
            Span::raw(format!("{before}{after}")),
        ]);
        frame.render_widget(line, area);
        frame.render_widget(
            Line::from(Span::styled(count, theme.dim())).right_aligned(),
            area,
        );
        let text = Target::Input {
            text: self.search.text().into(),
            limit,
        };
        hits.add_row(area, [(width(SEARCH), None), (limit + 1, Some(text))]);
        if !self.is_reading || self.cursor.is_none() {
            let column = u16::try_from(width(SEARCH) + width(before)).unwrap_or(0);
            frame.set_cursor_position((area.x + column, area.y));
        }
    }

    fn draw_list(&self, frame: &mut Frame, area: Rect, theme: Theme, hits: &Hits) {
        let listed = self.listed();
        let is_chosen = |line: &Listed| matches!(line, Listed::Row(at) if Some(*at) == self.cursor);
        let cursor = listed.iter().position(is_chosen).unwrap_or(0);
        // The heading above the first row belongs to it.
        let is_first = cursor > 0 && matches!(listed[cursor - 1], Listed::Heading);
        scrolled(
            &self.top,
            cursor - usize::from(is_first),
            listed.len(),
            area.height,
        );
        let top = scrolled(&self.top, cursor, listed.len(), area.height);
        let all = self.rows.iter().map(|row| width(&row.shown_key()));
        let keys = all.max().unwrap_or(0).min(LONGEST_KEY);
        for (line, area) in listed.iter().skip(top).zip(area.rows()) {
            let at = match line {
                Listed::Blank => continue,
                Listed::Heading => {
                    frame.render_widget(Line::styled(NOT_NOW, theme.title()), area);
                    continue;
                }
                Listed::Row(at) => *at,
            };
            let row = &self.rows[self.found[at]];
            let has_cursor = self.cursor == Some(at);
            frame.render_widget(line_of(row, has_cursor, keys, area.width, theme), area);
            hits.add(area, Target::Choice(self.found[at].to_string()));
            if has_cursor && self.is_reading {
                hits.choose(area);
            }
        }
    }

    fn hints() -> Vec<Hint> {
        let moves = Hint {
            keys: "Up Down".into(),
            what: "Move",
            target: None,
        };
        let key = |keys: &str, what, code| Hint::new(keys, what, Target::key(code));
        vec![
            moves,
            key("Enter", "Do it", KeyCode::Enter),
            key("Esc", "Close", KeyCode::Esc),
        ]
    }
}

/// The text, why it isn't possible, and its key at the right.
fn line_of(row: &Row, has_cursor: bool, keys: usize, columns: u16, theme: Theme) -> Line<'static> {
    let key = fit(&row.shown_key(), LONGEST_KEY);
    let key = " ".repeat(keys.saturating_sub(width(&key))) + &key;
    let room = usize::from(columns).saturating_sub(width(INDENT) + GAP + keys);
    let text = match row.why {
        None => pad(&fit(row.text, room), room),
        Some(_) => {
            let room = room.saturating_sub(GAP + REASON);
            pad(&fit(row.text, room), room)
        }
    };
    let mark = if has_cursor {
        Span::styled(CURSOR, theme.here())
    } else {
        Span::raw(" ")
    };
    let style = match row.why {
        _ if has_cursor => theme.selected(),
        Some(_) => theme.dim(),
        None => ratatui::style::Style::new(),
    };
    let gap = || Span::raw(" ".repeat(GAP));
    let mut spans = vec![
        mark,
        Span::raw(&INDENT[1..]),
        Span::styled(text, style),
        gap(),
    ];
    if let Some(why) = row.why {
        spans.push(Span::styled(pad(&fit(why, REASON), REASON), theme.dim()));
        spans.push(gap());
    }
    spans.push(Span::styled(key, theme.key()));
    Line::from(spans)
}

/// Where a row belongs. Smaller is further up.
fn order(cmd: Cmd, why: Option<&str>, offers: &Offers) -> (bool, u8, usize) {
    let group = match cmd {
        _ if is_move(cmd) => 2,
        _ if is_general(cmd) => 1,
        _ => 0,
    };
    let place = offers.place(cmd).filter(|_| group == 0);
    (why.is_some(), group, place.unwrap_or(usize::MAX))
}

impl App {
    /// For the key and for `:menu`.
    pub(super) fn open_all_actions(&mut self) {
        // The help is about nothing that something could be done with.
        self.help = None;
        let subject = self.subject();
        let title = match subject.name() {
            Some(name) => match name.strip_prefix("This ") {
                Some(rest) => format!("Menu for this {rest}"),
                None => format!("Menu for {name}"),
            },
            None => "Menu".into(),
        };
        let offers = self.offers();
        let entries = entries(self.board()).into_iter();
        let entries = entries.filter(|entry| !entry.cmd.is_later() && entry.cmd != Cmd::Menu);
        let mut rows: Vec<_> = entries
            .filter_map(|entry| {
                let row = self.row(&entry, &offers)?;
                Some((order(entry.cmd, row.why, &offers), row))
            })
            .collect();
        rows.sort_by_key(|(order, _)| *order);
        let rows = rows.into_iter().map(|(_, row)| row).collect();
        let menu = AllActions::new(title, rows, subject);
        self.dialogs.push_front(Dialog::All(Box::new(menu)));
    }

    fn row(&self, entry: &Entry, offers: &Offers) -> Option<Row> {
        let mut bindings = self.keymap.bindings().iter();
        let binding = bindings.find(|binding| binding.action.cmd == entry.cmd);
        // That of the command says more, because it never had to fit beside a key.
        let text = entry.command_text().or(entry.key_text())?;
        let words = entry.key_text().into_iter().map(str::to_string);
        let words = words.chain(offers.names(entry.cmd).map(str::to_string));
        Some(Row {
            text,
            words: words.collect(),
            commands: entry.command.map_or(&[], |command| command.names),
            keys: binding.map_or(Vec::new(), |binding| binding.keys.clone()),
            why: self.why_not(entry.cmd, offers),
            target: match entry.cmd {
                // They come with what the user types behind them, or have to be confirmed.
                Cmd::AskAi => Target::Typed(":ai"),
                Cmd::Shutdown => Target::Typed(":shutdown"),
                cmd => self.offer(cmd),
            },
        })
    }

    /// Runs what was chosen in the menu, unless that would be for something else by now.
    pub(super) fn on_action(&mut self, target: Target, subject: &Subject) -> Vec<Effect> {
        if matches!(target, Target::Cmd(cmd) if !self.is_still_meant(cmd)) {
            self.say_changed();
            return Vec::new();
        }
        self.on_chosen(target, subject)
    }
}
