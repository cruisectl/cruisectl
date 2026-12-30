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
use super::possible::{Offers, is_for_no_item, is_general, is_move};
use super::shown::Shown;
use super::subject::Subject;
use super::{App, Effect, Engine};
use crate::ui::below;
use crate::ui::command::{PaneCmd, ReportCmd, SlidesCmd};
use crate::ui::entries::{Entry, entries};
use crate::ui::find::{Findable, Found, find};
use crate::ui::forms::start::list::{is_arrow, scrolled};
use crate::ui::hits::{Hits, Pane, Target};
use crate::ui::key::{Key, display};
use crate::ui::layout::Flow;
use crate::ui::screens::detail::Tab;
use crate::ui::screens::help;
use crate::ui::screens::prompt::input::Input;
use crate::ui::signs::CURSOR;
use crate::ui::text::{fit, pad, width};
use crate::ui::theme::Theme;
use crate::ui::{Cmd, ScreenId};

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
    cmd: Cmd,
    text: String,
    /// What it does here, if that isn't what it does elsewhere.
    name_here: Option<String>,
    /// In which other words it can be found.
    words: Vec<String>,
    commands: &'static [&'static str],
    keys: Vec<Vec<Key>>,
    /// Why it isn't possible now.
    why: Option<&'static str>,
    /// Whether it changes nothing here but what the user sees.
    only_looks: bool,
    target: Target,
}

impl Row {
    fn findable(&self) -> Findable<'_> {
        let words = self.words.iter().map(String::as_str);
        Findable {
            texts: std::iter::once(&*self.text).chain(words).collect(),
            commands: self.commands,
            keys: &self.keys,
        }
    }

    /// For the mouse. Its place can be another one by the time of a click.
    fn id(&self) -> String {
        format!("{:?}", self.cmd)
    }

    /// What starts it without the menu.
    fn shown_key(&self) -> String {
        let key = self.keys.first().map(|keys| display(keys));
        let command = || self.commands.first().map(|name| format!(":{name}"));
        key.or_else(command).unwrap_or_default()
    }
}

/// What a key did to it.
pub(super) enum Step {
    Nothing,
    Closed,
    Chosen(Box<Chosen>),
}

/// What the user wants, as they have seen it.
pub(super) struct Chosen {
    cmd: Cmd,
    name_here: Option<String>,
    target: Target,
    subject: Subject,
}

#[derive(Debug)]
pub(super) struct AllActions {
    title: String,
    /// Those that are possible come first.
    rows: Vec<Row>,
    /// What the rows are for.
    subject: Subject,
    /// The connection that the rows are for, and whether there was any data.
    made_with: (Engine, bool),
    search: Input,
    /// The places of the rows that fit, in their order on the screen.
    found: Vec<usize>,
    /// Among `found`.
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
    fn new(app: &App) -> Self {
        let subject = app.subject();
        let rows = app.rows();
        let mut new = Self {
            title: title(&subject),
            found: (0..rows.len()).collect(),
            rows,
            subject,
            made_with: app.is_made_with(),
            search: Input::default(),
            cursor: None,
            is_reading: false,
            top: Cell::new(0),
            shown: Shown::default(),
        };
        new.cursor = new.first();
        new
    }

    /// The row that is chosen before the user has said anything. A stray `Enter` runs it,
    /// so it must not change anything.
    fn first(&self) -> Option<usize> {
        let mut rows = self.found.iter().map(|row| &self.rows[*row]);
        rows.position(|row| row.why.is_none() && row.only_looks)
    }

    fn is_searched(&self) -> bool {
        !self.search.text().trim().is_empty()
    }

    pub fn takes_answers(&self, now: Timestamp) -> bool {
        self.shown.takes_answers(now)
    }

