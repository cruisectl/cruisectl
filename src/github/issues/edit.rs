//! Edits issues without writing over what others wrote.
//!
//! GitHub replaces the title and the text as a whole and never says that they changed
//! meanwhile. So each change starts with a look at what the issue has now, sends only what
//! the user changed, and ends with a look at the versions of the text. Labels are added and
//! removed one by one, so those of others stay.

mod now;

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::Instant;

use self::now::{All, Item, Label, Now, Someone, names, own_values, read, who};
use super::create::{NO_TYPE, choices};
use super::list::names as parts_of;
use super::one::LIMIT;
use super::project::{EstimateField, Project, to_change};
use super::refused;
use super::talk::{FRESH, READ, text};
use crate::clean::{clean, clean_draft};
use crate::domain::{
    Base, Changed, Choice, Conflict, ESTIMATE, FormField, FormKind, HistoryMark, Landed, OpenStory,
    SavedChange, StoryChange, StoryKey, StoryValues, TEXT, TITLE,
};
use crate::github::cloud::of_change;
use crate::github::error::{Failed, unreadable};
use crate::github::reader::{Hands, Reader};
use crate::ports::PortError;

const LABELS: &str = "labels";
const ASSIGNEE: &str = "assignee";
const ARCHIVED: &str = "This repo is archived, so nobody can change its issues.";
const NO_RIGHT: &str =
    "Your GitHub login may not change this. Those who can write to the repo can.";
const NO_ESTIMATE: &str = "Your GitHub login can't change the Project.";
const LOSES: &str = "This text has tabs or hidden characters that would get lost here. Edit it in \
                     your browser.";
const NO_PEOPLE: &str = "GitHub didn't give the people who can get this issue. Open the form \
                         again later, or change it on GitHub.";
const NO_ISSUE: &str = "isn't on GitHub any more, or your login may not see it";
const NO_PROJECT: &str = "The settings name no Project any more, so this issue has no estimate.";
const NO_FIELD: &str = "The Project has no field for estimates any more.";
const CLOSED: &str = "cruisectl can't read the Project now, so the estimate can't be saved.";
const NOT_THERE: &str = "This issue isn't on the Project any more, so it has no estimate.";

macro_rules! edit {
    ($variables:expr, $estimate:expr) => {
        concat!(
            "mutation EditIssue(
  $issue: ID!
  $hasOwn: Boolean!, $title: String, $body: String, $people: [ID!]
  $adds: Boolean!, $add: [ID!]!, $removes: Boolean!, $remove: [ID!]!",
            $variables,
            "
) {
  own: updateIssue(input: {
    id: $issue, title: $title, body: $body, assigneeIds: $people
  }) @include(if: $hasOwn) {
    issue { title body assignees(first: 100) { totalCount nodes { id login } } }
  }
  added: addLabelsToLabelable(input: {
    labelableId: $issue, labelIds: $add
  }) @include(if: $adds) {
    labelable { labels(first: 100) { totalCount nodes { id name } } }
  }
  removed: removeLabelsFromLabelable(input: {
    labelableId: $issue, labelIds: $remove
  }) @include(if: $removes) {
    labelable { labels(first: 100) { totalCount nodes { id name } } }
  }",
            $estimate,
            "
}"
        )
    };
}

/// A login without a right for Projects may not even name them, so these are three.
const EDIT: &str = edit!("", "");
const EDIT_WITH_ESTIMATE: &str = edit!(
    "
  $project: ID!, $item: ID!, $field: ID!, $points: Float!",
    "
  estimate: updateProjectV2ItemFieldValue(input: {
    projectId: $project, itemId: $item, fieldId: $field, value: {number: $points}
  }) { projectV2Item { id } }"
);
const EDIT_WITHOUT_ESTIMATE: &str = edit!(
    "
  $project: ID!, $item: ID!, $field: ID!",
    "
  estimate: clearProjectV2ItemFieldValue(input: {
    projectId: $project, itemId: $item, fieldId: $field
  }) { projectV2Item { id } }"
);

