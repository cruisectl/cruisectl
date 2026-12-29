//! Models of Ollama that suit this computer as agents. Below the list stands what is bad about
//! the one under the cursor, and how to get it.

use std::cell::RefCell;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::list::{Entry, ListState};
use super::table::{Column, Group, Table};
use super::words::notice;
use super::{Screen, View};
use crate::domain::local_models::{
    ANY_MODEL, ESTIMATES, ModelsPage, NONE_SUITS, SLOW, SMALL, SuitedModel, SuitedModels,
};
use crate::domain::{Action, Snapshot, Subject};
use crate::ui::Cmd;
use crate::ui::app::Effect;
use crate::ui::hits::{Pane, Spot};
use crate::ui::text::{clean, wrap};

const COLUMNS: [Column; 5] = [
    Column::Name,
    Column::Right,
    Column::Extra,
    Column::Right,
    Column::Reason,
];
const COPIED: &str = "Copied. Add it to a repo in your settings, once Ollama has the model.";
const NOTHING_TO_COPY: &str = "There is nothing to copy here.";
const TOO_SMALL: &str = "The window is too small for the rest.";
/// The list keeps so many rows, however much there is to say.
const LEAST_ROWS: u16 = 6;

pub(super) fn screen() -> Box<dyn Screen> {
    Box::new(ModelsScreen {
        list: ListState::new(),
        notice: None,
        seen: RefCell::default(),
    })
}

struct ModelsScreen {
    list: ListState<String>,
    notice: Option<String>,
    /// From the last frame, since commands come without it.
    seen: RefCell<Vec<SuitedModel>>,
}

struct Row<'a>(&'a SuitedModel);

impl Entry for Row<'_> {
    type Id = String;

    fn id(&self) -> String {
        self.0.name.clone()
    }

    fn spot(&self) -> Spot {
        Spot::Model(self.0.name.clone())
    }

    fn texts(&self) -> Vec<&str> {
        vec![&self.0.name]
    }
}

impl Row<'_> {
    fn cells(&self, view: &View) -> Vec<Span<'static>> {
        let Self(model) = self;
        vec![
            Span::raw(clean(&model.name)),
            Span::raw(model.size()),
            Span::raw(model.place.words()),
            Span::raw(format!("{:.0} tokens/s", model.speed.round())),
            Span::styled(model.note(), view.theme.warning()),
        ]
    }
}

impl ModelsScreen {
    fn update(&self) {
        let seen = self.seen.borrow();
        let rows: Vec<_> = seen.iter().map(Row).collect();
        self.list.update(&rows);
    }

    /// What `Copy` takes: the line for the settings.
    fn line(&self) -> Option<String> {
        self.update();
        let name = self.list.current()?;
        let seen = self.seen.borrow();
        let model = seen.iter().find(|model| model.name == name);
        model.map(SuitedModel::entry)
    }
}

/// Each line of the text in rows of so many columns.
fn say(text: &str, columns: usize, style: Style) -> Vec<Line<'static>> {
    let rows = text.lines().flat_map(|line| wrap(&clean(line), columns));
    rows.map(|row| Line::styled(row, style)).collect()
}

/// What the list is based on, and what may be missing in it.
fn head(found: &SuitedModels, view: &View, columns: usize) -> Vec<Line<'static>> {
    let mut lines = say(&found.computer.words(), columns, Style::new());
    let problems = [found.list.problem().map(String::from), found.not_judged()];
    for problem in problems.into_iter().flatten() {
        lines.extend(say(&problem, columns, view.theme.warning()));
    }
    lines
}

/// About this model.
fn foot(model: &SuitedModel, command: &str, view: &View, columns: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for (is_so, text) in [(model.is_small, SMALL), (model.is_slow(), SLOW)] {
        if is_so {
            lines.extend(say(text, columns, view.theme.warning()));
        }
    }
    lines.extend(say(ESTIMATES, columns, view.theme.dim()));
    let how = format!("To download one for agents, run in a terminal: {command}");
    lines.extend(say(&how, columns, Style::new()));
    lines
}

