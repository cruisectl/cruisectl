//! All keys and commands, in as many columns as fit.

use std::cell::Cell;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::domain::{BoardKind, StoryService};
use crate::ui::Cmd;
use crate::ui::entries::{Entry, entries};
use crate::ui::hits::{Hits, Pane, Target};
use crate::ui::key::{Key, display};
use crate::ui::keymap::{Binding, KeyMap};
use crate::ui::text::{pad, width};
use crate::ui::theme::Theme;

const MOST_COLUMNS: usize = 3;
const GAP: usize = 3;

/// A heading with its keys or commands.
struct Group {
    name: &'static str,
    rows: Vec<Row>,
}

pub struct Row {
    /// Keys or commands.
    pub keys: String,
    pub what: String,
    pub target: Target,
    /// Whether the row above is about the same. Its text stands further to the right if
    /// its keys are long, so that they don't make the whole column wider.
    pub is_further: bool,
}

impl Group {
    /// The heading and the rows.
    fn height(&self) -> usize {
        self.rows.len() + 1
    }
}

pub struct Help {
    groups: Vec<Group>,
    offset: usize,
    /// Rows that were visible in the last frame, and rows in total.
    size: Cell<(usize, usize)>,
}

impl Help {
    /// Leaves out what the board doesn't have. `here` is what the user can do on the page
    /// below.
    pub fn new(keymap: &KeyMap, board: BoardKind, service: StoryService, here: Vec<Row>) -> Self {
        Self {
            groups: groups(keymap, board, service, here),
            offset: 0,
            size: Cell::default(),
        }
    }

    /// For the wheel: so many lines down, or up if negative.
    pub fn scroll(&mut self, lines: isize) {
        let (visible, total) = self.size.get();
        let last = total.saturating_sub(visible);
        let offset = self.offset.min(last);
        self.offset = offset.saturating_add_signed(lines).min(last);
    }

    pub fn on_cmd(&mut self, cmd: Cmd) {
        let (visible, total) = self.size.get();
        let last = total.saturating_sub(visible);
        let half = visible / 2;
        // The window may have grown since the last key.
        let offset = self.offset.min(last);
        self.offset = match cmd {
            Cmd::MoveDown => offset + 1,
            Cmd::MoveUp => offset.saturating_sub(1),
            Cmd::HalfDown => offset + half,
            Cmd::HalfUp => offset.saturating_sub(half),
            Cmd::Top => 0,
            Cmd::Bottom => last,
            _ => offset,
        }
        .min(last);
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, theme: Theme, hits: &Hits) {
        hits.add(area, Target::Pane(Pane::Help));
        let columns = arrange(&self.groups, usize::from(area.width));
        let heights = columns.iter().map(|column| column.lines(theme).len());
        let total = heights.max().unwrap_or(0);
        let height = usize::from(area.height);
        // The last row says which part is visible, unless it is everything.
        let visible = if total > height {
            height.saturating_sub(1)
        } else {
            total
        };
        self.size.set((visible, total));
        let offset = self.offset.min(total.saturating_sub(visible));

        let mut x = area.x;
        for column in &columns {
            let lines = column.lines(theme).into_iter().skip(offset).take(visible);
            let columns_left = area.right().saturating_sub(x);
            for (y, (line, target)) in (area.y..).zip(lines) {
                let row = Rect::new(x, y, columns_left, 1);
                hits.add_row(row, [(line.width(), target)]);
                frame.render_widget(line, row);
            }
            let step = u16::try_from(column.width() + GAP).unwrap_or(area.width);
            x = x.saturating_add(step).min(area.right());
        }
        draw_position(frame, area, theme, (offset, visible, total));
    }
}

fn draw_position(
    frame: &mut Frame,
    area: Rect,
    theme: Theme,
    (offset, visible, total): (usize, usize, usize),
) {
    if total <= visible {
        return;
    }
    let text = format!("{}-{} of {total}", offset + 1, offset + visible);
    let line = Line::styled(text, theme.dim()).right_aligned();
    let last_row = Rect::new(area.x, area.bottom() - 1, area.width, 1);
    frame.render_widget(line, last_row);
}

