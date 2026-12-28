//! What a change has to know about the board.

use std::collections::{BTreeSet, HashMap};

use super::board::{Board, Parts};
use super::cloud::State;
use super::lists::Source;
use crate::domain::sprint_name::called;
use crate::domain::{BoardKind, Column, Sprint, StatusId, Story, list_name};

/// A copy of what the last fetch found out. The original is locked as long as a
/// fetch runs, and a change should not wait for that.
#[derive(Clone)]
pub(super) struct Outline {
    parts: Parts,
    kind: BoardKind,
    pub rank_field: Option<u64>,
    /// The key of the project of the board, if it belongs to one.
    pub project: Option<String>,
    /// The keys of all projects with stories on the board, and of its own one. Empty as
    /// long as nobody has read the stories.
    pub projects: BTreeSet<String>,
    /// The ID of the field with the estimates, if the board has one.
    pub estimate: Option<String>,
    columns: Vec<Column>,
    sprints: Vec<Sprint>,
    statuses: HashMap<StatusId, String>,
}

impl Outline {
    pub fn of_board(board: &Board, sprints: Vec<Sprint>) -> Self {
        Self {
            parts: board.parts,
            kind: board.kind(),
            rank_field: board.rank_field,
            project: board.project.clone(),
            projects: BTreeSet::new(),
            estimate: board.estimate().map(String::from),
            columns: board.columns.clone(),
            sprints,
            statuses: HashMap::new(),
        }
    }

    /// `None` as long as the board was never read.
    pub fn of_state(state: &State) -> Option<Self> {
        let (board, _) = state.board.as_ref()?;
        let stories = state.answer.iter().flat_map(|answer| &answer.stories);
        let statuses = stories.map(|x| (x.status.id.clone(), x.status.name.clone()));
        let projects = state.answer.iter().flat_map(|answer| {
            let keys = answer
                .stories
                .iter()
                .filter_map(|x| x.key.0.rsplit_once('-'));
            let keys = keys.map(|(project, _)| project.to_string());
            keys.chain(board.project.clone())
        });
        Some(Self {
            statuses: statuses.collect(),
            projects: projects.collect(),
            ..Self::of_board(board, state.sprints.clone())
        })
    }

    pub fn has_sprints(&self) -> bool {
        self.parts.sprints
    }

    /// See [`Parts::can_plan`].
    pub fn can_plan(&self, list: Option<u64>) -> bool {
        self.parts.can_plan(list)
    }

    /// See [`Parts::sources`].
    pub fn sources(&self, list: Option<u64>) -> Vec<Source> {
        self.parts.sources(list)
    }

    /// Whether the story has to stay on the board. A backlog that is a list of its
    /// own has only stories that are still to do.
    pub fn stays_on_board(&self, story: &Story) -> bool {
        self.kind == BoardKind::ColumnsAndBacklog && self.is_done(&story.status.id) == Some(true)
    }

    /// Whether Jira didn't tell yet if there is a backlog.
    pub fn may_lack_backlog(&self) -> bool {
        self.kind == BoardKind::Unclear
    }

    pub fn list_name(&self, sprint: Option<u64>) -> String {
        list_name(sprint, &self.sprints, self.kind)
    }

    /// The same for a sprint that the board may not know, with the name from Jira.
    pub fn sprint_name(&self, id: u64, name: &str) -> String {
        called(&self.sprints, id, name)
    }

    /// Whether stories in this status are done, which are those in the last column.
    /// `None` if the board doesn't show the status.
    pub fn is_done(&self, status: &StatusId) -> Option<bool> {
        let mut columns = self.columns.iter().filter(|x| !x.statuses.is_empty());
        let has_it = |column: &Column| column.statuses.contains(status);
        let last = columns.next_back()?;
        has_it(last)
            .then_some(true)
            .or_else(|| columns.any(has_it).then_some(false))
    }

    /// The place of the column that shows this status. `None` if none does.
    pub fn column_of(&self, status: &StatusId) -> Option<usize> {
        let mut columns = self.columns.iter();
        columns.position(|column| column.statuses.contains(status))
    }

    /// How to call a status, such as `Done (column Closed)`. The cards and the board often
    /// show only the name of the column.
    pub fn status_name(&self, id: &StatusId, name: &str) -> String {
        let column = self.column_of(id).map(|at| &self.columns[at].name);
        match column.filter(|column| column.to_lowercase() != name.to_lowercase()) {
            Some(column) => format!("{name} (column {column})"),
            None => name.into(),
        }
    }

    /// How to call the target of a move: a single status, or a column.
    pub fn target_name(&self, to: &[StatusId]) -> String {
        let column = |id: &StatusId| Some(self.columns[self.column_of(id)?].name.clone());
        let name = match to {
            [only] => {
                let name = self.statuses.get(only);
                let name = name.map(|name| self.status_name(only, name));
                name.or_else(|| column(only))
            }
            _ => to.iter().find_map(column),
        };
        name.unwrap_or_else(|| "that status".into())
    }
}
