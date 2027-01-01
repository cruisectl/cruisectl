//! What an issue has right now, in the values that the form knows.

use std::fmt::Write as _;
use std::sync::LazyLock;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{ASSIGNEE, LABELS};
use crate::clean::clean;
use crate::domain::{ESTIMATE, HistoryMark, IssueId, Replaced, StoryKey, StoryValues, TEXT, TITLE};
use crate::github::answer::Missing;
use crate::github::error::{Failed, unreadable};
use crate::github::issues::create::{MOST_LABELS, no_label};
use crate::github::issues::list::{RepoName, key};
use crate::github::issues::project::EstimateField;
use crate::github::issues::talk::{no_issue, place, text};
use crate::github::issues::{refused, why};
use crate::github::prs::Answer;
use crate::github::reader::Reader;

const EDITS: &str = "userContentEdits";
/// What the form shows, by the names of the parts.
const SHOWN: [&str; 2] = ["labels", "assignees"];
const PLACES: &str = "projectItems";
const NOT_ALL: &str = "GitHub didn't give all labels and people of this issue.";

const ESTIMATES: &str = "      projectItems(first: 100, includeArchived: false) {
        nodes {
          id
          project { id }
          points: fieldValueByName(name: $estimate) {
            ...on ProjectV2ItemFieldNumberValue { number }
          }
        }
      }\n";

/// The questions for no new label, for one, and so on, each without and with the estimate.
static LOOKS: LazyLock<Vec<[String; 2]>> = LazyLock::new(|| {
    let of = |labels| [false, true].map(|has_estimate| look(labels, has_estimate));
    (0..=MOST_LABELS).map(of).collect()
});