/// What the answer to a change has.
#[derive(Deserialize)]
struct Own {
    title: String,
    body: String,
    assignees: All<Someone>,
}

const TELLS: &str = "GitHub can send a message to everybody whose @name you add to the text.";

pub(super) async fn open(
    on: &Reader,
    project: Option<&Project<'_>>,
    key: &StoryKey,
) -> Result<OpenStory, Failed> {
    let on = on.until(Instant::now() + LIMIT);
    let estimate = estimate_of(&on, project).await?;
    let now = read(&on, key, estimate.as_ref(), &[]).await?;
    let mut locked = locked(&now);
    let (mut people, short) = if now.rights.people {
        // All else can be changed without them.
        choices(&on, parts_of(&now.repo)?)
            .await
            .unwrap_or_else(|_| {
                locked
                    .entry(ASSIGNEE.into())
                    .or_insert_with(|| NO_PEOPLE.into());
                (Vec::new(), Some(NO_PEOPLE.into()))
            })
    } else {
        (Vec::new(), None)
    };
    for one in &now.people {
        if people.iter().all(|choice| choice.via != one.id) {
            people.push(Choice {
                via: one.id.clone(),
                label: clean(&one.login),
            });
        }
    }
    let body = now.get(TEXT).as_str().unwrap_or_default();
    let shown = clean_draft(body);
    if shown != body.replace("\r\n", "\n") {
        locked.entry(TEXT.into()).or_insert_with(|| LOSES.into());
    }
    let shown = match shown.trim_end() {
        "" => String::new(),
        // As an editor ends a file. Otherwise it would look like a change.
        shown => format!("{shown}\n"),
    };
    let number = now.key.0.rsplit_once('#').map_or("", |(_, number)| number);
    Ok(OpenStory {
        url: format!("https://{}/{}/issues/{number}", on.host(), now.repo),
        id: now.id,
        key: now.key,
        project: now.repo,
        kind: now.kind.unwrap_or_else(|| NO_TYPE.into()),
        base: Base::new(now.values, shown),
        fields: vec![
            field(LABELS, "Labels", FormKind::Names),
            field(ASSIGNEE, "Assignee", FormKind::Person(people)),
        ],
        locked,
        // This one last, since there may not be room for all.
        notes: short.into_iter().chain([TELLS.into()]).collect(),
    })
}

fn field(id: &str, name: &str, kind: FormKind) -> FormField {
    FormField {
        id: id.into(),
        name: name.into(),
        kind,
        is_required: false,
    }
}

/// The field for estimates. Without a right to read the Project, the board has none.
async fn estimate_of(
    on: &Reader,
    project: Option<&Project<'_>>,
) -> Result<Option<EstimateField>, Failed> {
    let Some(project) = project else {
        return Ok(None);
    };
    match project.estimate_field(on).await {
        Err(error) if error.is_closed_to_us() => Ok(None),
        found => found,
    }
}

fn locked(now: &Now) -> BTreeMap<String, String> {
    let no_right = if now.is_archived { ARCHIVED } else { NO_RIGHT };
    let rights = &now.rights;
    let all = [
        (TITLE, rights.text),
        (TEXT, rights.text),
        (LABELS, rights.labels),
        (ASSIGNEE, rights.people),
    ];
    let closed = all.into_iter().filter(|(_, is_open)| !is_open);
    let mut locked: BTreeMap<String, String> = closed
        .map(|(id, _)| (id.to_string(), no_right.to_string()))
        .collect();
    if now.people.len() > 1 {
        let people = now.people().unwrap_or_default();
        locked
            .entry(ASSIGNEE.into())
            .or_insert_with(|| format!("{people} have this issue. Change that on GitHub."));
    }
    if now.item.as_ref().is_some_and(|it| it.field.is_read_only) {
        locked.insert(ESTIMATE.into(), NO_ESTIMATE.into());
    }
    locked
}