    /// Letters count at once, because who knows the menu types on. Only what runs
    /// something has to wait for the first moment to pass.
    pub fn on_key(&mut self, event: KeyEvent, now: Timestamp) -> Step {
        self.is_reading = is_arrow(event);
        match event.code {
            KeyCode::Esc => return Step::Closed,
            KeyCode::Enter => return self.pick(now),
            KeyCode::Down => self.move_to(self.cursor.map_or(0, |at| at + 1)),
            KeyCode::Up => self.move_to(self.cursor.map_or(0, |at| at.saturating_sub(1))),
            // The key that opens it repeats while it is held down.
            KeyCode::Char(' ') if self.search.text().is_empty() => {}
            _ => self.edit(|search| search.on_key(event)),
        }
        Step::Nothing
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
        let mut found = self.found.iter();
        let at = found.position(|row| self.rows[*row].id() == id);
        self.cursor = at.or(self.cursor);
        at.is_some()
    }

    fn chosen(&self) -> Option<&Row> {
        let row = self.cursor.and_then(|at| self.found.get(at))?;
        self.rows.get(*row)
    }

    fn pick(&self, now: Timestamp) -> Step {
        match self.chosen().filter(|_| self.takes_answers(now)) {
            Some(row) => Step::Chosen(Box::new(Chosen {
                cmd: row.cmd,
                name_here: row.name_here.clone(),
                target: row.target.clone(),
                subject: self.subject.clone(),
            })),
            None => Step::Nothing,
        }
    }

