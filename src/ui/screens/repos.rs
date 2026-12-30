//! What each repo of the settings lacks before agents work in it, and the page of one repo.

mod page;
mod rows;

use std::cell::RefCell;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::list::ListState;
use super::table::{Column, Group, Table};
use super::words::notice;
use super::{Screen, View};
use crate::domain::repo_check::{RepoNeed, RepoPage, RepoPoint, RepoRequest, RepoWay};
use crate::domain::{Action, Snapshot, Subject};
use crate::ui::Cmd;
use crate::ui::app::Effect;
use crate::ui::hits::{Pane, Spot};
use crate::ui::text::wrap;
use rows::Row;
pub(in crate::ui) use rows::gaps;

const COLUMNS: [Column; 5] = [
    Column::Sign,
    Column::Name,
    Column::Left,
    Column::Reason,
    Column::Right,
];
const NONE: &str = "Your settings name no repo. Add one there, and it shows up here.";
const COPIED_LINE: &str = "Copied. Add it to this repo in your settings.";
const COPIED_OUTPUT: &str = "Copied the end of what the last run wrote.";
const NOT_HERE: &str = "This repo isn't checked yet.";
const NOTHING_RUNS: &str = "No tests run for this repo.";
const RUN_ALREADY: &str = "The tests of this repo run already.";

pub(super) fn screen() -> Box<dyn Screen> {
    Box::new(ReposScreen {
        list: ListState::new(),
        open: None,
        notice: None,
        seen: RefCell::default(),
    })
}

pub struct ReposScreen {
    list: ListState<String>,
    /// The page that covers the list.
    open: Option<OpenRepo>,
    notice: Option<String>,
    /// From the last frame, since commands come without it.
    seen: RefCell<SeenRepos>,
}

struct OpenRepo {
    name: String,
    points: ListState<RepoNeed>,
}

#[derive(Default)]
struct SeenRepos {
    /// `None` until the engine has told them.
    names: Option<Vec<String>>,
    pages: Vec<RepoPage>,
}

impl ReposScreen {
    /// The repo that a command is for.
    fn repo(&self) -> Option<String> {
        match &self.open {
            Some(open) => Some(open.name.clone()),
            None => self.list.current(),
        }
    }

    fn with_page<T>(&self, tell: impl FnOnce(&RepoPage) -> T) -> Option<T> {
        let repo = self.repo()?;
        let seen = self.seen.borrow();
        let mut pages = seen.pages.iter();
        pages.find(|page| page.repo == repo).map(tell)
    }

    /// The one under the cursor of an open page.
    fn point(&self) -> Option<RepoPoint> {
        let what = self.open.as_ref()?.points.current()?;
        self.with_page(|page| page.point(what).cloned())?
    }

    /// Takes over what the engine has told, for the commands.
    fn take(&self, view: &View) {
        let mut seen = self.seen.borrow_mut();
        let names = view.looks.repos();
        if seen.names.as_deref() != names {
            seen.names = names.map(<[String]>::to_vec);
        }
        let known = seen.names.iter().flatten();
        let open = self.open.as_ref().map(|open| &open.name);
        let extra = open.filter(|open| known.clone().all(|name| name != *open));
        let pages = known
            .chain(extra)
            .filter_map(|name| view.looks.repo(name))
            .cloned();
        seen.pages = pages.collect();
    }

    /// The names of all of them, and no pages.
    fn update(&self) {
        let seen = self.seen.borrow();
        if let Some(open) = &self.open {
            let mut pages = seen.pages.iter();
            let page = pages.find(|page| page.repo == open.name);
            let rows: Vec<_> = page.iter().flat_map(|page| rows::points(page)).collect();
            open.points.update(&rows);
        }
        let names = seen.names.iter().flatten();
        let rows: Vec<_> = names.map(|name| Row::named(name)).collect();
        self.list.update(&rows);
    }

    /// What to send for this command, or why not. `None` if it is another one.
    pub fn request(&self, cmd: Cmd) -> Option<Result<RepoRequest, String>> {
        let repo = self.repo()?;
        Some(match cmd {
            Cmd::Rerun => self
                .why_not_run()
                .map_or(Ok(RepoRequest::RunTests(repo)), Err),
            Cmd::Stop if self.runs_now() => Ok(RepoRequest::StopTests(repo)),
            Cmd::Stop => Err(NOTHING_RUNS.into()),
            Cmd::Reload => Ok(RepoRequest::LookAgain(repo)),
            _ => return None,
        })
    }