/// The versions of the text so far.
pub(super) async fn mark(on: &Reader, key: &StoryKey) -> Result<Option<HistoryMark>, Failed> {
    let on = on.until(Instant::now() + READ);
    Ok(read(&on, key, None, &[]).await?.mark())
}

/// The issue of this change as it is now, with the labels that it wants to have. An error if
/// nothing of the change may be sent.
async fn before(
    on: &Reader,
    project: Option<&Project<'_>>,
    change: &StoryChange,
) -> Result<Now, Failed> {
    let estimate = if change.after.contains_key(ESTIMATE) {
        Some(estimate_to_change(on, project).await?)
    } else {
        None
    };
    let now = read(on, &change.key, estimate.as_ref(), &new_labels(change)).await?;
    may_change(change, &now)?;
    Ok(now)
}

/// The same as [`estimate_of`], but an estimate waits for it, so the user has to know what is
/// in the way.
async fn estimate_to_change(
    on: &Reader,
    project: Option<&Project<'_>>,
) -> Result<EstimateField, Failed> {
    let refused = |why: &str| Failed::Refused(why.into());
    let project = project.ok_or_else(|| refused(NO_PROJECT))?;
    match project.estimate_field(on).await {
        Ok(field) => field.ok_or_else(|| refused(NO_FIELD)),
        Err(error) if error.is_closed_to_us() => Err(refused(&format!("{CLOSED} {error}"))),
        Err(error) => Err(error),
    }
}

/// Whether the issue is still where the user saw it. Nothing of the change may be sent before.
fn may_change(change: &StoryChange, now: &Now) -> Result<(), Failed> {
    let old = &change.key;
    if !now.key.0.eq_ignore_ascii_case(&old.0) {
        let why = format!(
            "{old} is {} now, so nothing was sent. Sync to see it.",
            now.key
        );
        return Err(Failed::Refused(why));
    }
    if now.id != change.id {
        let why = format!("{old} is another issue on GitHub now, so nothing was sent.");
        return Err(Failed::Refused(why));
    }
    if change.after.contains_key(ESTIMATE) && now.item.is_none() {
        return Err(Failed::Refused(NOT_THERE.into()));
    }
    Ok(())
}

/// What still has to be sent, now that others may have written too.
#[derive(Default)]
struct Plan {
    /// The whole new values.
    values: StoryValues,
    add: Vec<String>,
    remove: Vec<String>,
}