/// A login without a right for Projects may not even name them, also not in a part that is
/// left out by a condition.
fn look(labels: usize, has_estimate: bool) -> String {
    let mut text = String::from("query IssueToEdit($owner: String!, $name: String!, $number: Int!");
    if has_estimate {
        text += ", $estimate: String!";
    }
    for at in 0..labels {
        let _ = write!(text, ", $label{at}: String!");
    }
    text += "
) {
  repository(owner: $owner, name: $name) {
    isArchived
    issue(number: $number) {
      id number title body viewerCanUpdate viewerCanLabel viewerCanAssign
      issueType { name }
      repository { nameWithOwner }
      labels(first: 100) { totalCount nodes { id name } }
      assignees(first: 100) { totalCount nodes { id login } }
      userContentEdits(first: 10) {
        totalCount
        nodes { diff editor { login ...on User { databaseId } } }
      }\n";
    if has_estimate {
        text += ESTIMATES;
    }
    text += "    }\n";
    for at in 0..labels {
        let _ = writeln!(text, "    label{at}: label(name: $label{at}) {{ id name }}");
    }
    text + "  }\n}"
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Repo {
    is_archived: bool,
    issue: Option<Issue>,
    /// The labels by the names that the question gave them.
    #[serde(flatten)]
    labels: Map<String, Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(clippy::struct_field_names, reason = "GitHub calls it so")]
struct Issue {
    id: String,
    number: u64,
    title: String,
    body: String,
    viewer_can_update: bool,
    viewer_can_label: bool,
    viewer_can_assign: bool,
    issue_type: Option<Kind>,
    repository: RepoName,
    labels: Option<All<Label>>,
    assignees: Option<All<Someone>>,
    user_content_edits: Option<All<Edit>>,
    /// Only if the board has estimates.
    project_items: Option<Places>,
}

#[derive(Debug, Deserialize)]
struct Kind {
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct All<T> {
    total_count: usize,
    nodes: Vec<Option<T>>,
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct Label {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct Someone {
    pub id: String,
    pub login: String,
}

#[derive(Debug, Deserialize)]
struct Places {
    nodes: Vec<Option<Place>>,
}

#[derive(Debug, Deserialize)]
struct Place {
    id: String,
    project: InProject,
    points: Option<Points>,
}

#[derive(Debug, Deserialize)]
struct InProject {
    id: String,
}

#[derive(Debug, Deserialize)]
struct Points {
    number: Option<f64>,
}

/// One version of the text.
#[derive(Debug, Deserialize)]
struct Edit {
    /// In spite of its name, GitHub gives the whole text here.
    diff: Option<String>,
    editor: Option<Editor>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Editor {
    login: String,
    /// `None` for an app.
    database_id: Option<u64>,
}

impl<T> All<T> {
    /// `None` if some are missing.
    pub fn whole(self) -> Option<Vec<T>> {
        let is_whole = self.nodes.len() >= self.total_count;
        self.nodes
            .into_iter()
            .collect::<Option<_>>()
            .filter(|_| is_whole)
    }
}

/// Which parts this login may change.
#[derive(Clone, Copy, Debug)]
pub(super) struct Rights {
    pub text: bool,
    pub labels: bool,
    pub people: bool,
}

/// Where the estimate is.
#[derive(Clone, Debug)]
pub(super) struct Item {
    /// Of the issue on the Project.
    pub id: String,
    pub field: EstimateField,
}

/// The issue as GitHub has it now.
#[derive(Debug)]
pub(super) struct Now {
    pub id: IssueId,
    pub key: StoryKey,
    /// With its owner.
    pub repo: String,
    pub kind: Option<String>,
    pub values: StoryValues,
    pub is_archived: bool,
    pub rights: Rights,
    pub labels: Vec<Label>,
    pub people: Vec<Someone>,
    /// `None` if it isn't on the Project.
    pub item: Option<Item>,
    /// The labels that were asked for, with the names that GitHub has.
    pub wanted: Vec<Label>,
    history: Option<History>,
}

/// The versions of the text, the newest first.
#[derive(Debug)]
struct History {
    /// GitHub counts the text that the issue began with only once it was edited.
    total: usize,
    edits: Vec<Option<Edit>>,
}

/// Reads the issue with this key. `wanted` are names of labels.
pub(super) async fn read(
    on: &Reader,
    key: &StoryKey,
    estimate: Option<&EstimateField>,
    wanted: &[&str],
) -> Result<Now, Failed> {
    let (owner, name, number) = place(key)?;
    let questions = LazyLock::force(&LOOKS).get(wanted.len()).ok_or_else(|| {
        let why = format!("cruisectl adds at most {MOST_LABELS} labels at once.");
        Failed::Refused(why)
    })?;
    let question = &questions[usize::from(estimate.is_some())];
    let mut variables = Map::new();
    variables.insert("owner".into(), json!(owner));
    variables.insert("name".into(), json!(name));
    variables.insert("number".into(), json!(number));
    if let Some(field) = estimate {
        variables.insert("estimate".into(), json!(field.name));
    }
    for (at, label) in wanted.iter().enumerate() {
        variables.insert(format!("label{at}"), json!(label));
    }
    let asked = on.ask::<Answer<Repo>>(question, variables.into()).await?;
    let (answer, missing) = asked.split();
    let missing = missing.as_ref();
    let Repo {
        is_archived,
        issue,
        labels,
    } = answer.repository;
    let issue = issue.ok_or_else(|| no_issue(missing))?;
    let parts = SHOWN.into_iter().chain(estimate.map(|_| PLACES));
    for part in parts {
        if let Some(why) = refused(missing, &format!("repository.issue.{part}")) {
            return Err(why);
        }
    }
    let labels: Result<Vec<Label>, Failed> = wanted
        .iter()
        .enumerate()
        .map(|(at, wanted)| {
            let name = format!("label{at}");
            if let Some(why) = refused(missing, &format!("repository.{name}")) {
                return Err(why);
            }
            let label = labels.get(&name).cloned().unwrap_or_default();
            let label = serde_json::from_value::<Option<Label>>(label);
            let label = label.map_err(|_| unreadable())?;
            label.ok_or_else(|| no_label(&issue.repository.name_with_owner, wanted))
        })
        .collect();
    now(issue, estimate, is_archived, labels?, missing)
}

fn now(
    issue: Issue,
    estimate: Option<&EstimateField>,
    is_archived: bool,
    wanted: Vec<Label>,
    missing: Option<&Missing>,
) -> Result<Now, Failed> {
    let not_all = || Failed::NoAnswer(NOT_ALL.into());
    let labels = issue.labels.and_then(All::whole).ok_or_else(not_all)?;
    let people = issue.assignees.and_then(All::whole).ok_or_else(not_all)?;
    let mut values = own_values(&issue.title, &issue.body);
    values.insert(LABELS.into(), names(&labels));
    values.insert(ASSIGNEE.into(), who(&people));
    let mut item = None;
    if let Some(field) = estimate {
        let places = issue.project_items.ok_or_else(unreadable)?.nodes;
        let mut places = places.into_iter().flatten();
        if let Some(place) = places.find(|place| place.project.id == field.project) {
            let points = place.points.and_then(|points| points.number);
            values.insert(ESTIMATE.into(), json!(points));
            item = Some(Item {
                id: place.id,
                field: field.clone(),
            });
        }
    }
    let is_known = why(missing, &format!("repository.issue.{EDITS}")).is_none();
    let history = issue.user_content_edits.filter(|_| is_known);
    let repo = issue.repository.name_with_owner;
    Ok(Now {
        id: IssueId(issue.id),
        key: key(&repo, issue.number),
        repo,
        kind: issue.issue_type.map(|kind| kind.name),
        values,
        is_archived,
        rights: Rights {
            text: issue.viewer_can_update,
            labels: issue.viewer_can_label,
            people: issue.viewer_can_assign,
        },
        labels,
        people,
        item,
        wanted,
        history: history.map(|all| History {
            total: all.total_count,
            edits: all.nodes,
        }),
    })
}

/// What stands in the issue itself.
pub(super) fn own_values(title: &str, body: &str) -> StoryValues {
    let body = if text(body).is_empty() {
        Value::Null
    } else {
        json!(body)
    };
    [(TITLE.to_string(), json!(title)), (TEXT.to_string(), body)].into()
}

pub(super) fn names(labels: &[Label]) -> Value {
    let names = labels.iter().map(|label| &label.name);
    json!(names.collect::<Vec<_>>())
}

/// The person, in the form that stories of Jira have too. Several are another value than
/// each of them, or a change would take the others away without a question.
pub(super) fn who(people: &[Someone]) -> Value {
    match people {
        [] => Value::Null,
        [one] => json!({"accountId": one.id}),
        [first, others @ ..] => {
            let others: Vec<_> = others.iter().map(|one| &one.id).collect();
            json!({"accountId": first.id, "others": others})
        }
    }
}

impl Now {
    pub fn get(&self, id: &str) -> &Value {
        self.values.get(id).unwrap_or(&Value::Null)
    }

    /// The people to read, `None` for nobody.
    pub fn people(&self) -> Option<String> {
        let names: Vec<_> = self.people.iter().map(|one| clean(&one.login)).collect();
        (!names.is_empty()).then(|| names.join(", "))
    }

    /// How many versions of the text there are.
    pub fn mark(&self) -> Option<HistoryMark> {
        let total = self.history.as_ref()?.edits_since_start() as u64;
        Some(HistoryMark {
            newest: total,
            total,
        })
    }

    /// The text of somebody else that ours replaced without having seen it. `None` if the
    /// history doesn't tell, also because it doesn't have our change yet.
    pub fn replaced(&self, mark: Option<&HistoryMark>, me: &str) -> Option<Vec<Replaced>> {
        let history = self.history.as_ref()?;
        let before = usize::try_from(mark?.total).ok()?;
        let added = history.edits_since_start().checked_sub(before)?;
        let new = history.edits.get(..added)?;
        let new: Option<Vec<&Edit>> = new.iter().map(Option::as_ref).collect();
        let new = new?;
        let is_ours = |edit: &&Edit| {
            let editor = edit.editor.as_ref().and_then(|editor| editor.database_id);
            editor.is_some_and(|id| id.to_string() == me)
        };
        let ours = new.iter().position(is_ours)?;
        // The user can have changed it on GitHub's page too, and nothing tells them apart.
        if new.iter().filter(|edit| is_ours(edit)).count() > 1 {
            return None;
        }
        let Some(theirs) = new.get(ours + 1) else {
            return Some(Vec::new());
        };
        let editor = theirs.editor.as_ref();
        Some(vec![Replaced {
            field: TEXT.into(),
            who: editor.map_or_else(|| "Somebody".into(), |editor| clean(&editor.login)),
            // GitHub has none for a version that somebody deleted. That isn't an empty text.
            text: theirs.diff.clone()?,
        }])
    }
}

impl History {
    /// The first edit makes two versions.
    fn edits_since_start(&self) -> usize {
        self.total.saturating_sub(1)
    }
}
