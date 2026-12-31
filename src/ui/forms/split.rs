//! Where the user changes how an AI would split a pull request. It stays on this computer.

use std::cell::Cell;

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::Frame;
use ratatui::layout::Rect;

use super::start::list::{columns_of_row, draw_input, row_line, scrolled};
use super::start::page::{LEAST_INSIDE, Page};
use super::{Form, FormStep};
use crate::domain::{
    KnownSplit, ProposedPart, ProposedSplit, SplitChange, Toward, has_enough_files,
};
use crate::ui::app::hints::Hint;
use crate::ui::hits::Target;
use crate::ui::screens::View;
use crate::ui::screens::detail::shorten::{Long, fit_with};
use crate::ui::screens::detail::split::KnownFiles;
use crate::ui::screens::prompt::input::Input;
use crate::ui::text::clean;

const ABOUT: &str = "Only you see this, and it changes nothing on GitHub. Each part should need only \
                     those above it.";
const LEFT: &str = "In none of the parts";
const TITLE: &str = "Title > ";
const TOO_FEW: &str = "With fewer than two parts, nothing is split.";
const NO_FILES: &str = "At least two parts need a file.";
const NO_NEXT: &str = "There is no part after this one.";
const NO_TITLE: &str = "Write a title of at most 200 characters.";
const END: &str = "It can't go any further.";
const IS_LEFT: &str = "It is in none of the parts already. K puts it into the last one.";
const LOSES: &str = "Throw your changes of the parts away?";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Part(usize),
    /// The place of the file, below its part, or below those that are in none.
    File(Option<usize>, usize),
}

/// What is in a row of the list. The heading is nothing that the user can change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    Row(Row),
    Left,
}

#[derive(Debug)]
struct SplitForm {
    /// With the commit that it is about, and the parts as the user saw them first.
    change: SplitChange,
    /// The parts as the user has them now, with all that is known about the files.
    split: ProposedSplit,
    at: Row,
    /// The title that the user types for the part under the cursor.
    title: Option<Input>,
    problem: Option<&'static str>,
    top: Cell<usize>,
}

pub fn open(known: &KnownSplit) -> Box<dyn Form> {
    let mut split = known.said.clone();
    // So they are here as soon as the user changes something.
    split.by_ai = Some(split.proposed().to_vec());
    Box::new(SplitForm {
        change: SplitChange {
            pr: known.pr.clone(),
            head: known.head.clone(),
            seen: split.parts.clone(),
            parts: Vec::new(),
        },
        split,
        at: Row::Part(0),
        title: None,
        problem: None,
        top: Cell::new(0),
    })
}

impl SplitForm {
    fn lines(&self) -> Vec<Line> {
        let mut lines = Vec::new();
        for (index, part) in self.split.parts.iter().enumerate() {
            lines.push(Line::Row(Row::Part(index)));
            let files = part.files.iter();
            lines.extend(files.map(|file| Line::Row(Row::File(Some(index), *file))));
        }
        let uses = self.split.uses();
        let left = uses.iter().enumerate().filter(|(_, uses)| **uses == 0);
        let left: Vec<Line> = left
            .map(|(file, _)| Line::Row(Row::File(None, file)))
            .collect();
        if !left.is_empty() {
            lines.push(Line::Left);
            lines.extend(left);
        }
        lines
    }

    fn step(&mut self, down: bool) {
        let lines = self.lines();
        let rows: Vec<Row> = lines
            .into_iter()
            .filter_map(|line| match line {
                Line::Row(row) => Some(row),
                Line::Left => None,
            })
            .collect();
        let now = rows.iter().position(|row| *row == self.at).unwrap_or(0);
        let next = if down { now + 1 } else { now.saturating_sub(1) };
        if let Some(row) = rows.get(next) {
            self.at = *row;
        }
    }

    fn is_changed(&self) -> bool {
        self.split.parts != self.change.seen
    }

    fn part_here(&self) -> Option<(usize, &ProposedPart)> {
        match self.at {
            Row::Part(part) => self.split.parts.get(part).map(|its| (part, its)),
            Row::File(..) => None,
        }
    }

    fn keep(&mut self) -> FormStep {
        if !self.is_changed() {
            return FormStep::Close;
        }
        if !has_enough_files(&self.split.parts) && self.split.parts != self.split.proposed() {
            self.problem = Some(NO_FILES);
            return FormStep::Stay;
        }
        FormStep::KeepSplit(Box::new(SplitChange {
            parts: self.split.parts.clone(),
            ..self.change.clone()
        }))
    }