pub(super) async fn change(
    hands: &Hands<'_>,
    project: Option<&Project<'_>>,
    change: &StoryChange,
) -> Result<Changed, PortError> {
    let start = Instant::now();
    let on = hands.reader();
    let now = before(&on.until(start + READ), project, change).await;
    let latest = Instant::now() + FRESH;
    let now = now.map_err(|error| of_change(error.before_change()))?;
    let plan = match plan(change, &now) {
        Ok(plan) => plan,
        Err(conflicts) => return Ok(Changed::Conflict(conflicts)),
    };
    let pick = |from: &StoryValues, refused: &[(String, String)]| -> StoryValues {
        let ids = change.after.keys();
        let taken = ids.filter(|id| refused.iter().all(|(other, _)| other != *id));
        let values = taken.map(|id| (id.clone(), from.get(id).cloned().unwrap_or_default()));
        values.collect()
    };
    if plan.values.is_empty() {
        let same = pick(&now.values, &[]);
        return Ok(Changed::Saved(Box::new(SavedChange {
            before: same.clone(),
            now: same,
            ..SavedChange::default()
        })));
    }
    let (mutation, variables) = plan.request(&now);
    let sent = hands.change_until(latest, mutation, variables).await;
    let sent = sent.map_err(|error| of_change(to_change(error)))?;
    let (mut data, missing) = sent.split();
    let mut after = now.values.clone();
    let mut refusals: Vec<(String, String)> = Vec::new();
    for (part, fields) in plan.parts() {
        let made = data[part].take();
        // An error that comes with a result isn't about the change, which was made.
        let is_refused = made.is_null();
        if let Some(values) = values_of(part, made, &plan) {
            after.extend(values);
            continue;
        }
        let why = refused(missing.as_ref(), part).filter(|_| is_refused);
        let why = why.unwrap_or_else(unreadable);
        let why = match of_change(to_change(why)) {
            error @ (PortError::NoAnswer(_) | PortError::Other(_)) => return Err(error),
            error => error,
        };
        refusals.extend(fields.iter().map(|id| (id.clone(), why.to_string())));
    }
    // Some of the labels can be changed although others were refused.
    let is_in_part = !is_same(LABELS, &after_of(&after, LABELS), now.get(LABELS));
    refusals.retain(|(id, _)| id != LABELS || !is_in_part);
    refusals.sort();
    refusals.dedup_by(|one, other| one.0 == other.0);

    let values = pick(&after, &refusals);
    let differs = values.iter().filter(|(id, value)| {
        let sent = plan.values.get(*id);
        sent.is_some_and(|sent| !is_same(id, sent, value))
    });
    let differs = differs.map(|(id, _)| id.clone()).collect();
    let mut replaced = Some(Vec::new());
    if plan.values.contains_key(TEXT) && values.contains_key(TEXT) {
        let later = read(&on.until(start + LIMIT), &change.key, None, &[]).await;
        let mark = now.mark();
        replaced = later
            .ok()
            .and_then(|later| later.replaced(mark.as_ref(), &on.me().id));
    }
    Ok(Changed::Saved(Box::new(SavedChange {
        before: pick(&now.values, &refusals),
        now: values,
        differs,
        is_merged: false,
        is_unchecked: replaced.is_none(),
        replaced: replaced.unwrap_or_default(),
        refused: refusals,
    })))
}

/// Never sends anything. An answer is needed for each field, or the change would stay unclear
/// for good: the issue can have left the Project since, and its repo can have another name.
pub(super) async fn find(
    on: &Reader,
    project: Option<&Project<'_>>,
    change: &StoryChange,
) -> Result<Landed, Failed> {
    let on = on.until(Instant::now() + LIMIT);
    let estimate = if change.after.contains_key(ESTIMATE) {
        estimate_of(&on, project).await?
    } else {
        None
    };
    let gone = |why: &str| Landed {
        gone: Some(format!(
            "{} {why}, so nobody can tell what became of the change.",
            change.key
        )),
        ..Landed::default()
    };
    let now = match read(&on, &change.key, estimate.as_ref(), &[]).await {
        Err(Failed::NotFound) => return Ok(gone(NO_ISSUE)),
        now => now?,
    };
    if now.id != change.id {
        return Ok(gone("is another issue on GitHub now"));
    }
    let mut landed = Landed::default();
    for (id, after) in &change.after {
        if id == ESTIMATE && now.item.is_none() {
            landed.missing.push(id.clone());
            continue;
        }
        let (before, there) = (after_of(&change.before, id), now.get(id));
        landed.now.insert(id.clone(), there.clone());
        let (is_there, is_possible) = if id == LABELS {
            (
                is_same(id, &with_labels(&before, after, there), there),
                true,
            )
        } else {
            (is_same(id, after, there), is_same(id, &before, there))
        };
        let list = match (is_there, is_possible) {
            (true, _) => &mut landed.there,
            (false, true) => &mut landed.missing,
            (false, false) => &mut landed.other,
        };
        list.push(id.clone());
    }
    if landed.there.iter().any(|id| id == TEXT) {
        let replaced = now.replaced(change.mark.as_ref(), &on.me().id);
        landed.is_unchecked = replaced.is_none();
        landed.replaced = replaced.unwrap_or_default();
    }
    Ok(landed)
}

