//! A story that is dropped on another one gets its place, and on the name of a
//! sprint it goes there. Each drop is one change, so that one undo takes it back.

use crate::ui::signs;
use ratatui::Frame;
use ratatui::layout::{Position, Rect};

use super::rows::{List, groups, label, list_of, lists, section_of, shares_list};
use super::{Backlog, HAS_NO_BACKLOG, HAS_NO_COLUMN, IS_FINISHED, IS_UNCLEAR, denied_plan};
use crate::domain::sprint_name::called_in_a_row;
use crate::domain::{Action, BoardKind, ItemRef, ON_BOARD, Right, Snapshot, StoryKey, is_done};
use crate::ui::hits::{Hits, Pane, Spot, Target};
use crate::ui::screens::dragging::{
    Drags, Drift, Held, Landing, draw_label, edge, mark_end, mark_origin,
};
use crate::ui::screens::table;
use crate::ui::screens::words::denied;
use crate::ui::screens::{View, Way};
use crate::ui::text::clean;
use crate::ui::unsaved::is_unsaved;

const NOWHERE: &str = "Drop it on another story or on the name of a list. Esc cancels.";
const HAS_NO_NAME: &str = "Jira didn't name this sprint. Move the story in Jira.";

/// What the last frame showed, as far as it matters for a drop.
#[derive(Default)]
pub(super) struct Shown {
    rows: Rect,
    is_cut: (bool, bool),
    /// The names of the lists, and the lines of the empty ones.
    lists: Vec<(Rect, List)>,
}

impl Shown {
    pub fn new(shown: table::Shown, s: &Snapshot) -> Self {
        let lists = lists(s);
        let places = shown.groups.into_iter();
        Self {
            rows: shown.rows,
            is_cut: shown.is_cut,
            lists: places
                .filter_map(|(row, index)| Some((row, *lists.get(index)?)))
                .collect(),
        }
    }
}

/// What lies under the pointer.
enum Place {
    List(Rect, List),
    Story(StoryKey),
}

impl Drags for Backlog {
    fn hold(&self, held: Option<Held>) {
        self.held.replace(held);
    }

    fn has(&self, key: &StoryKey, s: &Snapshot) -> bool {
        let groups = groups(s);
        let mut rows = groups.iter().flat_map(|group| &group.entries);
        rows.any(|row| row.story.key == *key && self.list.matches(row))
    }

    fn landing(&self, held: &Held, hits: &Hits, s: &Snapshot) -> Landing {
        self.update(s);
        match self.place_at(held, hits) {
            Some(Place::List(_, list)) => self.to_list(&held.key, list, s),
            Some(Place::Story(key)) => self.beside(&held.key, &key, s),
            None => Landing::Nothing(NOWHERE.into()),
        }
    }

    fn on_drop(&self, action: &Action, s: &Snapshot) {
        let selected = self.list.selected();
        if matches!(action, Action::SetSprint { keys, .. } if *keys == selected) {
            self.sent.replace(self.sent(action, s));
        }
    }

    fn pull(&self, held: &Held, _: &Snapshot) -> Option<Drift> {
        let shown = self.shown.borrow();
        let rows = edge(held.at.y, shown.rows, shown.is_cut)?;
        Some(Drift::Rows(Pane::List, rows))
    }
}

/// The row of the last story in Jira, from this one on upwards.
fn last_in_jira(hits: &Hits, rows: Rect, from: u16) -> Option<u16> {
    let is_in_jira = |y: &u16| {
        let target = hits.at(Position::new(rows.x, *y)).map(|hit| hit.target);
        matches!(target, Some(Target::Spot(Spot::Item(ItemRef::Story(key)))) if !is_unsaved(&key))
    };
    (rows.y..=from).rev().find(is_in_jira)
}

impl Backlog {
    /// Call this once everything else is drawn.
    pub(super) fn mark_target(&self, frame: &mut Frame, area: Rect, view: &View) {
        let held = self.held.borrow();
        let Some(held) = held.as_ref() else {
            return;
        };
        let landing = self.landing(held, view.hits, view.snapshot);
        self.mark_origins(frame, view, &moved_by(&landing, &held.key));
        let place = self.place_at(held, view.hits);
        let taken = landing.mark().zip(place).map(|(goes, place)| match place {
            Place::List(row, _) => {
                mark_end(frame, row, goes, view.theme);
                row.y
            }
            Place::Story(onto) => self.mark_gap(frame, view, held, &landing, &onto),
        });
        draw_label(frame, area, (held, &landing), taken, view.theme);
    }