    /// Whether the tests of this repo run right now.
    fn runs_now(&self) -> bool {
        self.with_page(RepoPage::is_tested_now).unwrap_or(false)
    }

    fn why_not_run(&self) -> Option<String> {
        if self.runs_now() {
            return Some(RUN_ALREADY.into());
        }
        self.with_page(RepoPage::why_not_run)
            .unwrap_or_else(|| Some(NOT_HERE.into()))
    }

    /// The rules, if the cursor is on them, or else the repo itself. It comes from the engine.
    pub fn link(&self) -> Option<String> {
        let address = self.with_page(|page| page.address.clone())??;
        let is_rule = self.point().is_some_and(|point| {
            matches!(point.what, RepoNeed::RequiredChecks | RepoNeed::Protection)
        });
        Some(if is_rule {
            // Its settings show them too, but only to those who may change them.
            format!("{address}/rules")
        } else {
            address
        })
    }

    /// The repo, if the cursor is on its guide and an agent could write that.
    pub fn lacks_guide(&self) -> Option<String> {
        let point = self.point()?;
        let is_missing = matches!(point.way, Some(RepoWay::NewFile(_)));
        let is_it = point.what == RepoNeed::Guide && is_missing;
        is_it.then(|| self.repo())?
    }

    /// What `Copy` takes, and what to say about it.
    fn text(&self) -> Option<(String, &'static str)> {
        let point = self.point()?;
        if let Some(RepoWay::Setting(line)) = &point.way {
            return Some((line.to_string(), COPIED_LINE));
        }
        if point.what != RepoNeed::MainRun {
            return None;
        }
        let output = self.with_page(|page| {
            let last = page.runs.last.as_ref()?;
            let output = last.last_part()?.seen.output.clone();
            (!output.trim().is_empty()).then_some(output)
        });
        Some((output??, COPIED_OUTPUT))
    }