fn after_of(values: &StoryValues, id: &str) -> Value {
    values.get(id).cloned().unwrap_or_default()
}

/// The labels that the user added.
fn new_labels(change: &StoryChange) -> Vec<&str> {
    let before = change.before.get(LABELS).unwrap_or(&Value::Null);
    let after = change.after.get(LABELS).unwrap_or(&Value::Null);
    let new = list(after).filter(|label| !has(before, label));
    let mut names: Vec<&str> = Vec::new();
    for name in new.filter_map(Value::as_str) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

fn plan(change: &StoryChange, now: &Now) -> Result<Plan, Vec<Conflict>> {
    let mut plan = Plan::default();
    let mut conflicts = Vec::new();
    for (id, after) in &change.after {
        let (before, there) = (after_of(&change.before, id), now.get(id));
        let agreed = change.replaces.get(id);
        let is_free = is_same(id, &before, there)
            || agreed.is_some_and(|seen| is_same(id, seen, there))
            // Both changed it to the same, or it is a list that takes both.
            || !change.exact && (id == LABELS || is_same(id, after, there));
        if !is_free {
            conflicts.push(conflict(id, &before, after, now));
            continue;
        }
        if id == LABELS {
            let wanted = now.wanted.iter();
            let new = wanted.filter(|label| now.labels.iter().all(|it| it.id != label.id));
            plan.add = new.map(|label| label.id.clone()).collect();
            let gone = now.labels.iter().filter(|label| {
                let name = json!(label.name);
                has(&before, &name) && !has(after, &name)
            });
            plan.remove = gone.map(|label| label.id.clone()).collect();
            if plan.add.is_empty() && plan.remove.is_empty() {
                continue;
            }
            let kept = now.labels.iter().filter(|it| !plan.remove.contains(&it.id));
            let new = now.wanted.iter().filter(|it| plan.add.contains(&it.id));
            let all: Vec<Label> = kept.chain(new).cloned().collect();
            plan.values.insert(id.clone(), names(&all));
        } else if !is_same(id, after, there) {
            plan.values.insert(id.clone(), after.clone());
        }
    }
    if conflicts.is_empty() {
        Ok(plan)
    } else {
        Err(conflicts)
    }
}

fn conflict(id: &str, before: &Value, after: &Value, now: &Now) -> Conflict {
    let there = now.get(id);
    let shown = match (id, there) {
        (ASSIGNEE, _) => now.people().unwrap_or_default(),
        (_, Value::Null) => String::new(),
        (_, Value::String(body)) => text(body),
        (_, Value::Array(_)) => {
            let names: Vec<_> = list(there).filter_map(Value::as_str).collect();
            names.join(", ")
        }
        (_, other) => other.to_string(),
    };
    let words = |value: &Value| text(value.as_str().unwrap_or_default());
    Conflict {
        field: id.into(),
        now: there.clone(),
        theirs: shown,
        text: (id == TEXT).then(|| (words(before), words(after))),
    }
}

/// Whether two values of a field are the same for a reader.
fn is_same(id: &str, one: &Value, other: &Value) -> bool {
    let words = |value: &Value| text(value.as_str().unwrap_or_default());
    match id {
        TITLE | TEXT => words(one) == words(other),
        LABELS => {
            let has_all = |one: &Value, other: &Value| list(one).all(|label| has(other, label));
            has_all(one, other) && has_all(other, one)
        }
        ESTIMATE => one.as_f64() == other.as_f64(),
        // GitHub gives several in an order of its own.
        ASSIGNEE => everybody(one) == everybody(other),
        _ => one == other,
    }
}

/// The IDs of the people in a value of [`who`].
fn everybody(value: &Value) -> BTreeSet<&str> {
    let first = value["accountId"].as_str();
    let others = list(&value["others"]).filter_map(Value::as_str);
    first.into_iter().chain(others).collect()
}

/// The labels of now with what the user added and without what the user removed.
fn with_labels(before: &Value, after: &Value, now: &Value) -> Value {
    let kept = list(now).filter(|label| !has(before, label) || has(after, label));
    let added = list(after).filter(|label| !has(before, label) && !has(now, label));
    json!(kept.chain(added).collect::<Vec<_>>())
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

/// GitHub doesn't tell capital letters apart in the names of labels.
fn has(labels: &Value, label: &Value) -> bool {
    let name = |label: &Value| label.as_str().map(str::to_lowercase);
    list(labels).any(|one| name(one) == name(label))
}

impl Plan {
    /// The parts of the request, and the fields that each of them changes.
    fn parts(&self) -> Vec<(&'static str, Vec<String>)> {
        let of = |ids: &[&str]| -> Vec<String> {
            let ids = ids.iter().filter(|id| self.values.contains_key(**id));
            ids.map(ToString::to_string).collect()
        };
        let own = of(&[TITLE, TEXT, ASSIGNEE]);
        let estimate = of(&[ESTIMATE]);
        let labels = vec![LABELS.to_string()];
        [
            ("own", !own.is_empty(), own.clone()),
            ("added", !self.add.is_empty(), labels.clone()),
            ("removed", !self.remove.is_empty(), labels),
            ("estimate", !estimate.is_empty(), estimate.clone()),
        ]
        .into_iter()
        .filter_map(|(part, is_sent, fields)| is_sent.then_some((part, fields)))
        .collect()
    }

    fn request(&self, now: &Now) -> (&'static str, Value) {
        let own = [TITLE, TEXT, ASSIGNEE];
        let mut variables = json!({
            "issue": now.id.0,
            "hasOwn": own.iter().any(|id| self.values.contains_key(*id)),
            "adds": !self.add.is_empty(),
            "add": self.add,
            "removes": !self.remove.is_empty(),
            "remove": self.remove,
        });
        if let Some(title) = self.values.get(TITLE) {
            variables["title"] = title.clone();
        }
        if let Some(body) = self.values.get(TEXT) {
            let body = body.as_str().unwrap_or_default();
            variables["body"] = json!(body.trim_end());
        }
        if let Some(people) = self.values.get(ASSIGNEE) {
            // The form picks one, but an undo can bring several back.
            variables["people"] = json!(everybody(people));
        }
        let points = self.values.get(ESTIMATE);
        let Some((points, Item { id, field })) = points.zip(now.item.as_ref()) else {
            return (EDIT, variables);
        };
        variables["project"] = json!(field.project);
        variables["item"] = json!(id);
        variables["field"] = json!(field.id);
        if points.is_null() {
            return (EDIT_WITHOUT_ESTIMATE, variables);
        }
        variables["points"] = points.clone();
        (EDIT_WITH_ESTIMATE, variables)
    }
}

/// What the issue has after this part of a change. `None` if GitHub didn't make it.
fn values_of(part: &str, mut made: Value, plan: &Plan) -> Option<StoryValues> {
    match part {
        "own" => {
            let own: Own = serde_json::from_value(made["issue"].take()).ok()?;
            let mut values = own_values(&own.title, &own.body);
            values.insert(ASSIGNEE.into(), who(&own.assignees.whole()?));
            Some(values)
        }
        "estimate" => {
            let is_made = made["projectV2Item"]["id"].is_string();
            let points = after_of(&plan.values, ESTIMATE);
            is_made.then(|| [(ESTIMATE.to_string(), points)].into())
        }
        _ => {
            let labels = made["labelable"]["labels"].take();
            let labels: All<Label> = serde_json::from_value(labels).ok()?;
            Some([(LABELS.to_string(), names(&labels.whole()?))].into())
        }
    }
}

#[cfg(test)]
mod tests;