    fn rename(&mut self) {
        if let Some((_, part)) = self.part_here() {
            let mut title = Input::default();
            title.set(clean(&part.title));
            self.title = Some(title);
        }
    }

    /// Whether the typed title is another one than the part has.
    fn has_typed(&self) -> bool {
        let both = self.title.as_ref().zip(self.part_here());
        both.is_some_and(|(title, (_, part))| title.text() != clean(&part.title))
    }

    fn take_title(&mut self) {
        let Row::Part(part) = self.at else {
            return;
        };
        let Some(title) = &self.title else {
            return;
        };
        if !self.has_typed() || self.split.rename(part, title.text()) {
            self.title = None;
        } else {
            self.problem = Some(NO_TITLE);
        }
    }

    fn join(&mut self) {
        let Row::Part(part) = self.at else {
            return;
        };
        if !self.split.join(part) {
            let is_last = part + 1 == self.split.parts.len();
            self.problem = Some(if is_last { NO_NEXT } else { TOO_FEW });
        }
    }

    /// A part goes, or a file goes out of its part.
    fn drop_here(&mut self) {
        match self.at {
            Row::Part(part) => {
                if self.split.drop_part(part) {
                    self.at = Row::Part(part.min(self.split.parts.len() - 1));
                } else {
                    self.problem = Some(TOO_FEW);
                }
            }
            Row::File(from, file) => self.move_file(file, from, None),
        }
    }

    fn move_here(&mut self, toward: Toward) {
        match self.at {
            Row::Part(part) => match self.split.move_part(part, toward) {
                Some(to) => self.at = Row::Part(to),
                None => self.problem = Some(END),
            },
            Row::File(from, file) => {
                let last = self.split.parts.len() - 1;
                let to = match (from, toward) {
                    (Some(0), Toward::Start) => return self.problem = Some(END),
                    (Some(part), Toward::Start) => Some(part - 1),
                    (Some(part), Toward::End) => (part < last).then_some(part + 1),
                    (None, Toward::Start) => Some(last),
                    (None, Toward::End) => None,
                };
                self.move_file(file, from, to);
            }
        }
    }

    /// The cursor goes along. A file that is still in another part has its row there.
    fn move_file(&mut self, file: usize, from: Option<usize>, to: Option<usize>) {
        if !self.split.move_file(file, from, to) {
            self.problem = Some(IS_LEFT);
            return;
        }
        let elsewhere = || {
            let has = |part: &ProposedPart| part.files.contains(&file);
            self.split.parts.iter().position(has)
        };
        self.at = Row::File(to.or_else(elsewhere), file);
    }

    fn start_over(&mut self) {
        self.split.parts = self.split.proposed().to_vec();
        self.at = Row::Part(0);
    }

    fn on_title_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Enter => self.take_title(),
            KeyCode::Esc => self.title = None,
            _ => {
                if let Some(title) = &mut self.title {
                    title.on_key(key);
                }
            }
        }
    }

    /// Only the title or the path gives way. What is said about it stays.
    fn text(&self, line: Line, known: &KnownFiles<'_>, columns: usize) -> String {
        let row = match line {
            Line::Left => return LEFT.into(),
            Line::Row(row) => row,
        };
        let (before, long, about) = match row {
            Row::Part(index) => {
                let part = &self.split.parts[index];
                let about = match self.split.twin_of(index) {
                    _ if self.split.is_emptied(index) => "no file".into(),
                    _ if part.files.is_empty() => "no known file".into(),
                    Some(twin) => format!("the same files as part {}", twin + 1),
                    None => known.size_of(part),
                };
                let title = Long::text(clean(&part.title).into());
                (format!("{}. ", index + 1), title, about)
            }
            Row::File(_, file) => {
                let shared = if known.uses[file] > 1 {
                    ", also in another part"
                } else {
                    ""
                };
                let file = &self.split.files[file];
                let path = Long::path(clean(&file.path).into());
                let about = format!("{}{shared}", known.lines_of(file));
                ("   ".into(), path, about)
            }
        };
        let (row, _) = fit_with(
            vec![before.into()],
            long,
            vec![format!(" ({about})").into()],
            columns,
        );
        row.to_string()
    }

    fn draw_lines(&self, frame: &mut Frame, area: Rect, view: &View) {
        let lines = self.lines();
        let is_here = |line: &Line| *line == Line::Row(self.at);
        let cursor = lines.iter().position(is_here).unwrap_or(0);
        let top = scrolled(&self.top, cursor, lines.len(), area.height);
        let known = KnownFiles::of(&self.split);
        for (line, row) in lines.iter().skip(top).zip(area.rows()) {
            let has_cursor = is_here(line);
            let text = self.text(*line, &known, columns_of_row(row.width));
            let line_here = row_line(&text, has_cursor, row.width, view.theme);
            frame.render_widget(line_here, row);
            if let Line::Row(row_here) = line {
                view.hits.add(row, Target::Choice(id(*row_here)));
            }
            if has_cursor {
                view.hits.choose(row);
            }
        }
    }

    fn hints(&self) -> Vec<Hint> {
        let letter =
            |letter: char, what| Hint::key(&letter.to_string(), what, KeyCode::Char(letter));
        if self.title.is_some() {
            return vec![
                Hint::key("Enter", "Take it", KeyCode::Enter),
                Hint::key("Esc", "Leave it", KeyCode::Esc),
            ];
        }
        let mut hints = vec![Hint::key("Enter", "Keep", KeyCode::Enter)];
        match self.at {
            Row::Part(_) => hints.extend([
                letter('r', "Rename"),
                letter('m', "Join"),
                letter('x', "Drop"),
            ]),
            Row::File(Some(_), _) => hints.push(letter('x', "Take out")),
            Row::File(None, _) => {}
        }
        hints.extend([letter('K', "Up"), letter('J', "Down")]);
        if self.split.parts != self.split.proposed() {
            hints.push(letter('o', "Reset"));
        }
        hints.push(Hint::key("Esc", "Cancel", KeyCode::Esc));
        hints
    }
}