/// How to move, what is possible here, the keys that help most, the commands, and then the
/// other groups in the order in which they are first used. The first ones have long texts,
/// so that the others fit beside them in a small window.
fn groups(keymap: &KeyMap, board: BoardKind, service: StoryService, here: Vec<Row>) -> Vec<Group> {
    let known = entries(board);
    let mut of_keys: Vec<Group> = Vec::new();
    for binding in keymap.bindings() {
        let cmd = binding.action.cmd;
        let entry = known.iter().find(|entry| entry.cmd == cmd);
        let Some(what) = entry.and_then(Entry::key_text) else {
            continue;
        };
        let mut rows = key_rows(binding, what);
        let name = binding.action.group;
        match of_keys.iter_mut().find(|group| group.name == name) {
            Some(group) => group.rows.append(&mut rows),
            None => of_keys.push(Group { name, rows }),
        }
    }
    let commands = known.iter();
    let commands = commands.filter_map(|entry| command_row(entry, service));
    let commands = Group {
        name: "Commands",
        rows: commands.collect(),
    };
    let here = Group {
        name: "Possible here",
        rows: here,
    };
    let after = |groups: &[Group], name| {
        let place = groups.iter().position(|group| group.name == name);
        place.map_or(0, |place| place + 1)
    };
    of_keys.insert(after(&of_keys, "Tabs"), commands);
    of_keys.insert(after(&of_keys, "Move"), here);
    of_keys.retain(|group| !group.rows.is_empty());
    of_keys
}

fn command_row(entry: &Entry, service: StoryService) -> Option<Row> {
    let names = entry.command?.names;
    let typed: Vec<_> = names.iter().map(|name| format!(":{name}")).collect();
    Some(Row {
        keys: typed.join(", "),
        what: service.says(entry.command_text()?),
        // Several names are the same command.
        target: Target::Typed(names.first()?),
        is_further: false,
    })
}

/// One row, or more if there are several ways to type it that begin alike, such as
/// `Ctrl+w q` and `Ctrl+w c`: side by side they would be too wide.
fn key_rows(binding: &Binding, what: &str) -> Vec<Row> {
    let begin = |keys: &[Key]| keys.split_last().map(|(_, start)| start.to_vec());
    let first = binding.keys.first().and_then(|keys| begin(keys));
    let is_alike = |keys: &[Key]| keys.len() > 1 && begin(keys) == first;
    let row = |keys: String, is_further| Row {
        keys,
        what: what.to_string(),
        target: Target::Cmd(binding.action.cmd),
        is_further,
    };
    let Some((first, others)) = binding.keys.split_first() else {
        return vec![row("no key".to_string(), false)];
    };
    let (below, beside): (Vec<_>, Vec<_>) = others.iter().partition(|keys| is_alike(keys));
    let beside = [first].into_iter().chain(beside);
    let beside: Vec<_> = beside.map(|keys| display(keys)).collect();
    let below = below.into_iter().map(|keys| row(display(keys), true));
    [row(beside.join(", "), false)]
        .into_iter()
        .chain(below)
        .collect()
}

/// Groups below each other.
struct Column<'a>(&'a [Group]);

impl Column<'_> {
    fn keys_width(&self) -> usize {
        let rows = self.rows().filter(|row| !row.is_further);
        rows.map(|row| width(&row.keys)).max().unwrap_or(0)
    }

    fn width(&self) -> usize {
        let keys_width = self.keys_width();
        let rows = self.rows();
        let widths = rows.map(|row| width(&row.keys).max(keys_width) + 2 + width(&row.what));
        widths.max().unwrap_or(0)
    }

    fn rows(&self) -> impl Iterator<Item = &Row> {
        self.0.iter().flat_map(|group| &group.rows)
    }

    /// Each with what a click on it does.
    fn lines(&self, theme: Theme) -> Vec<(Line<'static>, Option<Target>)> {
        let keys_width = self.keys_width();
        let mut lines = Vec::new();
        for group in self.0 {
            if !lines.is_empty() {
                lines.push((Line::default(), None));
            }
            lines.push((Line::styled(group.name, theme.title()), None));
            for row in &group.rows {
                let columns = keys_width.max(width(&row.keys));
                let keys = Span::styled(pad(&row.keys, columns), theme.key());
                let line = Line::from(vec![keys, Span::raw(format!("  {}", row.what))]);
                lines.push((line, Some(row.target.clone())));
            }
        }
        lines
    }
}

