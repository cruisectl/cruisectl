//! The rules that an AI suggests for each repo, from what reviewers say again and again.
//!
//! cruisectl writes none of them down. The page shows all that somebody needs to decide.

mod page;
mod rows;

use std::cell::RefCell;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::list::ListState;
use super::table::{Column, Group, Table};
use super::words::notice;
use super::{Screen, View};
use crate::domain::rule::{RuleSuggestion, RulesPage};
use crate::domain::{Action, Snapshot, Subject};
use crate::ui::Cmd;
use crate::ui::app::Effect;
use crate::ui::hits::{Pane, RuleRow, Spot};
use crate::ui::text::wrap;
use rows::{Repo, Row};

const COLUMNS: [Column; 5] = [
    Column::Sign,
    Column::Name,
    Column::Left,
    Column::Reason,
    Column::Right,
];
const NONE: &str = "Your settings name no repo. Add one there, and it shows up here.";
const PR_BELOW: &str = "Press {browser} to open the pull request of this comment.";
const ALL_BELOW: &str = "All of it stands below the list.";

pub(super) fn screen() -> Box<dyn Screen> {
    Box::new(RulesScreen {
        list: ListState::new(),
        open: None,
        notice: None,
        seen: RefCell::default(),
    })
}

pub struct RulesScreen {
    list: ListState<String>,
    /// The page that covers the list.
    open: Option<OpenRules>,
    notice: Option<String>,
    /// From the last frame, since commands come without it.
    seen: RefCell<SeenRules>,
}

struct OpenRules {
    repo: String,
    rows: ListState<RuleRow>,
    /// Those that show what stands behind them.
    unfolded: Vec<RuleRow>,
}

#[derive(Default)]
struct SeenRules {
    /// `None` until the engine has told them.
    repos: Option<Vec<String>>,
    /// Of the open repo.
    page: Option<RulesPage>,
}

/// What the user can decide about a suggestion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleWish {
    Decline(Box<RuleSuggestion>),
    TakeBack {
        rule: Box<RuleSuggestion>,
        /// The newest answer has it too, so the user can decide about it again.
        comes_back: bool,
    },
}

impl RulesScreen {
    /// The repo that a command is for.
    pub fn repo(&self) -> Option<String> {
        match &self.open {
            Some(open) => Some(open.repo.clone()),
            None => self.list.current(),
        }
    }

    /// Takes over what the engine has told, for the commands.
    fn take(&self, view: &View) {
        let mut seen = self.seen.borrow_mut();
        let repos = view.looks.repos();
        if seen.repos.as_deref() != repos {
            seen.repos = repos.map(<[String]>::to_vec);
        }
        let open = self.open.as_ref();
        let page = open.and_then(|open| view.looks.rules(&open.repo));
        if seen.page.as_ref() != page {
            seen.page = page.cloned();
        }
    }

    fn update(&self) {
        let seen = self.seen.borrow();
        if let Some(open) = &self.open {
            let groups = seen.page.iter().flat_map(|page| open.groups(page));
            let rows: Vec<Row> = groups.flat_map(|group| group.entries).collect();
            open.rows.update(&rows);
        }
        let names = seen.repos.iter().flatten();
        let rows: Vec<_> = names.map(|name| Repo::named(name)).collect();
        self.list.update(&rows);
    }

    /// What `tell` finds out about the row under the cursor of an open page.
    fn at_cursor<T>(&self, tell: impl FnOnce(&RulesPage, &RuleRow) -> Option<T>) -> Option<T> {
        self.update();
        let row = self.open.as_ref()?.rows.current()?;
        tell(self.seen.borrow().page.as_ref()?, &row)
    }

    /// What the user can decide about the row under the cursor.
    pub fn wish(&self) -> Option<RuleWish> {
        self.at_cursor(|page, row| match row {
            RuleRow::Suggested(it) => Some(RuleWish::Decline(it.clone())),
            RuleRow::Declined(it) => {
                let mut newest = page.rules.answer.iter();
                Some(RuleWish::TakeBack {
                    rule: it.clone(),
                    comes_back: newest.any(|answer| answer.said.good.contains(it)),
                })
            }
            RuleRow::Behind(..) | RuleRow::Why(_) | RuleRow::LastLook | RuleRow::Missing(_) => None,
        })
    }