/// Not more rows than there is room for, and a word if some are missing.
fn fit(mut lines: Vec<Line<'static>>, room: u16, view: &View) -> Vec<Line<'static>> {
    let room = usize::from(room);
    if room == 0 {
        return Vec::new();
    }
    if lines.len() > room {
        lines.truncate(room.saturating_sub(1));
        lines.push(Line::styled(TOO_SMALL, view.theme.warning()));
    }
    lines
}

fn height(lines: usize) -> u16 {
    u16::try_from(lines).unwrap_or(u16::MAX)
}

impl Screen for ModelsScreen {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        let columns = usize::from(area.width);
        let state = view
            .looks
            .state(&Subject::LocalModels, view.now, view.theme);
        let mut above = state.map_or_else(Vec::new, |(text, style)| say(&text, columns, style));
        let Some(ModelsPage { found, command }) = view.looks.local_models() else {
            self.seen.borrow_mut().clear();
            return frame.render_widget(Paragraph::new(above), area);
        };
        self.seen.borrow_mut().clone_from(&found.models);
        self.update();
        above.extend(head(found, view, columns));
        if found.models.is_empty() {
            above.push(Line::default());
            above.extend(say(NONE_SUITS, columns, Style::new()));
            above.extend(say(ANY_MODEL, columns, Style::new()));
            return frame.render_widget(Paragraph::new(fit(above, area.height, view)), area);
        }
        // Each with an empty row beside the list. The longest text counts, so that the list
        // doesn't jump. The one above is what can get long, and it keeps a row to say so.
        let most = area.height.saturating_sub(LEAST_ROWS);
        let texts = found
            .models
            .iter()
            .map(|model| foot(model, command, view, columns));
        let longest = texts.map(|text| text.len()).max().unwrap_or(0);
        let bottom = (height(longest) + 1).min(most.saturating_sub(2));
        let top = (height(above.len()) + 1).min(most - bottom);
        let parts = [
            Constraint::Length(top),
            Constraint::Fill(1),
            Constraint::Length(bottom),
        ];
        let [head, list, below] = Layout::vertical(parts).areas(area);
        let above = fit(above, head.height.saturating_sub(1), view);
        frame.render_widget(Paragraph::new(above), head);
        let groups = [Group {
            name: "Models".into(),
            note: found.models.len().to_string(),
            entries: found.models.iter().map(Row).collect(),
            empty: NONE_SUITS,
        }];
        let table = Table {
            list: &self.list,
            groups: &groups,
            columns: &COLUMNS,
            empty: None,
            wraps: true,
        };
        table.draw(frame, list, view, |row| row.cells(view));
        let current = self.list.current();
        let model = current.and_then(|name| found.models.iter().find(|model| model.name == name));
        if let Some(model) = model {
            let room = below.height.saturating_sub(1);
            let mut lines = fit(foot(model, command, view, columns), room, view);
            lines.insert(0, Line::default());
            frame.render_widget(Paragraph::new(lines), below);
        }
    }

    fn on_cmd(&mut self, cmd: Cmd, _: &Snapshot) -> Vec<Effect> {
        self.update();
        self.notice = None;
        if cmd == Cmd::Copy {
            let line = self.line();
            let said = line.as_ref().map_or(NOTHING_TO_COPY, |_| COPIED);
            self.notice = Some(said.into());
            return line.map(Effect::Copy).into_iter().collect();
        }
        if !self.list.on_cmd(cmd) {
            self.notice = notice(cmd, self.list.is_filtered());
        }
        Vec::new()
    }

    fn plan(&self, _: Cmd, _: &Snapshot) -> Option<Action> {
        None
    }

    fn has_match(&self, _: &Snapshot) -> bool {
        self.update();
        self.list.has_match()
    }

    fn name_of_back(&self) -> Option<&'static str> {
        self.list.name_of_back()
    }

    fn available(&self, _: &Snapshot) -> Vec<Cmd> {
        let copy = self.line().map(|_| Cmd::Copy);
        let hints = self.list.hints();
        let all = copy.into_iter().chain(hints);
        all.chain([Cmd::Reload]).collect()
    }

    fn set_filter(&mut self, filter: &str) {
        self.list.set_filter(filter);
    }

    fn select(&mut self, spot: &Spot, _: &Snapshot) -> bool {
        self.update();
        matches!(spot, Spot::Model(name) if self.list.go_to(name))
    }

    fn wheel(&mut self, _: &Pane, lines: isize, _: &Snapshot) {
        self.list.turn_wheel(lines);
    }

    fn looks_at(&self, _: &Snapshot) -> Vec<Subject> {
        vec![Subject::LocalModels]
    }

    fn name_of(&self, cmd: Cmd) -> Option<&'static str> {
        match cmd {
            Cmd::Copy => Some("Copy the line for the settings"),
            Cmd::Reload => Some("Look again"),
            _ => None,
        }
    }

    fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }
}
