//! All keys and commands, in as many columns as fit.

use std::cell::Cell;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::domain::{BoardKind, StoryService};
use crate::ui::Cmd;
use crate::ui::entries::{Entry, entries};
use crate::ui::hits::{Hits, Pane, Target};
use crate::ui::key::display;
use crate::ui::keymap::{Binding, KeyMap};
use crate::ui::text::{pad, width};
use crate::ui::theme::Theme;

const MOST_COLUMNS: usize = 3;
const GAP: usize = 3;
/// Between keys and what they do.
const GAP_IN_ROW: usize = 2;
/// Wider keys stand in a row of their own, or else two columns wouldn't fit into 80.
const WIDEST_KEYS: usize = 14;

/// A heading with its keys or commands.
struct Group {
    name: &'static str,
    rows: Vec<Row>,
}

pub struct Row {
    /// Keys or commands.
    keys: String,
    what: String,
    /// Of both texts. To find the best columns, every row is looked at many times.
    widths: (usize, usize),
    target: Target,
}

impl Row {
    pub fn new(keys: String, what: String, target: Target) -> Self {
        Self {
            widths: (width(&keys), width(&what)),
            keys,
            what,
            target,
        }
    }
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
        let rows = key_rows(binding, what);
        let name = binding.action.group;
        match of_keys.iter_mut().find(|group| group.name == name) {
            Some(group) => group.rows.extend(rows),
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
    // Several names are the same command.
    let target = Target::Typed(names.first()?);
    let what = service.says(entry.command_text()?);
    Some(Row::new(typed.join(", "), what, target))
}

/// Mostly one. Each has as many of the keys as there is room for.
fn key_rows(binding: &Binding, what: &str) -> Vec<Row> {
    let mut rows: Vec<String> = Vec::new();
    for keys in &binding.keys {
        let keys = display(keys);
        match rows.last_mut() {
            Some(row) if width(row) + 2 + width(&keys) <= WIDEST_KEYS => {
                row.push_str(", ");
                row.push_str(&keys);
            }
            _ => rows.push(keys),
        }
    }
    if rows.is_empty() {
        rows.push("no key".into());
    }
    let target = Target::Cmd(binding.action.cmd);
    let row = |keys| Row::new(keys, what.to_string(), target.clone());
    rows.into_iter().map(row).collect()
}

/// Groups below each other.
struct Column<'a> {
    groups: &'a [Group],
    /// Where the texts begin, but behind keys that are wider.
    keys_width: usize,
}

impl<'a> Column<'a> {
    /// As narrow as its widest row. Up to there, the texts begin below each other.
    fn new(groups: &'a [Group]) -> Self {
        let mut column = Self {
            groups,
            keys_width: 0,
        };
        let widest = column.width();
        let rooms = column.rows().map(|row| widest - GAP_IN_ROW - row.widths.1);
        let room = rooms.min().unwrap_or(0);
        column.keys_width = room.min(column.widest_keys());
        column
    }

    fn widest_keys(&self) -> usize {
        let keys = self.rows().map(|row| row.widths.0);
        keys.max().unwrap_or(0)
    }

    fn width(&self) -> usize {
        let rows = self.rows().map(|row| {
            let (keys, what) = row.widths;
            keys.max(self.keys_width) + GAP_IN_ROW + what
        });
        rows.max().unwrap_or(0)
    }

    fn rows(&self) -> impl Iterator<Item = &'a Row> {
        self.groups.iter().flat_map(|group| &group.rows)
    }

    /// Each with what a click on it does.
    fn lines(&self, theme: Theme) -> Vec<(Line<'static>, Option<Target>)> {
        let mut lines = Vec::new();
        for group in self.groups {
            if !lines.is_empty() {
                lines.push((Line::default(), None));
            }
            lines.push((Line::styled(group.name, theme.title()), None));
            for row in &group.rows {
                let room = self.keys_width.max(row.widths.0);
                let keys = Span::styled(pad(&row.keys, room), theme.key());
                let gap = " ".repeat(GAP_IN_ROW);
                let line = Line::from(vec![keys, Span::raw(format!("{gap}{}", row.what))]);
                lines.push((line, Some(row.target.clone())));
            }
        }
        lines
    }
}