    /// Takes these rows, with the same search and the same choice. The user has a moment to
    /// see them before something runs.
    fn renew(&mut self, new: Self) {
        let has_chosen = self.is_reading || self.is_searched();
        let chosen = self.chosen().filter(|_| has_chosen).map(|row| row.cmd);
        let old = std::mem::replace(self, new);
        self.search = old.search;
        self.is_reading = old.is_reading;
        self.look_for_it();
        if !has_chosen {
            return;
        }
        let mut found = self.found.iter();
        self.cursor = chosen.and_then(|cmd| found.position(|row| self.rows[*row].cmd == cmd));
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
        let is_possible = |row: &usize| self.rows[*row].why.is_none();
        let (possible, others): (Vec<_>, Vec<_>) = places.into_iter().partition(is_possible);
        self.found = [possible, others].concat();
        self.cursor = if !self.is_searched() {
            self.first()
        } else if is_guess {
            None
        } else {
            self.found.iter().position(|row| Some(*row) == best)
        };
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
        let count = format!("{} of {}", self.found.len(), self.rows.len());
        let count = if self.is_searched() {
            count
        } else {
            String::new()
        };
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
            hits.add(area, Target::Choice(row.id()));
            if has_cursor && self.is_reading {
                hits.choose(area);
            }
        }
    }

    fn hints() -> Vec<Hint> {
        let key = |keys: &str, what, code| Hint::new(keys, what, Target::key(code));
        vec![
            Hint::moves(),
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
        None => pad(&fit(&row.text, room), room),
        Some(_) => {
            let room = room.saturating_sub(GAP + REASON);
            pad(&fit(&row.text, room), room)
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

/// For what a short text can't name, and how other programs call it.
fn other_words(cmd: Cmd) -> &'static [&'static str] {
    match cmd {
        Cmd::Stop => &[
            "Stop an agent",
            "Cancel a run",
            "Drop a work",
            "Request changes",
            "Kill",
        ],
        Cmd::Status => &["Change the status", "Transition"],
        Cmd::Shell => &["Bash"],
        Cmd::RankUp | Cmd::RankDown => &["Reorder"],
        Cmd::Approve => &["Give a review"],
        Cmd::Rerun => &["Resume", "Continue"],
        // What stands in its form.
        Cmd::Edit => &[
            "Assign", "Assignee", "Labels", "Priority", "Points", "Estimate", "Rename",
        ],
        Cmd::Undo => &["Revert"],
        Cmd::Why => &["Blocked", "Waiting"],
        Cmd::Browser => &["URL", "Web page"],
        Cmd::Copy => &["Clipboard", "Yank"],
        Cmd::Select => &["Visual mode", "Highlight"],
        Cmd::Mute => &["Silence", "Alerts"],
        Cmd::Help => &["Manual"],
        Cmd::Connect => &["Token"],
        Cmd::AskAi => &["Suggest", "Generate"],
        Cmd::OpenPr => &["Push a branch"],
        Cmd::StartRun => &["Deploy"],
        Cmd::Tab(4) => &["Diff"],
        Cmd::Show(ScreenId::Work) => &["Home", "Inbox", "Dashboard"],
        Cmd::Show(ScreenId::Board) => &["Kanban"],
        Cmd::Show(ScreenId::Pipelines) => &["Deployments"],
        Cmd::Show(ScreenId::Log) => &["History", "Activity"],
        Cmd::Show(ScreenId::PutAside) => &["Trash", "Stash", "Archive"],
        Cmd::Report(ReportCmd::Open) => &["Standup"],
        Cmd::Report(ReportCmd::Save) | Cmd::Slides(SlidesCmd::Save) => &["Export"],
        Cmd::Slides(SlidesCmd::Open) => &["Presentation"],
        Cmd::Pane(PaneCmd::Split(Flow::Row)) => &["vsplit"],
        Cmd::Pane(PaneCmd::Split(Flow::Column)) => &["hsplit"],
        Cmd::Pane(PaneCmd::Grow(_) | PaneCmd::Shrink(_)) => &["Resize"],
        _ => &[],
    }
}

/// What stands above the text of an open story.
fn tab_name(cmd: Cmd) -> Option<&'static str> {
    let Cmd::Tab(number) = cmd else { return None };
    let mut tabs = Tab::ALL.into_iter();
    let tab = tabs.find(|tab| tab.index() + 1 == usize::from(number))?;
    Some(tab.name())
}

/// Where a row belongs. Smaller is further up.
fn order(cmd: Cmd, why: Option<&str>, offers: &Offers) -> (bool, u8, usize) {
    let group = match cmd {
        _ if is_move(cmd) => 2,
        _ if is_general(cmd) => 1,
        _ => 0,
    };
    let place = match cmd {
        // It is what most people want, and it is chosen before they have said anything.
        Cmd::Open => Some(0),
        _ => offers.place(cmd).map(|place| place + 1),
    };
    let place = place.filter(|_| group == 0);
    (why.is_some(), group, place.unwrap_or(usize::MAX))
}

fn title(subject: &Subject) -> String {
    match subject.name() {
        Some(name) => match name.strip_prefix("This ") {
            Some(rest) => format!("Menu for this {rest}"),
            None => format!("Menu for {name}"),
        },
        None => "Menu".into(),
    }
}

impl App {
    /// For the key and for `:menu`.
    pub(super) fn open_all_actions(&mut self) {
        // The help is about nothing that something could be done with.
        self.help = None;
        let menu = AllActions::new(self);
        self.front.dialogs.push_front(Dialog::All(Box::new(menu)));
    }

    /// Call this after a change of the connection and after new data. Other data leaves the
    /// rows as they are, because they would move while the user reads them.
    pub(super) fn follow_all_actions(&mut self) {
        let is_it = |dialog: &Dialog| matches!(dialog, Dialog::All(_));
        let Some(at) = self.front.dialogs.iter().position(is_it) else {
            return;
        };
        let new = AllActions::new(self);
        if let Some(Dialog::All(all)) = self.front.dialogs.get_mut(at)
            && all.made_with != new.made_with
        {
            all.renew(new);
        }
    }

    fn is_made_with(&self) -> (Engine, bool) {
        (self.front.engine, self.snapshot.is_some())
    }

    fn rows(&self) -> Vec<Row> {
        let offers = self.offers();
        let entries = entries(self.board()).into_iter();
        let entries = entries.filter(|entry| entry.cmd != Cmd::Menu);
        let mut rows: Vec<_> = entries
            .filter_map(|entry| {
                let row = self.row(&entry, &offers)?;
                Some((order(entry.cmd, row.why, &offers), row))
            })
            .collect();
        rows.sort_by_key(|(order, _)| *order);
        rows.into_iter().map(|(_, row)| row).collect()
    }

    /// What the menu calls the command now, if it has it.
    pub(super) fn name_in_menu(&self, cmd: Cmd) -> Option<String> {
        let mut rows = self.rows().into_iter();
        rows.find(|row| row.cmd == cmd).map(|row| row.text)
    }

    /// For the help: what this page offers, the most useful first. The panes have a long
    /// group of their own there.
    pub(super) fn possible_here(&self) -> Vec<help::Row> {
        let offers = self.offers();
        let entries = entries(self.board()).into_iter();
        let is_of_page = |cmd| {
            let is_for_panes = matches!(
                cmd,
                Cmd::Pane(_) | Cmd::PaneLeft | Cmd::PaneDown | Cmd::PaneUp | Cmd::PaneRight
            );
            let is_for_all = is_general(cmd) || is_move(cmd) || is_for_panes;
            // Without the engine, only its restart has a name here.
            !is_for_all && (offers.place(cmd).is_some() || offers.name_here(cmd).is_some())
        };
        let mut rows: Vec<_> = entries
            .filter(|entry| is_of_page(entry.cmd))
            .filter_map(|entry| self.row(&entry, &offers))
            .filter(|row| row.why.is_none())
            // Without a name of its own here, it only repeats what the next group says.
            .filter(|row| row.cmd != Cmd::Open || row.name_here.is_some())
            .collect();
        rows.sort_by_key(|row| order(row.cmd, None, &offers));
        let rows = rows.into_iter().map(|row| help::Row {
            keys: row.shown_key(),
            // Without a key, nobody could be told to press it.
            target: match row.commands.first() {
                Some(name) if row.keys.is_empty() => Target::Typed(name),
                _ => Target::Cmd(row.cmd),
            },
            what: row.text,
        });
        rows.collect()
    }

    fn row(&self, entry: &Entry, offers: &Offers) -> Option<Row> {
        let mut bindings = self.keymap.bindings().iter();
        let binding = bindings.find(|binding| binding.action.cmd == entry.cmd);
        // That of the command says more, because it never had to fit beside a key.
        let text = entry.command_text().or(entry.key_text())?;
        let name_here = offers.name_here(entry.cmd).map(str::to_string);
        let words = [text].into_iter().chain(entry.key_text());
        let words = words.chain(offers.names(entry.cmd));
        let words = words.chain(other_words(entry.cmd).iter().copied());
        let why = self.why_not(entry.cmd, offers);
        // Elsewhere, "agent" or "story" rather means something else.
        let words = words.chain(tab_name(entry.cmd).filter(|_| why.is_none()));
        Some(Row {
            cmd: entry.cmd,
            text: name_here.clone().unwrap_or_else(|| self.says(text)),
            name_here,
            words: words.map(str::to_string).collect(),
            commands: entry.command.map_or(&[], |command| command.names),
            keys: binding.map_or(Vec::new(), |binding| binding.keys.clone()),
            why,
            only_looks: self.only_looks_here(entry.cmd),
            target: match entry.cmd {
                Cmd::Undo => match self.undo_behind() {
                    Some(offer) => Target::Undo(offer.clone()),
                    None => Target::Cmd(Cmd::Undo),
                },
                // They come with what the user types behind them, or have to be confirmed.
                Cmd::AskAi => Target::Typed(":ai"),
                Cmd::Shutdown => Target::Typed(":shutdown"),
                cmd => self.offer(cmd),
            },
        })
    }

    /// `Enter` on a step of a page does that step.
    fn only_looks_here(&self, cmd: Cmd) -> bool {
        let step = self.step_at_cursor().filter(|_| cmd == Cmd::Open);
        step.map_or(cmd, |(step, _)| step).only_looks()
    }

    /// Runs what was chosen in the menu, unless that would be for something else by now.
    pub(super) fn on_action(&mut self, chosen: Chosen) -> Vec<Effect> {
        let Chosen {
            cmd,
            name_here,
            target,
            subject,
        } = chosen;
        // Such as an AI that has ended by itself: to stop it would start it again.
        let is_other = self.offers().name_here(cmd) != name_here.as_deref();
        // A shell can be for the folder of a work, and has another name then.
        let is_any_shell = cmd == Cmd::Shell && !is_other && !self.is_for_work(cmd);
        let is_mute = cmd == Cmd::Mute && !is_other;
        if is_for_no_item(cmd) || is_any_shell || is_mute {
            return match target {
                Target::Typed(text) => self.run_or_fill_in(text),
                // Says the same as its key.
                _ => self.run_counted(cmd),
            };
        }
        if is_other || matches!(target, Target::Cmd(cmd) if !self.is_still_meant(cmd)) {
            self.say_changed();
            return Vec::new();
        }
        self.on_chosen(target, &subject)
    }
}
