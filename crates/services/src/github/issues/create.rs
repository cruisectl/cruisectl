//! Creates issues, and finds one again whose answer got lost.
//!
//! GitHub would take the same issue twice, and keeps no mark of ours with it. After a lost
//! answer, only the title, the text and the time can tell whether it is there.

mod find;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::LazyLock;

use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::time::Instant;

pub(super) use self::find::find;
use super::list::{Nodes, RepoName, key, names};
use super::one::LIMIT;
use super::project::Project;
use super::project::arrival;
use super::talk::{FRESH, READ};
use crate::clean::clean;
use crate::domain::{
    Choice, Created, FormField, FormKind, IssueId, NewStory, RepoRight, StoryForm, StoryKey,
};
use crate::github::cloud::of_change;
use crate::github::error::{Failed, unreadable};
use crate::github::prs::{About, Answer, PageInfo};
use crate::github::reader::{Hands, Reader};
use crate::ports::PortError;

/// What an issue without a type is called.
pub(super) const NO_TYPE: &str = "Issue";
const LABELS: &str = "labels";
const ASSIGNEE: &str = "assignee";
/// What stayed behind besides the fields of the form.
const TYPE: &str = "type";
const PROJECT: &str = "project";
/// Nobody finds a name in a longer list, and each hundred costs a request.
const MOST_PEOPLE: usize = 500;
const TELLS: &str = "GitHub sends a message to everybody whose @name is in the text.";
const FIRST_PEOPLE: &str = "More people can get this issue than the list has. Give it to others on \
                            GitHub.";
pub(super) const MOST_LABELS: usize = 20;

const FORM: &str = "query IssueForm($owner: String!, $name: String!, $after: String) {
  repository(owner: $owner, name: $name) {
    nameWithOwner viewerPermission isArchived hasIssuesEnabled isPrivate
    issueTypes(first: 100) { nodes { id name isEnabled } }
    assignableUsers(first: 100, after: $after) {
      pageInfo { hasNextPage endCursor }
      nodes { id login }
    }
  }
}";

/// Without a word about Projects, since a login without a right for them may not even name
/// them. The issue goes there afterwards.
const CREATE: &str = "mutation CreateIssue(
  $repo: ID!, $title: String!, $body: String!, $labels: [ID!], $people: [ID!], $type: ID
) {
  made: createIssue(input: {
    repositoryId: $repo, title: $title, body: $body, labelIds: $labels
    assigneeIds: $people, issueTypeId: $type
  }) {
    issue {
      id number
      repository { nameWithOwner }
      labels(first: 100) { nodes { id } }
      assignees(first: 100) { nodes { id } }
      issueType { id }
    }
  }
}";

/// The questions right before a change, for no label, for one, and so on.
static BEFORE: LazyLock<Vec<String>> = LazyLock::new(|| (0..=MOST_LABELS).map(before).collect());