/// The columns that fit into the width, as low as possible. Those that are about equally high
/// can be too wide, because a long name makes all of its column wider.
fn arrange(groups: &[Group], limit: usize) -> Vec<Column<'_>> {
    let width_of = |columns: &[Column]| {
        let widths = columns.iter().map(|column| column.width() + GAP);
        widths.sum::<usize>().saturating_sub(GAP)
    };
    let total: usize = groups.iter().map(|group| group.height() + 1).sum();
    let mut columns = (1..=total)
        .map(|height| fill(groups, height))
        .find(|columns| columns.len() <= MOST_COLUMNS && width_of(columns) <= limit)
        .unwrap_or_else(|| vec![Column::new(groups)]);
    // What is left helps the texts to begin below each other.
    let mut left = limit.saturating_sub(width_of(&columns));
    for column in &mut columns {
        let more = left.min(column.widest_keys() - column.keys_width);
        column.keys_width += more;
        left -= more;
    }
    columns
}

/// Starts a new column whenever a group would go beyond the height.
fn fill(groups: &[Group], height: usize) -> Vec<Column<'_>> {
    let mut columns = Vec::new();
    let (mut start, mut used) = (0, 0);
    for (index, group) in groups.iter().enumerate() {
        if index > start && used + 1 + group.height() > height {
            columns.push(Column::new(&groups[start..index]));
            (start, used) = (index, 0);
        }
        used += group.height() + usize::from(index > start);
    }
    columns.push(Column::new(&groups[start..]));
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

    /// In the smallest window, one of them would else have nearly everything. Two thirds is
    /// the most, however many commands there are.
    #[test]
    fn two_columns_are_about_equally_high() {
        let groups = all_groups(BoardKind::Sprints, StoryService::Jira);
        let columns = arrange(&groups, 78);
        let heights: Vec<_> = columns
            .iter()
            .map(|x| x.lines(Theme::default()).len())
            .collect();
        let all: usize = heights.iter().sum();
        assert_eq!(heights.len(), 2);
        assert!(
            heights.iter().all(|height| height * 3 < all * 2),
            "{heights:?}"
        );
    }

    fn group(rows: &[(&str, &str)]) -> Group {
        let row = |(keys, what): &(&str, &str)| {
            Row::new((*keys).into(), (*what).into(), Target::Cmd(Cmd::Help))
        };
        Group {
            name: "Keys",
            rows: rows.iter().map(row).collect(),
        }
    }

    fn drawn(column: &Column) -> Vec<String> {
        let lines = column.lines(Theme::default()).into_iter().skip(1);
        lines.map(|(line, _)| line.to_string()).collect()
    }

    /// One name with a short text must not take the room of all others.
    #[test]
    fn long_keys_move_only_their_own_text() {
        let groups = [group(&[("a", "a rather long text"), ("Ctrl+w g", "short")])];
        let narrow = arrange(&groups, 21);
        assert_eq!(
            drawn(&narrow[0]),
            ["a  a rather long text", "Ctrl+w g  short"]
        );
        assert_eq!(narrow[0].width(), 21);
    }

    #[test]
    fn with_room_the_texts_begin_below_each_other() {
        let groups = [group(&[("a", "a rather long text"), ("Ctrl+w g", "short")])];
        let some = arrange(&groups, 23);
        assert_eq!(
            drawn(&some[0]),
            ["a    a rather long text", "Ctrl+w g  short"]
        );
        let wide = arrange(&groups, 60);
        assert_eq!(
            drawn(&wide[0]),
            ["a         a rather long text", "Ctrl+w g  short"]
        );
        assert_eq!(wide[0].width(), 28);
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
        let column = Column::new(&groups);
        let lines = column.lines(Theme::default()).into_iter();
        let shown: Vec<_> = lines.map(|(line, _)| line.to_string()).collect();
        for row in column.rows() {
            let whole = format!("{}  ", row.keys);
            assert!(shown.iter().any(|line| line.starts_with(&whole)), "{whole}");
        }
    }

    #[test]
    fn more_room_gives_more_columns() {
        let groups = all_groups(BoardKind::Sprints, StoryService::Jira);

        for (width, columns) in [(40, 1), (78, 2), (118, 3)] {
            assert_eq!(arrange(&groups, width).len(), columns, "{width}");
        }
    }
}
