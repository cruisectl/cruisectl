//! What the fields of a Project mean for the board.
//!
//! Only their names and kinds tell that, since every Project has its own.

use jiff::ToSpan;
use jiff::civil::Date;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::clean::clean;
use crate::domain::{Sprint, Status, StatusId};

const STATUS: &str = "status";
/// Of several iteration fields, these come first. Another one can stand for a quarter.
const SPRINTS: [&str; 2] = ["sprint", "iteration"];
/// The first of these that is there.
const ESTIMATES: [&str; 3] = ["estimate", "story points", "points"];

/// A field as GitHub gives it. It has options or iterations only if it's of that kind.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Field {
    id: String,
    name: String,
    data_type: String,
    #[serde(default)]
    options: Vec<Choice>,
    configuration: Option<Configuration>,
}

/// One that somebody can choose as the status.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(in crate::github::issues) struct Choice {
    id: String,
    name: String,
}

/// The one that an issue has. GitHub's schema doesn't promise any of it.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::github::issues) struct Chosen {
    option_id: Option<String>,
    name: Option<String>,
}

impl Chosen {
    /// What it lacks can come from the field, if that has exactly one such choice.
    pub fn choice(self, all: &[Choice]) -> Result<Option<Choice>, Unread> {
        let mut same = match (self.option_id, self.name) {
            (None, None) => return Ok(None),
            (Some(id), Some(name)) => return Ok(Some(Choice { id, name })),
            (Some(id), None) => all.iter().filter(|it| it.id == id).collect::<Vec<_>>(),
            (None, Some(name)) => all.iter().filter(|it| it.name == name).collect(),
        };
        let one = same.pop().filter(|_| same.is_empty());
        one.cloned().map(Some).ok_or(Unread)
    }
}

/// GitHub gave a value that says nothing to us.
#[derive(Debug)]
pub(in crate::github::issues) struct Unread;

impl Choice {
    /// As GitHub has it.
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn shown(&self) -> Status {
        Status {
            id: StatusId(self.id.clone()).on_project(),
            name: clean(&self.name),
        }
    }
}

#[derive(Debug, Deserialize)]
struct Configuration {
    /// Those that are over are in another list.
    iterations: Vec<Iteration>,
}

/// GitHub's word for a sprint.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Iteration {
    /// An issue names it differently from its field.
    #[serde(alias = "iterationId")]
    id: String,
    title: String,
    start_date: Date,
    /// In days.
    duration: i64,
}

impl Iteration {
    /// `None` once it's over.
    pub fn sprint(&self, today: Date) -> Option<Sprint> {
        let days = self.duration.saturating_sub(1).clamp(0, 10_000);
        let ends = self.start_date.saturating_add(days.days());
        (ends >= today).then(|| Sprint {
            id: number(&self.id),
            name: clean(&self.title),
            goal: String::new(),
            ends: Some(ends),
            active: self.start_date <= today,
        })
    }

    /// As GitHub has it.
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn starts(&self) -> Date {
        self.start_date
    }

    pub fn is(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

/// A sprint has a number, but GitHub's iterations have short texts. The same text always
/// makes the same number, as the engine remembers it. The database has room for 63 bits,
/// and 0 stands for the board itself.
fn number(id: &str) -> u64 {
    let hash = Sha256::digest(id);
    let start = hash.iter().take(8);
    let number = start.fold(0, |number: u64, byte| (number << 8) | u64::from(*byte));
    (number >> 1).max(1)
}

/// The fields that the board uses.
#[derive(Debug, Default)]
pub(super) struct Fields {
    /// The ID of the Project.
    pub project: String,
    /// Whether the login surely may not change the Project.
    pub is_locked: bool,
    pub status: Option<Used>,
    pub sprint: Option<Used>,
    pub estimate: Option<Used>,
    /// Those of the status, from left to right.
    pub choices: Vec<Choice>,
    pub iterations: Vec<Iteration>,
}

/// A field, and how to ask for its values.
#[derive(Debug)]
pub(super) struct Used {
    pub id: String,
    /// As GitHub has it, not for the screen.
    pub name: String,
}

impl Fields {
    pub fn of(all: Vec<Field>) -> Self {
        let mut fields = Self::default();
        let mut best = ESTIMATES.len();
        let mut best_sprint = SPRINTS.len() + 1;
        for field in all {
            let name = field.name.trim().to_lowercase();
            let used = Used {
                id: field.id,
                name: field.name,
            };
            match &*field.data_type {
                // Without options it says nothing about any issue.
                "SINGLE_SELECT" if name == STATUS && !field.options.is_empty() => {
                    fields.status = Some(used);
                    fields.choices = field.options;
                }
                "ITERATION" => {
                    let known = SPRINTS.iter().position(|known| *known == name);
                    let place = known.unwrap_or(SPRINTS.len());
                    if place >= best_sprint {
                        continue;
                    }
                    best_sprint = place;
                    fields.sprint = Some(used);
                    fields.iterations = field
                        .configuration
                        .map_or_else(Vec::new, |it| it.iterations);
                }
                "NUMBER" => {
                    let place = ESTIMATES[..best].iter().position(|known| *known == name);
                    if let Some(place) = place {
                        best = place;
                        fields.estimate = Some(used);
                    }
                }
                _ => {}
            }
        }
        fields
    }
}