    /// Whether the cursor is on a comment, which belongs to a pull request.
    pub fn is_on_comment(&self) -> bool {
        self.at_cursor(|_, row| rows::source(row).map(|_| ()))
            .is_some()
    }

    /// The pull request of the comment under the cursor. The address comes from the engine.
    pub fn link(&self) -> Option<String> {
        self.at_cursor(|page, row| {
            let pr = &rows::source(row)?.pr;
            let site = page.site.as_deref()?;
            Some(format!("{site}/{}/pull/{}", pr.repo, pr.number))
        })
    }

    fn unfolds(&self) -> Option<RuleRow> {
        self.at_cursor(|_, row| rows::has_more(row).then(|| row.clone()))
    }

    fn draw_list(&self, frame: &mut Frame, area: Rect, view: &View) {
        let state = view.looks.state(&Subject::Repos, view.now, view.theme);
        let area = draw_above(frame, area, state.into_iter().collect());
        let Some(names) = view.looks.repos() else {
            return;
        };
        let entries = names.iter().map(|name| Repo::of(name, view.looks));
        let groups = [Group {
            name: "Repos".into(),
            note: names.len().to_string(),
            entries: entries.collect(),
            empty: NONE,
        }];
        let table = Table {
            list: &self.list,
            groups: &groups,
            columns: &COLUMNS,
            empty: names.is_empty().then_some(NONE),
            wraps: true,
        };
        table.draw(frame, area, view, |row| row.cells(view.now, view.theme));
    }
}

impl OpenRules {
    fn groups(&self, page: &RulesPage) -> Vec<Group<Row>> {
        rows::groups(page, &self.unfolded)
    }

    fn turn(&mut self, row: RuleRow) {
        if self.unfolded.contains(&row) {
            self.unfolded.retain(|open| *open != row);
        } else {
            self.unfolded.push(row);
        }
    }
}

/// Draws lines about all of it. Returns what is left below.
fn draw_above(frame: &mut Frame, area: Rect, texts: Vec<(String, Style)>) -> Rect {
    if texts.is_empty() {
        return area;
    }
    let columns = usize::from(area.width);
    let lines = texts.into_iter().flat_map(|(text, style)| {
        let rows = wrap(&text, columns).into_iter();
        rows.map(move |row| Line::styled(row, style))
    });
    let lines: Vec<Line> = lines.chain([Line::default()]).collect();
    let height = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    // The rest keeps some room, however long a reason is.
    let height = height.min(area.height / 2);
    let [top, rest] =
        Layout::vertical([Constraint::Length(height), Constraint::Fill(1)]).areas(area);
    frame.render_widget(Paragraph::new(lines), top);
    rest
}

