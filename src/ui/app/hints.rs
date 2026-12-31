//! The keys in the last row: what works now, and where to click for it.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::possible::cmd_of;
use super::{App, Engine};
use crate::ui::command::COMMANDS;
use crate::ui::entries::BOARD_OR_BACKLOG;
use crate::ui::hits::{Hits, Target};
use crate::ui::key::display;
use crate::ui::screens::prompt::Kind;
use crate::ui::screens::report::ReportScreen;
use crate::ui::text::width;
use crate::ui::theme::Theme;
use crate::ui::{Cmd, ScreenId};

const GAP: &str = "   ";
/// Where the user finds the hints nowhere else, it comes before leaving one out.
const SMALL_GAP: &str = "  ";
/// Screens whose filter takes a person.
const KNOWS_PEOPLE: [ScreenId; 2] = [ScreenId::Board, ScreenId::Pipelines];
/// Nobody reads more of them in a small window, and the menu has them all.
const MOST: usize = 6;
/// Where some are missing that the menu can't show.
const MORE: &str = "…";
/// From here on a window counts as wide. That is 100 columns with the padding.
const WIDE: u16 = 98;

/// A key and what it does.
#[derive(Debug, Clone)]
pub(in crate::ui) struct Hint {
    pub keys: String,
    pub what: &'static str,
    /// What a click does. A hint for several keys has nothing to offer.
    pub target: Option<Target>,
}

impl Hint {
    pub fn new(keys: impl Into<String>, what: &'static str, target: Target) -> Self {
        Self {
            keys: keys.into(),
            what,
            target: Some(target),
        }
    }

    /// A click is the same as this key.
    pub fn key(keys: &str, what: &'static str, code: KeyCode) -> Self {
        Self::new(keys, what, Target::key(code))
    }

    /// The same for a key that is called what it types, so the hint can't name another one.
    pub fn letter(letter: char, what: &'static str) -> Self {
        Self::key(&letter.to_string(), what, KeyCode::Char(letter))
    }

    /// The same for a letter while `Ctrl` is held.
    pub fn ctrl(letter: char, what: &'static str) -> Self {
        let event = KeyEvent::new(KeyCode::Char(letter), KeyModifiers::CONTROL);
        Self::new(format!("Ctrl+{letter}"), what, Target::Key(event))
    }

    /// For the arrows in a list. A click there couldn't say which way.
    pub fn moves() -> Self {
        Self {
            keys: "Up Down".into(),
            what: "Move",
            target: None,
        }
    }

    /// The key with its text and a gap behind.
    pub fn draw(&self, theme: Theme) -> [Span<'static>; 2] {
        self.draw_before(GAP, theme)
    }

    /// Keeps the row free, so that what follows this and `before` begins at this column at
    /// the earliest. `None` if it does anyway.
    pub fn free_up_to(column: usize, before: &Self) -> Option<Self> {
        let room = column
            .checked_sub(before.columns(GAP))
            .filter(|it| *it > 0)?;
        let nothing = Self {
            keys: String::new(),
            what: "",
            target: None,
        };
        let keys = " ".repeat(room.saturating_sub(nothing.columns(GAP)));
        Some(Self { keys, ..nothing })
    }

    fn draw_before(&self, gap: &str, theme: Theme) -> [Span<'static>; 2] {
        [
            Span::styled(self.keys.clone(), theme.key()),
            Span::raw(format!(" {}{gap}", self.what)),
        ]
    }

    pub fn width(&self) -> usize {
        width(&self.keys) + 1 + width(self.what)
    }

    fn cmd(&self) -> Option<Cmd> {
        cmd_of(self.target.as_ref()?)
    }

    /// With the gap.
    fn columns(&self, gap: &str) -> usize {
        self.width() + gap.len()
    }
}

/// Makes hints clickable that are drawn from the start of the row.
pub(in crate::ui) fn place<'a>(hits: &Hits, row: Rect, hints: impl IntoIterator<Item = &'a Hint>) {
    place_apart(GAP, hits, row, hints);
}

