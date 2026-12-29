//! Which card is in which column.

use super::filter::Filter;
use crate::domain::sprint_name::short;
use crate::domain::{Limits, Snapshot, StatusId, Story, StoryKey};
use crate::ui::hits::ColumnId;
use crate::ui::unsaved::is_unsaved;

/// For stories with a status that no column has.
const OTHER: &str = "Other";

pub(super) struct Column<'a> {
    pub name: &'a str,
    /// The status that cards get here; `None` if none can be moved into it.
    pub target: Option<&'a StatusId>,
    /// The cards that match the filter, by rank.
    pub cards: Vec<&'a Story>,
    /// The number of cards without the filter.
    pub total: usize,
    pub limits: Limits,
    /// The number that the limits are for: without the filter, and only what
    /// Jira counts too.
    pub counted: usize,
    /// How many of those match the filter.
    pub found: usize,
}

impl Column<'_> {
    /// How many of the cards stand before this story, once it is here.
    pub fn row_for(&self, story: &Story) -> usize {
        let is_before = |card: &&&Story| place(card) < place(story);
        self.cards.iter().filter(is_before).count()
    }

    pub fn is_over(&self) -> bool {
        let most = self.limits.most;
        most.is_some_and(|most| self.counted > to_size(most))
    }

    /// The least number of cards, if there are fewer.
    pub fn missed(&self) -> Option<u32> {
        let least = self.limits.least;
        least.filter(|least| self.counted < to_size(*least))
    }
}

/// What the cards of a column are sorted by.
fn place(story: &Story) -> (u32, &StoryKey) {
    (story.rank, &story.key)
}

fn to_size(limit: u32) -> usize {
    usize::try_from(limit).unwrap_or(usize::MAX)
}

pub(super) struct Board<'a> {
    pub columns: Vec<Column<'a>>,
}

impl<'a> Board<'a> {
    pub fn new(s: &'a Snapshot, filter: &str) -> Self {
        let is_active = |id| s.sprints.iter().any(|x| x.active && Some(x.id) == id);
        let is_here = |story: &&Story| {
            if s.board.has_sprints() {
                is_active(story.sprint)
            } else {
                !s.is_in_backlog(story)
            }
        };
        let mut stories: Vec<&Story> = s.stories.iter().filter(is_here).collect();
        stories.sort_by(|one, other| place(one).cmp(&place(other)));

        let filter = Filter::new(filter, &s.me);
        let column = |name, target, limits: Limits, stories: Vec<&'a Story>| {
            let count = |stories: &[&Story]| {
                let stories = stories.iter().filter(|story| !is_unsaved(&story.key));
                let is_counted = |x: &&&Story| !limits.skips_sub_tasks || x.sub_task_of.is_none();
                stories.filter(is_counted).count()
            };
            let (total, counted) = (stories.len(), count(&stories));
            let cards = stories.into_iter();
            let cards: Vec<&Story> = cards.filter(|story| filter.matches(story)).collect();
            Column {
                name,
                target,
                total,
                limits,
                counted,
                found: count(&cards),
                cards,
            }
        };
        let mut columns: Vec<Column> = Vec::new();
        let shown = s.columns.iter().enumerate();
        for (index, known) in shown.filter(|(index, _)| Some(*index) != s.backlog_column()) {
            let is_inside = |story: &&Story| s.column_of(story) == Some(index);
            let (inside, rest) = stories.into_iter().partition(is_inside);
            columns.push(column(
                &known.name,
                known.statuses.first(),
                known.limits,
                inside,
            ));
            stories = rest;
        }
        if !stories.is_empty() {
            columns.push(column(OTHER, None, Limits::default(), stories));
        }
        Self { columns }
    }

    /// Names can repeat.
    pub fn id(&self, index: usize) -> ColumnId {
        let name = self.columns[index].name;
        let before = self.columns[..index].iter();
        let same = before.filter(|column| column.name == name).count();
        ColumnId(name.into(), same)
    }

    pub fn find(&self, ColumnId(name, same): &ColumnId) -> Option<usize> {
        let columns = self.columns.iter().enumerate();
        let mut named = columns.filter(|(_, column)| column.name == name);
        named.nth(*same).map(|(index, _)| index)
    }

    /// The name, with the place of the column if another name looks the same.
    pub fn label(&self, index: usize) -> String {
        let own = short(self.columns[index].name);
        let same = self.columns.iter().filter(|x| short(x.name) == own);
        if same.count() > 1 {
            return format!("{own} (column {})", index + 1);
        }
        own
    }

    pub fn has_no_cards(&self) -> bool {
        self.columns.iter().all(|column| column.cards.is_empty())
    }

    /// The column and the row of a card.
    pub fn place_of(&self, key: &StoryKey) -> Option<(usize, usize)> {
        self.columns.iter().enumerate().find_map(|(index, column)| {
            let row = column.cards.iter().position(|story| story.key == *key)?;
            Some((index, row))
        })
    }

    /// The nearest column to the left that cards can be moved into.
    pub fn before(&self, column: usize) -> Option<usize> {
        (0..column).rev().find(|index| self.is_open(*index))
    }

    /// The nearest column to the right that cards can be moved into.
    pub fn after(&self, column: usize) -> Option<usize> {
        (column + 1..self.columns.len()).find(|index| self.is_open(*index))
    }

    fn is_open(&self, index: usize) -> bool {
        self.columns[index].target.is_some()
    }
}

/// Which column of the board has the status of this story, whether it is there or not.
pub fn column_of(story: &Story, s: &Snapshot) -> Option<usize> {
    let known = s.column_of(story)?;
    let mut shown = (0..s.columns.len()).filter(|index| Some(*index) != s.backlog_column());
    shown.position(|index| index == known)
}