impl Screen for RulesScreen {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        self.take(view);
        match &self.open {
            Some(open) => page::draw(frame, area, view, open),
            None => self.draw_list(frame, area, view),
        }
    }

    fn on_cmd(&mut self, cmd: Cmd, _: &Snapshot) -> Vec<Effect> {
        self.update();
        self.notice = None;
        let list_does_it = match &mut self.open {
            Some(open) => open.rows.on_cmd(cmd),
            None => self.list.on_cmd(cmd),
        };
        if list_does_it {
            return Vec::new();
        }
        let unfolds = self.unfolds();
        match (cmd, &mut self.open) {
            (Cmd::Back, open @ Some(_)) => *open = None,
            (Cmd::Open, None) if self.list.current().is_some() => {
                self.open = self.list.current().map(|repo| OpenRules {
                    repo,
                    rows: ListState::new(),
                    unfolded: Vec::new(),
                });
                self.seen.borrow_mut().page = None;
            }
            (Cmd::Open, Some(open)) if open.rows.current().is_some() => {
                if let Some(row) = unfolds {
                    open.turn(row);
                    return Vec::new();
                }
                let text = if self.is_on_comment() {
                    PR_BELOW
                } else {
                    ALL_BELOW
                };
                self.notice = Some(text.into());
            }
            (Cmd::Copy, _) => {
                if let Some((text, said)) = self.at_cursor(rows::copied) {
                    self.notice = Some(said.into());
                    return vec![Effect::Copy(text)];
                }
                self.notice = Some("There is nothing to copy here.".into());
            }
            (_, open) => {
                let is_filtered = match open {
                    Some(open) => open.rows.is_filtered(),
                    None => self.list.is_filtered(),
                };
                self.notice = notice(cmd, is_filtered);
            }
        }
        Vec::new()
    }

    fn plan(&self, _: Cmd, _: &Snapshot) -> Option<Action> {
        None
    }

    fn has_match(&self, _: &Snapshot) -> bool {
        self.update();
        match &self.open {
            Some(open) => open.rows.has_match(),
            None => self.list.has_match(),
        }
    }

    fn name_of_back(&self) -> Option<&'static str> {
        match &self.open {
            Some(open) => open.rows.name_of_back(),
            None => self.list.name_of_back(),
        }
    }

    fn ends_something(&self) -> bool {
        self.open.is_some() || self.name_of_back().is_some()
    }

    fn available(&self, _: &Snapshot) -> Vec<Cmd> {
        self.update();
        let Some(open) = &self.open else {
            let own = [Cmd::Open, Cmd::Rerun, Cmd::Reload].into_iter();
            let own = own.filter(|_| self.list.current().is_some());
            return own.chain(self.list.hints()).collect();
        };
        let stop = self.wish().map(|_| Cmd::Stop);
        let more = self.unfolds().map(|_| Cmd::Open);
        let browser = self.is_on_comment().then_some(Cmd::Browser);
        let copy = self.at_cursor(rows::copied).map(|_| Cmd::Copy);
        let own = [Some(Cmd::Back), more, stop, browser, Some(Cmd::Rerun), copy];
        let hints = open.rows.hints().into_iter();
        let hints = hints.filter(|cmd| *cmd != Cmd::Back);
        own.into_iter()
            .flatten()
            .chain(hints)
            .chain([Cmd::Reload])
            .collect()
    }

    fn set_filter(&mut self, filter: &str) {
        match &mut self.open {
            Some(open) => open.rows.set_filter(filter),
            None => self.list.set_filter(filter),
        }
    }

    fn select(&mut self, spot: &Spot, _: &Snapshot) -> bool {
        self.update();
        match (spot, &self.open) {
            (Spot::RulesOf(repo), None) => self.list.go_to(repo),
            (Spot::Rule(row), Some(open)) => open.rows.go_to(row),
            _ => false,
        }
    }

    fn wheel(&mut self, _: &Pane, lines: isize, _: &Snapshot) {
        match &mut self.open {
            Some(open) => open.rows.turn_wheel(lines),
            None => self.list.turn_wheel(lines),
        }
    }

    fn looks_at(&self, _: &Snapshot) -> Vec<Subject> {
        if let Some(open) = &self.open {
            return vec![Subject::Rules(open.repo.clone())];
        }
        let seen = self.seen.borrow();
        let repos = seen.repos.iter().flatten().cloned().map(Subject::Rules);
        [Subject::Repos].into_iter().chain(repos).collect()
    }

    fn rules(&self) -> Option<&RulesScreen> {
        Some(self)
    }

    fn name_of(&self, cmd: Cmd) -> Option<&'static str> {
        let open = self.open.as_ref()?;
        Some(match cmd {
            Cmd::Stop => match self.wish()? {
                RuleWish::Decline(_) => "Decline",
                RuleWish::TakeBack { .. } => "Take back",
            },
            Cmd::Open => {
                let row = self.unfolds()?;
                if open.unfolded.contains(&row) {
                    "Show less"
                } else {
                    rows::name_of_more(&row)
                }
            }
            Cmd::Browser => "Open pull request",
            _ => return None,
        })
    }

    fn why_not(&self, cmd: Cmd) -> Option<&'static str> {
        Some(match cmd {
            Cmd::Rerun | Cmd::Reload => "go to a repo first",
            Cmd::Stop => "go to a suggestion first",
            Cmd::Copy => "nothing here is to copy",
            Cmd::Browser => "go to a comment first",
            _ => return None,
        })
    }

    fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }
}