fn place_apart<'a>(gap: &str, hits: &Hits, row: Rect, hints: impl IntoIterator<Item = &'a Hint>) {
    let parts = hints
        .into_iter()
        .flat_map(|hint| [(hint.width(), hint.target.clone()), (gap.len(), None)]);
    hits.add_row(row, parts);
}

/// The column behind the last one of a row.
pub(in crate::ui) fn end_of(hints: &[Hint]) -> usize {
    columns(hints, GAP).saturating_sub(GAP.len())
}

fn columns(hints: &[Hint], gap: &str) -> usize {
    hints.iter().map(|hint| hint.columns(gap)).sum()
}

/// What the last row offers.
pub(super) struct Hints {
    /// What the user most likely does now.
    next: Option<Hint>,
    /// They may be left out, the last ones first.
    others: Vec<Hint>,
    /// It comes behind the others if there is room left. Of them, only a new story gives
    /// way to it, because that has nothing to do with what is chosen.
    extra: Option<Hint>,
    /// They always stay, on the right of the others.
    fixed: Vec<Hint>,
    /// Whether the user can find the others nowhere else.
    are_only_here: bool,
}

impl Hints {
    fn only(fixed: Vec<Hint>) -> Self {
        Self {
            next: None,
            others: Vec::new(),
            extra: None,
            fixed,
            are_only_here: false,
        }
    }

    fn always(&self) -> impl Iterator<Item = &Hint> {
        self.next.iter().chain(&self.fixed)
    }

    /// Those that always stay, with a gap behind each.
    pub fn least_columns(&self) -> usize {
        self.always().map(|hint| hint.columns(GAP)).sum()
    }
}

impl App {
    /// The keys that work now, the likely next step first. If they do not all fit, the last
    /// ones stay. `kept` columns on the right are for something else. Returns how many
    /// columns they take.
    pub(super) fn draw_hints(
        &self,
        frame: &mut Frame,
        area: Rect,
        hints: Hints,
        kept: usize,
    ) -> usize {
        // The last gap is free, unless something stands behind it.
        let kept = if kept == 0 { 0 } else { kept + GAP.len() };
        let room = usize::from(area.width) + GAP.len();
        let room = room.saturating_sub(kept + hints.least_columns());
        let count = hints.always().count();
        let Hints {
            next,
            mut others,
            extra,
            fixed,
            are_only_here,
        } = hints;
        if area.width < WIDE && !are_only_here {
            others.truncate(MOST.saturating_sub(count));
        }
        let is_tight = are_only_here && columns(&others, GAP) > room;
        let gap = if is_tight { SMALL_GAP } else { GAP };
        // Without the part of the last gap that is gone.
        let room = room.saturating_sub(GAP.len() - gap.len());
        let more = is_tight && columns(&others, gap) > room;
        // It takes one column of the gap before it.
        let sign = if more { width(MORE) + gap.len() - 1 } else { 0 };
        while !others.is_empty() && columns(&others, gap) + sign > room {
            others.pop();
        }
        if let Some(extra) = extra {
            let fits = |others: &[Hint]| columns(others, gap) + sign + extra.columns(gap) <= room;
            let is_new = |hint: &Hint| hint.cmd() == Some(Cmd::NewStory);
            if !fits(&others) && others.last().is_some_and(is_new) {
                others.pop();
            }
            if fits(&others) {
                others.push(extra);
            }
        }
        let has_next = next.is_some();
        let all: Vec<Hint> = next.into_iter().chain(others).chain(fixed).collect();
        place_apart(gap, &self.hits, area, &all);
        let parts = all
            .iter()
            .flat_map(|hint| hint.draw_before(gap, self.theme));
        let mut spans: Vec<Span> = parts.collect();
        if let Some(what) = spans.get_mut(1).filter(|_| has_next) {
            what.style = self.theme.title();
        }
        if more {
            if let Some(last) = spans.last_mut() {
                last.content = format!("{} ", last.content.trim_end()).into();
            }
            spans.push(Span::raw(MORE));
        }
        frame.render_widget(Line::from(spans), area);
        (columns(&all, gap) + sign).saturating_sub(gap.len())
    }