    fn draw_list(&self, frame: &mut Frame, area: Rect, view: &View) {
        let at = Subject::Repos;
        let state = view.looks.state(&at, view.now, view.theme);
        let area = draw_above(frame, area, state.into_iter().collect());
        let Some(names) = view.looks.repos() else {
            return;
        };
        let entries: Vec<Row> = names.iter().map(|name| Row::of(name, view.looks)).collect();
        let groups = [Group {
            name: "Repos".into(),
            note: names.len().to_string(),
            entries,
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

/// Draws lines about all of it. Returns what is left below.
fn draw_above(frame: &mut Frame, area: Rect, texts: Vec<(String, ratatui::style::Style)>) -> Rect {
    if texts.is_empty() {
        return area;
    }
    let columns = usize::from(area.width);
    let mut lines: Vec<Line> = texts
        .into_iter()
        .flat_map(|(text, style)| {
            let rows = wrap(&text, columns).into_iter();
            rows.map(move |row| Line::styled(row, style))
        })
        .collect();
    lines.push(Line::default());
    let height = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    // The rest keeps some room, however long a reason is.
    let height = height.min(area.height / 2);
    let [top, rest] =
        Layout::vertical([Constraint::Length(height), Constraint::Fill(1)]).areas(area);
    frame.render_widget(Paragraph::new(lines), top);
    rest
}

impl Screen for ReposScreen {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        self.take(view);
        match &self.open {
            Some(open) => page::draw(frame, area, view, (&open.name, &open.points)),
            None => self.draw_list(frame, area, view),
        }
    }

    fn on_cmd(&mut self, cmd: Cmd, _: &Snapshot) -> Vec<Effect> {
        self.update();
        self.notice = None;
        let is_filtered = match &self.open {
            Some(open) => open.points.is_filtered(),
            None => self.list.is_filtered(),
        };
        let is_done = match &mut self.open {
            Some(open) => open.points.on_cmd(cmd),
            None => self.list.on_cmd(cmd),
        };
        if is_done {
            return Vec::new();
        }
        match cmd {
            Cmd::Back if self.open.is_some() => self.open = None,
            Cmd::Open if self.open.is_none() && self.list.current().is_some() => {
                let points = ListState::new();
                let name = self.list.current().unwrap_or_default();
                self.open = Some(OpenRepo { name, points });
            }
            Cmd::Copy => {
                if let Some((text, said)) = self.text() {
                    self.notice = Some(said.into());
                    return vec![Effect::Copy(text)];
                }
                self.notice = Some("There is nothing to copy here.".into());
            }
            _ => self.notice = notice(cmd, is_filtered),
        }
        Vec::new()
    }

    fn plan(&self, _: Cmd, _: &Snapshot) -> Option<Action> {
        None
    }

    fn has_match(&self, _: &Snapshot) -> bool {
        self.update();
        match &self.open {
            Some(open) => open.points.has_match(),
            None => self.list.has_match(),
        }
    }

    fn name_of_back(&self) -> Option<&'static str> {
        match &self.open {
            Some(open) => open.points.name_of_back(),
            None => self.list.name_of_back(),
        }
    }

    fn ends_something(&self) -> bool {
        self.open.is_some() || self.name_of_back().is_some()
    }

    fn available(&self, _: &Snapshot) -> Vec<Cmd> {
        self.update();
        if self.repo().is_none() {
            return self.list.hints();
        }
        let (back, hints) = match &self.open {
            Some(open) => {
                let hints = open.points.hints().into_iter();
                (
                    Some(Cmd::Back),
                    hints.filter(|cmd| *cmd != Cmd::Back).collect(),
                )
            }
            None => (None, self.list.hints()),
        };
        let open = self.open.is_none().then_some(Cmd::Open);
        let copy = self.text().map(|_| Cmd::Copy);
        let run = self.why_not_run().is_none().then_some(Cmd::Rerun);
        let stop = self.runs_now().then_some(Cmd::Stop);
        let link = self.link().map(|_| Cmd::Browser);
        let story = self.lacks_guide().map(|_| Cmd::NewStory);
        let first = [back, open, story, copy, stop, run].into_iter().flatten();
        first
            .chain(hints)
            .chain(link)
            .chain([Cmd::Reload])
            .collect()
    }

    fn set_filter(&mut self, filter: &str) {
        match &mut self.open {
            Some(open) => open.points.set_filter(filter),
            None => self.list.set_filter(filter),
        }
    }

    fn select(&mut self, spot: &Spot, _: &Snapshot) -> bool {
        self.update();
        match (spot, &self.open) {
            (Spot::Repo(name), None) => self.list.go_to(name),
            (Spot::RepoPoint(what), Some(open)) => open.points.go_to(what),
            _ => false,
        }
    }

    fn wheel(&mut self, _: &Pane, lines: isize, _: &Snapshot) {
        match &mut self.open {
            Some(open) => open.points.turn_wheel(lines),
            None => self.list.turn_wheel(lines),
        }
    }

    fn looks_at(&self, _: &Snapshot) -> Vec<Subject> {
        if let Some(open) = &self.open {
            return vec![Subject::Repo(open.name.clone())];
        }
        let seen = self.seen.borrow();
        let repos = seen.names.iter().flatten().cloned().map(Subject::Repo);
        [Subject::Repos].into_iter().chain(repos).collect()
    }

    fn repos(&self) -> Option<&ReposScreen> {
        Some(self)
    }

    fn name_of(&self, cmd: Cmd) -> Option<&'static str> {
        let is_line = || self.text().is_some_and(|(_, said)| said == COPIED_LINE);
        Some(match cmd {
            Cmd::Rerun => "Run the tests",
            Cmd::Stop => "Stop the tests",
            Cmd::Copy if is_line() => "Copy the line",
            Cmd::Copy => "Copy the output",
            Cmd::Reload => "Check again",
            Cmd::NewStory if self.lacks_guide().is_some() => "Make a story",
            _ => return None,
        })
    }

    fn why_not(&self, cmd: Cmd) -> Option<&'static str> {
        Some(match cmd {
            Cmd::Rerun => "its tests can't run now",
            Cmd::Stop => "none of its tests run",
            Cmd::Copy => "nothing here is to copy",
            Cmd::Browser | Cmd::Reload => "go to a repo first",
            _ => return None,
        })
    }

    fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }
}