/// The columns that fit into the width, as low as possible. Those that are about equally high
/// can be too wide, because a long name makes all of its column wider.
fn arrange(groups: &[Group], limit: usize) -> Vec<Column<'_>> {
    let fits = |columns: &Vec<Column>| {
        let widths = columns.iter().map(|column| column.width() + GAP);
        columns.len() <= MOST_COLUMNS && widths.sum::<usize>() <= limit + GAP
    };
    let total: usize = groups.iter().map(|group| group.height() + 1).sum();
    (1..=total)
        .map(|height| fill(groups, height))
        .find(fits)
        .unwrap_or_else(|| vec![Column(groups)])
}

/// Starts a new column whenever a group would go beyond the height.
fn fill(groups: &[Group], height: usize) -> Vec<Column<'_>> {
    let mut columns = Vec::new();
    let (mut start, mut used) = (0, 0);
    for (index, group) in groups.iter().enumerate() {
        if index > start && used + 1 + group.height() > height {
            columns.push(Column(&groups[start..index]));
            (start, used) = (index, 0);
        }
        used += group.height() + usize::from(index > start);
    }
    columns.push(Column(&groups[start..]));
    columns
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::command::COMMANDS;

    fn all_groups(board: BoardKind, service: StoryService) -> Vec<Group> {
        groups(&KeyMap::default(), board, service, Vec::new())
    }

    #[test]
    fn every_usable_command_is_explained() {
        let groups = all_groups(BoardKind::Sprints, StoryService::Jira);

        let mut groups = groups.iter();
        let commands = groups.find(|group| group.name == "Commands");
        let commands = commands.expect("a group");
        let mut explained: Vec<_> = commands
            .rows
            .iter()
            .flat_map(|row| row.keys.split(", "))
            .map(|name| name.trim_start_matches(':'))
            .collect();
        explained.sort_unstable();
        let mut known: Vec<_> = COMMANDS.iter().flat_map(|x| x.names).copied().collect();
        known.sort_unstable();
        assert_eq!(explained, known);
    }

    /// Its name takes the place of Jira's, also where both were in the text.
    #[test]
    fn no_text_names_github_twice() {
        let groups = all_groups(BoardKind::Columns, StoryService::GitHub);
        for row in groups.iter().flat_map(|group| &group.rows) {
            assert!(row.what.matches("GitHub").count() < 2, "{}", row.what);
        }
    }

    #[test]
    fn keys_that_begin_alike_stand_below_each_other() {
        let groups = all_groups(BoardKind::Columns, StoryService::Jira);
        let keys_of = |what: &str| {
            let rows = groups.iter().flat_map(|group| &group.rows);
            let rows = rows.filter(|row| row.what == what);
            rows.map(|row| &row.keys[..]).collect::<Vec<_>>()
        };
        assert_eq!(keys_of("Close the pane"), ["Ctrl+w q", "Ctrl+w c"]);
        assert_eq!(keys_of("Next change"), ["), ]c"]);
    }

    #[test]
    fn no_key_is_cut() {
        let groups = all_groups(BoardKind::Columns, StoryService::Jira);
        let column = Column(&groups);
        let lines = column.lines(Theme::default()).into_iter();
        let shown: Vec<_> = lines.map(|(line, _)| line.to_string()).collect();
        for row in column.rows() {
            let whole = format!("{}  ", row.keys);
            assert!(shown.iter().any(|line| line.starts_with(&whole)), "{whole}");
        }
        assert!(shown.contains(&"Ctrl+w Left  Left pane".to_string()));
    }

    #[test]
    fn more_room_gives_more_columns() {
        let groups = all_groups(BoardKind::Sprints, StoryService::Jira);

        for (width, columns) in [(40, 1), (78, 2), (118, 3)] {
            assert_eq!(arrange(&groups, width).len(), columns, "{width}");
        }
    }
}