    /// What the last row offers.
    pub(super) fn hints(&self) -> Hints {
        if self.can_cancel_drag() {
            return Hints::only(vec![Hint::key("Esc", "Cancel", KeyCode::Esc)]);
        }
        if let Some(prompt) = &self.prompt {
            return Hints::only(self.prompt_hints(prompt.kind));
        }
        if self.is_typing() {
            return Hints::only(self.typing_hints());
        }
        // The question shows its own keys.
        if self.dialog().is_some() {
            return Hints::only(Vec::new());
        }
        if let Some(following) = self.following_hints() {
            return Hints {
                others: following,
                are_only_here: true,
                ..Hints::only(Vec::new())
            };
        }
        let (mut others, fixed) = self.hints_behind();
        let next = self.next_hint();
        let its = next.as_ref().and_then(Hint::cmd);
        others.retain(|hint| its.is_none() || hint.cmd() != its);
        let why = others.iter().position(|hint| hint.cmd() == Some(Cmd::Why));
        Hints {
            next,
            extra: why.map(|at| others.remove(at)),
            others,
            fixed,
            are_only_here: false,
        }
    }

    /// `None` if the engine is what needs the user first.
    fn next_hint(&self) -> Option<Hint> {
        let step = self
            .next_step()
            .filter(|_| self.front.engine == Engine::Connected)?;
        let keys = self.keys_or_command(step.cmd)?;
        Some(Hint::new(keys, step.what, self.offer(step.cmd)))
    }

    /// What starts it without the menu.
    pub(super) fn keys_or_command(&self, cmd: Cmd) -> Option<String> {
        self.keys_for(cmd).or_else(|| {
            let command = COMMANDS.iter().find(|command| command.cmd == cmd)?;
            Some(format!(":{}", command.names.first()?))
        })
    }

    /// The menu has everything, so its key is always there.
    fn menu_hint(&self) -> Option<Hint> {
        let keys = self.keys_or_command(Cmd::Menu)?;
        Some(Hint::new(keys, "Menu", Target::Cmd(Cmd::Menu)))
    }

    fn prompt_hints(&self, kind: Kind) -> Vec<Hint> {
        use crossterm::event::KeyCode::{Enter, Esc, Tab};
        let key = Hint::key;
        if kind == Kind::Command {
            return vec![
                key("Enter", "Run", Enter),
                key("Tab", "Complete", Tab),
                key("Esc", "Cancel", Esc),
            ];
        }
        let keep = match (&self.detail, self.panes.open()) {
            _ if self.on_top.is_some() => "Keep the search",
            (Some(_), _) | (_, Some(_)) => "Keep the search",
            _ => "Keep the filter",
        };
        let mut hints = vec![key("Enter", keep, Enter), key("Esc", "Clear it", Esc)];
        let page = self.pages.get(self.open).filter(|_| self.detail.is_none());
        if page.is_some_and(|page| KNOWS_PEOPLE.contains(&page.id)) {
            hints.extend([
                Hint::new("@name", "One person", Target::Text("@")),
                Hint::new("@me", "Mine", Target::Text("@me")),
            ]);
        }
        if page.is_some_and(|page| page.id == ScreenId::Pipelines) {
            // The names of the states stand above the runs. More doesn't fit into 80 columns.
            hints.push(Hint::new("is:", "State", Target::Text("is:")));
        }
        hints
    }

    /// Those of the help or the screen, whatever is asked on top of it.
    pub(super) fn hints_behind(&self) -> (Vec<Hint>, Vec<Hint>) {
        if self.help.is_some() {
            let mut keys = self.key_hints(&[Cmd::MoveDown, Cmd::MoveUp, Cmd::Back]);
            keys.extend(self.menu_hint());
            return (Vec::new(), keys);
        }
        let optional = match self.front.engine {
            Engine::Stopped | Engine::BrokeOff | Engine::OtherVersion => {
                let key = self.restart_key().unwrap_or_default();
                vec![Hint::new(key, "Restart the engine", Target::Restart)]
            }
            Engine::Late => {
                let key = self.restart_key().unwrap_or_default();
                vec![Hint::new(key, "Try again", Target::Restart)]
            }
            Engine::Connected if self.panes.open().is_some() => {
                let pane = self.panes.open().into_iter();
                pane.flat_map(|pane| self.pane_hints(pane)).collect()
            }
            Engine::Connected => self.key_hints(&self.available_here()),
            Engine::Starting => Vec::new(),
        };
        let is_connected = self.front.engine == Engine::Connected;
        let optional = match self.on_top {
            // It can be read without an engine.
            Some(_) if !is_connected => [optional, self.key_hints(&self.available_here())].concat(),
            None if is_connected => [optional, self.split_hints()].concat(),
            _ => optional,
        };
        let help = self.key_hints(&[Cmd::Help]);
        (optional, self.menu_hint().into_iter().chain(help).collect())
    }