fn before(labels: usize) -> String {
    let mut text = String::from("query BeforeIssue($owner: String!, $name: String!");
    for at in 0..labels {
        let _ = write!(text, ", $label{at}: String!");
    }
    text += ") {
  repository(owner: $owner, name: $name) {
    id nameWithOwner viewerPermission isArchived hasIssuesEnabled
    issueTypes(first: 100) { nodes { id name isEnabled } }\n";
    for at in 0..labels {
        let _ = writeln!(text, "    label{at}: label(name: $label{at}) {{ id }}");
    }
    text + "  }\n}"
}

/// What every question here asks about the repo.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Place {
    #[serde(flatten)]
    about: About,
    #[serde(flatten)]
    name: RepoName,
    is_archived: bool,
    has_issues_enabled: bool,
    /// `None` for the repos of a person.
    issue_types: Option<Nodes<Type>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Type {
    id: String,
    name: String,
    is_enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WithPeople {
    #[serde(flatten)]
    place: Place,
    /// Also for a repo that a whole company can read.
    is_private: bool,
    assignable_users: Option<People>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct People {
    page_info: PageInfo,
    nodes: Vec<Option<Someone>>,
}

#[derive(Debug, Deserialize)]
struct Someone {
    id: String,
    login: String,
}

#[derive(Debug, Deserialize)]
struct WithLabels {
    id: String,
    #[serde(flatten)]
    place: Place,
    /// The labels by the names that the question gave them.
    #[serde(flatten)]
    labels: Map<String, Value>,
}

#[derive(Debug, Deserialize)]
struct Named {
    id: String,
    number: u64,
    repository: RepoName,
}

impl Named {
    fn key(&self) -> StoryKey {
        key(&self.repository.name_with_owner, self.number)
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct New {
    #[serde(flatten)]
    named: Named,
    labels: Option<Nodes<Id>>,
    assignees: Option<Nodes<Id>>,
    issue_type: Option<Id>,
}

#[derive(Debug, Deserialize)]
struct Id {
    id: String,
}

impl Place {
    /// Why nobody can create an issue here.
    fn refusal(&self) -> Result<(), Failed> {
        let repo = clean(&self.name.name_with_owner);
        let why = match () {
            () if self.is_archived => {
                format!("{repo} is archived, so nobody can create issues in it.")
            }
            () if !self.has_issues_enabled => {
                format!("Issues are turned off in {repo}. Turn them on in its settings on GitHub.")
            }
            () => return Ok(()),
        };
        Err(Failed::Refused(why))
    }

    /// GitHub drops labels, people and types of others without a word.
    fn takes_fields(&self) -> bool {
        self.about.right() != RepoRight::Read
    }

    fn types(&self) -> impl Iterator<Item = &Type> {
        let all = self.issue_types.iter().flat_map(|all| &all.nodes);
        all.flatten().filter(|one| one.is_enabled)
    }

    fn kinds(&self) -> Vec<String> {
        let types: Vec<_> = self.types().map(|one| one.name.clone()).collect();
        let has_same = types.iter().any(|name| name == NO_TYPE);
        let none = (!has_same).then(|| NO_TYPE.to_string());
        none.into_iter().chain(types).collect()
    }

    /// The ID of this type, `None` for no type.
    fn kind(&self, name: &str) -> Result<Option<&str>, Failed> {
        match self.types().find(|one| one.name == name) {
            Some(one) => Ok(Some(&one.id)),
            None if name == NO_TYPE => Ok(None),
            None => Err(Failed::Refused(format!(
                "{} has no issue type {} any more. Pick another one.",
                clean(&self.name.name_with_owner),
                clean(name)
            ))),
        }
    }
}

/// What to fill in for an issue of this type.
pub(super) async fn form(
    on: &Reader,
    project: Option<&Project<'_>>,
    repo: &str,
    kind: Option<&str>,
) -> Result<StoryForm, Failed> {
    let (owner, name) = names(repo)?;
    let on = on.until(Instant::now() + LIMIT);
    let variables = json!({"owner": owner, "name": name});
    let (answer, missing) = on.ask::<Answer<WithPeople>>(FORM, variables).await?.split();
    let WithPeople {
        place,
        is_private,
        assignable_users,
    } = answer.repository;
    place.refusal()?;
    let missing = missing.as_ref();
    if let Some(why) = super::why(missing, "repository.issueTypes") {
        return Err(why);
    }
    let kind = kind.unwrap_or(NO_TYPE);
    place.kind(kind)?;
    let has_estimate = match project {
        Some(project) => match project.target(&on).await {
            Ok(target) => target.has_estimate && !target.is_closed,
            // The board shows the issues of the repos then.
            Err(error) if error.is_closed_to_us() => false,
            Err(error) => return Err(error),
        },
        None => false,
    };
    let (mut fields, mut notes) = (Vec::new(), Vec::new());
    if place.takes_fields() {
        fields.push(field(LABELS, "Labels", FormKind::Names));
        let why = super::reason(missing, "repository.assignableUsers");
        let (people, short) = people(&on, (owner, name), assignable_users, why).await;
        if !people.is_empty() {
            fields.push(field(ASSIGNEE, "Assignee", FormKind::Person(people)));
        }
        notes.extend(short);
    }
    // The last one, since there may not be room for all.
    notes.push(TELLS.into());
    Ok(StoryForm {
        project: repo.into(),
        projects: Vec::new(),
        kinds: place.kinds(),
        kind: kind.into(),
        fields,
        cannot: Vec::new(),
        text: None,
        has_estimate,
        is_public: !is_private,
        notes,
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

/// Whom an issue of this repo can be given to, and what to say if somebody is missing.
pub(super) async fn choices(
    on: &Reader,
    repo: (&str, &str),
) -> Result<(Vec<Choice>, Option<String>), Failed> {
    let variables = json!({"owner": repo.0, "name": repo.1});
    let answer = on.ask::<Answer<WithPeople>>(FORM, variables).await?;
    let (answer, missing) = answer.split();
    let why = super::reason(missing.as_ref(), "repository.assignableUsers");
    Ok(people(on, repo, answer.repository.assignable_users, why).await)
}

/// Everybody who can get an issue of the repo, as far as somebody would look for them, and what
/// to say if somebody is missing. That is no reason to have no form.
async fn people(
    on: &Reader,
    (owner, name): (&str, &str),
    first: Option<People>,
    mut why: Option<String>,
) -> (Vec<Choice>, Option<String>) {
    let mut people: Vec<Choice> = Vec::new();
    let (mut page, mut is_short) = (first, false);
    let mut before: Option<String> = None;
    while let Some(found) = page.take() {
        is_short |= found.nodes.iter().any(Option::is_none);
        let named = found.nodes.into_iter().flatten().map(|one| Choice {
            via: one.id,
            label: clean(&one.login),
        });
        people.extend(named);
        if !found.page_info.has_next_page {
            let is_whole = why.is_none() && !is_short;
            return (people, (!is_whole).then(|| lacks_people(why)));
        }
        if people.len() >= MOST_PEOPLE {
            return (people, Some(FIRST_PEOPLE.into()));
        }
        let after = found.page_info.end_cursor;
        if after.is_none() || after == before {
            break;
        }
        let variables = json!({"owner": owner, "name": name, "after": after});
        match on.ask::<Answer<WithPeople>>(FORM, variables).await {
            Ok(next) => {
                let (next, missing) = next.split();
                let here = super::reason(missing.as_ref(), "repository.assignableUsers");
                why = why.or(here);
                page = next.repository.assignable_users;
            }
            Err(error) => why = Some(error.to_string()),
        }
        before = after;
    }
    (people, Some(lacks_people(why)))
}

fn lacks_people(why: Option<String>) -> String {
    let why = why.unwrap_or_default();
    format!("GitHub didn't give all people who can get this issue. {why}")
        .trim_end()
        .into()
}

/// What goes to GitHub, and what of the story can't go there.
struct Prepared {
    variables: Map<String, Value>,
    labels: Vec<String>,
    person: Option<String>,
    kind: Option<String>,
    left_out: BTreeSet<&'static str>,
    /// See [`unknown`].
    unknown: Vec<String>,
}

/// Sends the issue once, after a look at what the repo has now.
pub(super) async fn create(
    hands: &Hands<'_>,
    project: Option<&Project<'_>>,
    repo: &str,
    story: &NewStory,
) -> Result<Created, PortError> {
    let start = Instant::now();
    let on = hands.reader().until(start + READ);
    let target = match project {
        Some(project) => match project.target(&on).await {
            Ok(target) => Some(target).filter(|target| !target.is_closed),
            Err(error) if error.is_closed_to_us() => None,
            Err(error) => return Err(not_sent(error)),
        },
        None => None,
    };
    let prepared = prepare(&on, repo, story).await;
    let latest = Instant::now() + FRESH;
    let mut prepared = prepared.map_err(not_sent)?;
    let variables = Value::Object(prepared.variables.clone());
    let sent = hands.change_until(latest, CREATE, variables).await;
    let (mut made, _) = sent.map_err(of_change)?.split();
    let issue = made["made"]["issue"].take();
    let issue: New = serde_json::from_value(issue).map_err(|_| of_change(unreadable()))?;
    let id = IssueId(issue.named.id.clone());
    prepared.compare(&issue);
    if project.is_some() {
        let is_there = match &target {
            Some(target) => arrival::add(hands, start, &target.id, &id).await,
            None => false,
        };
        // Without this, it could be missing on the board, and nobody would know why.
        if !is_there {
            prepared.left_out.insert(PROJECT);
        }
    }
    let left_out = prepared.left_out.into_iter().map(String::from);
    Ok(Created {
        id,
        key: issue.named.key(),
        left_out: left_out.chain(prepared.unknown).collect(),
        has_estimate: false,
    })
}

async fn prepare(on: &Reader, repo: &str, story: &NewStory) -> Result<Prepared, Failed> {
    let (owner, name) = names(repo)?;
    let labels = labels(story.fields.get(LABELS));
    let count = labels.len();
    let question = LazyLock::force(&BEFORE).get(count).ok_or_else(|| {
        let why = format!("cruisectl gives an issue at most {MOST_LABELS} labels.");
        Failed::Refused(why)
    })?;
    let mut variables = Map::new();
    variables.insert("owner".into(), json!(owner));
    variables.insert("name".into(), json!(name));
    for (at, label) in labels.iter().enumerate() {
        variables.insert(format!("label{at}"), json!(label));
    }
    let asked = on.ask::<Answer<WithLabels>>(question, variables.into());
    let (answer, missing) = asked.await?.split();
    let missing = missing.as_ref();
    let here = answer.repository;
    here.place.refusal()?;
    if let Some(why) = super::why(missing, "repository.issueTypes") {
        return Err(why);
    }
    let kind = here.place.kind(&story.kind)?.map(String::from);
    let person = person(&story.fields);
    let mut prepared = Prepared {
        variables: Map::new(),
        labels: Vec::new(),
        person: None,
        kind: None,
        left_out: BTreeSet::new(),
        unknown: unknown(&story.fields),
    };
    if here.place.takes_fields() {
        for (at, label) in labels.iter().enumerate() {
            let name = format!("label{at}");
            if let Some(why) = super::refused(missing, &format!("repository.{name}")) {
                return Err(why);
            }
            let id = here
                .labels
                .get(&name)
                .and_then(|label| label["id"].as_str());
            let id = id.ok_or_else(|| no_label(repo, label))?.to_string();
            if !prepared.labels.contains(&id) {
                prepared.labels.push(id);
            }
        }
        prepared.person = person.map(String::from);
        prepared.kind = kind;
    } else {
        let sent = [
            (LABELS, count > 0),
            (ASSIGNEE, person.is_some()),
            (TYPE, kind.is_some()),
        ];
        let lost = sent.into_iter().filter(|(_, is_sent)| *is_sent);
        prepared.left_out.extend(lost.map(|(name, _)| name));
    }
    let all = [
        ("repo", Some(json!(here.id))),
        ("title", Some(json!(story.title))),
        ("body", Some(json!(story.text))),
        ("labels", some_of(&prepared.labels)),
        ("people", some_of(prepared.person.as_slice())),
        ("type", prepared.kind.as_ref().map(|id| json!(id))),
    ];
    let all = all.into_iter();
    let all = all.filter_map(|(name, value)| Some((name.to_string(), value?)));
    prepared.variables = all.collect();
    Ok(prepared)
}

impl Prepared {
    /// GitHub drops what the login may not set, and gives no error for that.
    fn compare(&mut self, issue: &New) {
        let labels = ids(issue.labels.as_ref());
        if !self.labels.iter().all(|id| labels.contains(id)) {
            self.left_out.insert(LABELS);
        }
        let people = ids(issue.assignees.as_ref());
        if !self.person.iter().all(|id| people.contains(id)) {
            self.left_out.insert(ASSIGNEE);
        }
        let kind = issue.issue_type.as_ref().map(|kind| &kind.id);
        if self.kind.is_some() && self.kind.as_ref() != kind {
            self.left_out.insert(TYPE);
        }
    }
}

/// Fields of another repo or of a template that issues don't have.
fn unknown(fields: &BTreeMap<String, Value>) -> Vec<String> {
    let known = [LABELS, ASSIGNEE];
    let unknown = fields.keys().filter(|id| !known.contains(&&***id));
    unknown.cloned().collect()
}

/// The ID of whoever gets the issue.
fn person(fields: &BTreeMap<String, Value>) -> Option<&str> {
    fields.get(ASSIGNEE)?["accountId"].as_str()
}

fn ids(all: Option<&Nodes<Id>>) -> Vec<String> {
    let all = all.into_iter().flat_map(|all| &all.nodes).flatten();
    all.map(|one| one.id.clone()).collect()
}

fn some_of(ids: &[String]) -> Option<Value> {
    (!ids.is_empty()).then(|| json!(ids))
}

fn labels(value: Option<&Value>) -> Vec<&str> {
    let all = value.and_then(Value::as_array).into_iter().flatten();
    let mut labels: Vec<&str> = Vec::new();
    for label in all.filter_map(Value::as_str) {
        if !labels.contains(&label) {
            labels.push(label);
        }
    }
    labels
}

pub(super) fn no_label(repo: &str, label: &str) -> Failed {
    let (repo, label) = (clean(repo), clean(label));
    let why = format!("{repo} has no label {label}. Create it on GitHub, or take it out here.");
    Failed::Refused(why)
}

fn not_sent(failed: Failed) -> PortError {
    of_change(failed.before_change())
}

#[cfg(test)]
mod tests;