    /// The rows of the stories that go away with the drop. The cursor is in the hand of the
    /// user as long as they hold one.
    fn mark_origins(&self, frame: &mut Frame, view: &View, keys: &[StoryKey]) {
        for row in self.shown.borrow().rows.rows() {
            let target = view.hits.at(Position::new(row.x, row.y));
            let Some(Target::Spot(Spot::Item(ItemRef::Story(key)))) = target.map(|hit| hit.target)
            else {
                continue;
            };
            if keys.contains(&key) {
                mark_origin(frame, row, view.theme);
            } else if frame.buffer_mut()[(row.x, row.y)].symbol() == signs::CURSOR {
                frame.buffer_mut()[(row.x, row.y)].set_symbol(" ");
            }
        }
    }

    /// The rows stand close together, so the one above the gap is underlined. Returns the
    /// marked row.
    fn mark_gap(
        &self,
        frame: &mut Frame,
        view: &View,
        held: &Held,
        landing: &Landing,
        onto: &StoryKey,
    ) -> u16 {
        let rows = self.shown.borrow().rows;
        let here = view.theme.here();
        let (y, sign, style) = match landing {
            Landing::Sends(Action::Rank { before, .. }, _) if before.as_ref() == Some(onto) => {
                if held.at.y > rows.y {
                    (held.at.y - 1, "↓", here.underlined())
                } else {
                    // What is above it can't be seen.
                    (held.at.y, "↑", here)
                }
            }
            // Those that Jira doesn't have yet stay behind it.
            Landing::Sends(..) => match last_in_jira(view.hits, rows, held.at.y) {
                Some(y) => (y, "↓", here.underlined()),
                None => (rows.y, "↑", here),
            },
            _ => (held.at.y, signs::FAILED, view.theme.warning()),
        };
        let row = Rect {
            y,
            height: 1,
            ..rows
        };
        frame.buffer_mut().set_style(row, style);
        // The name of a list begins at the edge, and it stays whole.
        let cell = &mut frame.buffer_mut()[(row.x, row.y)];
        if cell.symbol() == " " || cell.symbol() == signs::CURSOR {
            cell.set_symbol(sign);
        }
        y
    }

    fn place_at(&self, held: &Held, hits: &Hits) -> Option<Place> {
        let shown = self.shown.borrow();
        let mut lists = shown.lists.iter();
        if let Some((row, list)) = lists.find(|(row, _)| row.contains(held.at)) {
            return Some(Place::List(*row, *list));
        }
        match hits.at(held.at)?.target {
            Target::Spot(Spot::Item(ItemRef::Story(key))) => Some(Place::Story(key)),
            _ => None,
        }
    }

    /// All selected stories go together, but one beside them goes alone.
    fn taken_along(&self, held: &StoryKey) -> Vec<StoryKey> {
        let selected = self.list.selected();
        if selected.contains(held) {
            selected
        } else {
            vec![held.clone()]
        }
    }

    fn to_list(&self, held: &StoryKey, list: List, s: &Snapshot) -> Landing {
        let who = Who::of(&self.taken_along(held));
        match change_of_list(held, self.taken_along(held), list, s) {
            Ok(action) => {
                let (goes, name) = (who.verb("goes", "go"), name_of(list, s));
                Landing::Sends(action, format!("{} {goes} to {name}.", who.name))
            }
            Err(landing) => *landing,
        }
    }

    /// The same changes for the keyboard: where the chosen stories can go.
    pub(super) fn ways_out(&self, s: &Snapshot) -> Vec<Way> {
        let keys = self.targets();
        let Some(first) = keys.first().filter(|_| s.board.has_sprints()) else {
            return Vec::new();
        };
        let way = |(list, group)| {
            Some(Way {
                label: label(group),
                name: name_of(list, s),
                action: change_of_list(first, keys.clone(), list, s).ok()?,
            })
        };
        let groups = groups(s);
        let lists = lists(s).into_iter().zip(&groups);
        lists.filter_map(way).collect()
    }