    /// What the open screen has to offer, whether the engine is there or not. A terminal has
    /// its own hints.
    pub(super) fn available_here(&self) -> Vec<Cmd> {
        if let Some(top) = &self.on_top {
            return top.available();
        }
        if let Some(pane) = self.panes.open() {
            let hints = self.pane_hints(pane).into_iter();
            let cmds = hints.filter_map(|hint| match hint.target {
                Some(Target::Cmd(cmd)) => Some(cmd),
                _ => None,
            });
            return cmds.collect();
        }
        if self.panes.awaits_story() {
            return vec![Cmd::Back];
        }
        let both = self.snapshot.as_ref().zip(self.pages.get(self.open));
        let Some((snapshot, page)) = both else {
            return Vec::new();
        };
        let mut available = match &self.detail {
            Some(detail) => detail.available(snapshot),
            None => {
                let can_open = page.screen.current(snapshot).is_some();
                let mut cmds = in_order(page.screen.available(snapshot), can_open);
                if self.story_to_comment().is_some() {
                    cmds.extend([Cmd::Comment, Cmd::LogTime]);
                } else if self
                    .open_report()
                    .is_some_and(ReportScreen::can_enter_hours)
                {
                    cmds.push(Cmd::LogTime);
                }
                cmds
            }
        };
        self.offer_move(&mut available);
        if self.has_failed_look() && !available.contains(&Cmd::Reload) {
            // A narrow window leaves out the last ones first, and this one gets the text back.
            let less = [Cmd::Status, Cmd::LogTime];
            let at = available.iter().position(|cmd| less.contains(cmd));
            available.insert(at.unwrap_or(available.len()), Cmd::Reload);
        }
        if self.can_give_comment() {
            // Next to the other keys for a comment.
            let at = available.iter().rposition(|cmd| *cmd == Cmd::Comment);
            available.insert(at.map_or(1, |at| at + 1), Cmd::StartAgent);
        } else if self.story_to_comment().is_some() {
            available.push(Cmd::StartAgent);
        }
        if self.leads_to_item() && !self.front.messages.has_failed() {
            available.insert(0, Cmd::Back);
        }
        if self.is_stuck_here() {
            // The list of a right click shows only the first ones in a small window.
            let at = usize::from(available.first() == Some(&Cmd::Back));
            available.insert(at, Cmd::Why);
        }
        available.retain(|cmd| self.gap(*cmd).is_none());
        available
    }