/// What a click names.
fn id(row: Row) -> String {
    match row {
        Row::Part(part) => format!("part {part}"),
        Row::File(Some(part), file) => format!("file {file} of {part}"),
        Row::File(None, file) => format!("file {file}"),
    }
}

impl Form for SplitForm {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        let page = Page {
            title: &format!("How to split {}", clean(&self.change.pr.to_string())),
            about: &[ABOUT.into()],
            least_inside: LEAST_INSIDE,
            problem: self.problem,
            send: None,
            hints: &self.hints(),
        };
        let mut inside = page.draw(frame, area, view);
        if let Some(title) = &self.title {
            let row = Rect {
                height: 1,
                ..inside
            };
            draw_input(frame, row, TITLE, title, view);
            inside = Rect {
                y: inside.y.saturating_add(2),
                height: inside.height.saturating_sub(2),
                ..inside
            };
        }
        self.draw_lines(frame, inside, view);
    }

    fn on_key(&mut self, key: KeyEvent) -> FormStep {
        self.problem = None;
        if self.title.is_some() {
            self.on_title_key(key);
            return FormStep::Stay;
        }
        match key.code {
            KeyCode::Esc => return FormStep::Close,
            KeyCode::Enter => return self.keep(),
            KeyCode::Down | KeyCode::Char('j') => self.step(true),
            KeyCode::Up | KeyCode::Char('k') => self.step(false),
            KeyCode::Char('J') => self.move_here(Toward::End),
            KeyCode::Char('K') => self.move_here(Toward::Start),
            KeyCode::Char('r') => self.rename(),
            KeyCode::Char('m') => self.join(),
            KeyCode::Char('x') => self.drop_here(),
            KeyCode::Char('o') => self.start_over(),
            _ => {}
        }
        FormStep::Stay
    }

    fn on_choice(&mut self, chosen: &str, is_double: bool) -> FormStep {
        // The title that is typed belongs to the part under the cursor.
        if self.title.is_some() {
            return FormStep::Stay;
        }
        self.problem = None;
        let mut lines = self.lines().into_iter();
        let row = lines.find_map(|line| match line {
            Line::Row(row) if id(row) == chosen => Some(row),
            _ => None,
        });
        if let Some(row) = row {
            self.at = row;
            if is_double {
                self.rename();
            }
        }
        FormStep::Stay
    }

    fn on_point(&mut self, text: &str, limit: usize, column: usize) {
        if let Some(title) = &mut self.title {
            title.point(text, limit, column);
        }
    }

    fn on_paste(&mut self, text: &str) {
        if let Some(title) = &mut self.title {
            title.insert(text);
        }
    }

    fn has_unkept_text(&self) -> bool {
        self.is_changed() || self.has_typed()
    }

    fn asks_to_leave(&self) -> &'static str {
        LOSES
    }
}