    /// From above it goes behind the other story, and from below before it, so
    /// that every place of the list can be reached.
    fn beside(&self, held: &StoryKey, onto: &StoryKey, s: &Snapshot) -> Landing {
        let find = |key: &StoryKey| s.stories.iter().find(|story| story.key == *key);
        let nowhere = || Landing::Nothing(NOWHERE.into());
        let (Some(story), Some(other)) = (find(held), find(onto)) else {
            return nowhere();
        };
        if held == onto {
            return nowhere();
        }
        if !shares_list(s, story, other) {
            // This would be two changes: another list and a place in it.
            let list = list_of(s, other);
            let change = change_of_list(held, self.taken_along(held), list, s);
            let who = Who::of(&self.taken_along(held)).name;
            let name = name_of(list, s);
            let text = format!("Drop it on the list's name to move {who} to {name}.");
            return change.err().map_or(Landing::Refused(text), |why| *why);
        }
        if let Some(why) = denied(s, Right::Rank, std::slice::from_ref(held)) {
            return Landing::Refused(why);
        }
        let section = section_of(s, held).unwrap_or_default();
        let index = |key: &StoryKey| section.iter().position(|row| row.story.key == *key);
        let Some(from) = index(held) else {
            return nowhere();
        };
        let who = clean(&held.0);
        let (before, text) = match index(onto) {
            // One that Jira doesn't have yet comes after all others.
            None if from + 1 == section.len() => {
                return Landing::Nothing(format!("{who} is last already."));
            }
            None => (None, format!("{who} goes to the end of the list.")),
            Some(to) if to < from => {
                let text = format!("{who} goes before {}.", clean(&onto.0));
                (Some(onto.clone()), text)
            }
            Some(to) => {
                let next = section.get(to + 1).map(|row| row.story.key.clone());
                (next, format!("{who} goes behind {}.", clean(&onto.0)))
            }
        };
        let key = held.clone();
        Landing::Sends(Action::Rank { key, before }, text)
    }
}

/// The stories that the drop would move.
fn moved_by(landing: &Landing, held: &StoryKey) -> Vec<StoryKey> {
    match landing {
        Landing::Sends(Action::SetSprint { keys, .. }, _) => keys.clone(),
        _ => vec![held.clone()],
    }
}

/// The change, or why there is none.
fn change_of_list(
    held: &StoryKey,
    keys: Vec<StoryKey>,
    list: List,
    s: &Snapshot,
) -> Result<Action, Box<Landing>> {
    let refused = |why: &str| Err(Box::new(Landing::Refused(why.into())));
    if let Some(why) = denied_plan(s, &keys) {
        return refused(&why);
    }
    let sprint = match list {
        List::Unknown => return refused(HAS_NO_NAME),
        List::All if s.board == BoardKind::Unclear => return refused(IS_UNCLEAR),
        List::All => return refused(HAS_NO_BACKLOG),
        List::Sprint(id) => Some(id),
        List::Board => Some(ON_BOARD),
        List::Backlog => None,
    };
    let moving = || s.stories.iter().filter(|story| keys.contains(&story.key));
    if moving().all(|story| list_of(s, story) == list) {
        let who = Who::of(&keys);
        let (is, name) = (who.verb("is", "are"), name_of(list, s));
        let text = format!("{} {is} in {name} already.", who.name);
        return Err(Box::new(Landing::Nothing(text)));
    }
    if s.board == BoardKind::BacklogColumn {
        let column = match list {
            List::Backlog => s.backlog_column(),
            _ => s.first_column(),
        };
        let status = column.and_then(|at| s.columns.get(at)?.statuses.first());
        return match status {
            Some(status) => Ok(Action::move_story(held.clone(), status.clone())),
            None => refused(&s.service.says(HAS_NO_COLUMN)),
        };
    }
    let is_finished = || moving().all(|story| is_done(s, story));
    if s.board == BoardKind::ColumnsAndBacklog && list == List::Backlog && is_finished() {
        return refused(IS_FINISHED);
    }
    Ok(Action::SetSprint { keys, sprint })
}

/// The stories that a drop moves, for a sentence.
struct Who {
    name: String,
    is_one: bool,
}

impl Who {
    fn of(keys: &[StoryKey]) -> Self {
        let (name, is_one) = match keys {
            [key] => (clean(&key.0), true),
            keys => (format!("{} stories", keys.len()), false),
        };
        Self { name, is_one }
    }

    fn verb(&self, one: &'static str, several: &'static str) -> &'static str {
        if self.is_one { one } else { several }
    }
}

fn name_of(list: List, s: &Snapshot) -> String {
    match list {
        List::Sprint(id) => {
            let sprint = s.sprints.iter().find(|sprint| sprint.id == id);
            sprint.map_or("the sprint".into(), |sprint| {
                called_in_a_row(&s.sprints, id, &sprint.name)
            })
        }
        List::Backlog => "the backlog".into(),
        List::Board | List::All => "the board".into(),
        List::Unknown => "another sprint".into(),
    }
}