    fn name_of_open(&self) -> Option<&'static str> {
        self.detail.as_ref()?.name_of_open(self.snapshot.as_ref()?)
    }

    /// The step of the page that `Enter` does here, with its words there.
    pub(super) fn step_at_cursor(&self) -> Option<(Cmd, &'static str)> {
        self.detail
            .as_ref()?
            .step_at_cursor(self.snapshot.as_ref()?)
    }

    /// What it clears before it leads back.
    fn name_of_back(&self) -> Option<&'static str> {
        if self.help.is_some() {
            return None;
        }
        if let Some(detail) = &self.detail {
            return detail.name_of_back();
        }
        if let Some(pane) = self.panes.open() {
            return pane.name_of_back();
        }
        self.pages.get(self.open)?.screen.name_of_back()
    }

    fn name_of_new(&self) -> Option<&'static str> {
        self.detail.as_ref()?.name_of_new(self.snapshot.as_ref()?)
    }

    fn name_in_code(&self, cmd: Cmd) -> Option<&'static str> {
        let (detail, snapshot) = (self.detail.as_ref()?, self.snapshot.as_ref()?);
        detail.name_in_code(cmd, snapshot)
    }

    pub(super) fn name_in_talk(&self, cmd: Cmd) -> Option<&'static str> {
        self.detail
            .as_ref()?
            .name_in_talk(cmd, self.snapshot.as_ref()?)
    }

    /// What the command does with what is chosen, if that isn't what it does elsewhere.
    pub(super) fn name_here(&self, cmd: Cmd) -> Option<&'static str> {
        if let Some(top) = self.on_top.as_ref().filter(|_| self.help.is_none()) {
            return top.name_of(cmd);
        }
        let screen = self.screen_in_sight();
        if let Some(name) = screen.and_then(|screen| screen.name_of(cmd)) {
            return Some(name);
        }
        if cmd == Cmd::Rerun
            && let Some(name) = self.name_of_asking_for_rules()
        {
            return Some(name);
        }
        let name = self.name_on_work(cmd);
        let name = name.or_else(|| self.name_in_talk(cmd));
        name.or_else(|| self.name_in_code(cmd))
            .or_else(|| match cmd {
                Cmd::StartAgent if self.can_give_comment() => Some("Give to agent"),
                Cmd::Answer if self.is_at_session() => Some("Give notes"),
                Cmd::EditComment if self.may_set_check().is_some() => Some("Change check"),
                Cmd::Rerun if self.has_list_of_sessions() => Some("Go on"),
                Cmd::SendToTeam if self.has_list_of_sessions() => Some("Push"),
                Cmd::Approve if self.doubt().is_some() => Some("Settled"),
                Cmd::OnlyNew => self.name_of_new(),
                Cmd::Back => self.name_of_back(),
                Cmd::Edit if self.code_at_cursor().is_some() => Some("Open in editor"),
                Cmd::Open => self.name_of_open(),
                Cmd::Browser if self.picture_at_cursor().is_some() => Some("Open the picture"),
                _ => None,
            })
    }

    /// Commands without a key are left out.
    pub(super) fn key_hints(&self, cmds: &[Cmd]) -> Vec<Hint> {
        let hint = |cmd: &Cmd| {
            let mut bindings = self.keymap.bindings().iter();
            let binding = bindings.find(|binding| binding.action.cmd == *cmd)?;
            let here = self.name_here(*cmd);
            let what = match cmd {
                _ if here.is_some() => here.unwrap_or_default(),
                Cmd::Filter if self.detail.is_some() => "Search",
                Cmd::Filter => "Filter",
                Cmd::Browser => "Browser",
                Cmd::Answer => "Answer",
                Cmd::EditComment => "Edit comment",
                Cmd::Reload => "Reload",
                Cmd::Shell => "New shell",
                Cmd::Sprints => "Sprints",
                Cmd::Stop => "Stop",
                Cmd::Story => "Story",
                Cmd::ToggleSprint if !self.board().has_sprints() => BOARD_OR_BACKLOG,
                Cmd::OnlyNew => "Only what is new",
                Cmd::Why => "Why stuck",
                Cmd::Status => "Move",
                Cmd::Open => "Open",
                // In the help and in the menu, these say what they are for.
                Cmd::Back => "Back",
                Cmd::NextTab => "Next tab",
                Cmd::Edit => "Edit",
                Cmd::Comment => "Comment",
                Cmd::Copy => "Copy",
                Cmd::Help => "Keys",
                _ => binding.action.description,
            };
            let keys = display(binding.keys.first()?);
            Some(Hint::new(keys, what, self.offer(*cmd)))
        };
        cmds.iter().filter_map(hint).collect()
    }
}

/// A small window has no room for the last ones, so the way back comes first
/// and opening an item before the special keys of a screen.
fn in_order(own: Vec<Cmd>, can_open: bool) -> Vec<Cmd> {
    let (mut cmds, others): (Vec<_>, Vec<_>) = own.into_iter().partition(|cmd| *cmd == Cmd::Back);
    cmds.extend(others);
    if can_open && !cmds.contains(&Cmd::Open) {
        let filter = cmds.iter().position(|cmd| *cmd == Cmd::Filter);
        cmds.insert(filter.map_or(cmds.len(), |index| index + 1), Cmd::Open);
    }
    cmds
}
