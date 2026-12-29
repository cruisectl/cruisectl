//! Creates issues, and finds one again whose answer got lost.
//!
//! GitHub would take the same issue twice, and keeps no mark of ours with it. After a lost
//! answer, only the title, the text and the time can tell whether it is there.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::sync::LazyLock;

use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::time::Instant;
use uuid::Uuid;

use super::list::{Nodes, RepoName, key, names};
use super::one::LIMIT;
use super::project::arrival::{self, OnProject, Target};
use super::project::{Project, to_change};
use super::reason;
use super::talk::{FRESH, READ, SEND, by_github, text};
use crate::clean::clean;
use crate::domain::{
    Choice, Created, FormField, FormKind, IssueId, NewStory, RepoRight, StoryForm,
};
use crate::github::cloud::of_change;
use crate::github::error::{Failed, unreadable};
use crate::github::prs::{About, Answer, PageInfo};
use crate::github::reader::{Hands, Reader};
use crate::ports::{LostStory, PortError};

/// What an issue without a type is called.
const NO_TYPE: &str = "Issue";
const LABELS: &str = "labels";
const ASSIGNEE: &str = "assignee";
/// What stayed behind besides the fields of the form.
const TYPE: &str = "type";
const PROJECT: &str = "project";
/// Nobody finds a name in a longer list, and each hundred costs a request.
const MOST_PEOPLE: usize = 500;
const MOST_LABELS: usize = 20;
/// Of 100 issues each.
const MOST_PAGES: usize = 20;
const NO_ISSUES: &str =
    "Issues are turned off in this repo. Turn them on in its settings on GitHub.";
const ARCHIVED: &str = "This repo is archived, so nobody can create issues in it.";
const NOT_ALL: &str = "GitHub didn't give all issues since then.";

const FORM: &str = "query IssueForm($owner: String!, $name: String!, $after: String) {
  repository(owner: $owner, name: $name) {
    nameWithOwner viewerPermission isArchived hasIssuesEnabled
    issueTypes(first: 100) { nodes { id name isEnabled } }
    assignableUsers(first: 100, after: $after) {
      pageInfo { hasNextPage endCursor }
      nodes { id login }
    }
  }
}";

const SINCE: &str = "query IssuesSince($owner: String!, $name: String!, $after: String) {
  repository(owner: $owner, name: $name) {
    issues(first: 100, after: $after, orderBy: {field: CREATED_AT, direction: DESC}) {
      pageInfo { hasNextPage endCursor }
      nodes {
        id number title body createdAt viewerDidAuthor
        repository { nameWithOwner }
      }
    }
  }
}";

const CREATE: &str = "mutation CreateIssue(
  $repo: ID!, $title: String!, $body: String!
  $labels: [ID!], $people: [ID!], $type: ID, $projects: [ID!]
) {
  made: createIssue(input: {
    repositoryId: $repo, title: $title, body: $body, labelIds: $labels
    assigneeIds: $people, issueTypeId: $type, projectV2Ids: $projects
  }) {
    issue {
      id number
      repository { nameWithOwner }
      labels(first: 100) { nodes { id } }
      assignees(first: 100) { nodes { id } }
      issueType { id }
      projectItems(first: 100) { nodes { id project { id } } }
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
struct WithIssues {
    issues: Page,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    page_info: PageInfo,
    nodes: Vec<Option<Own>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Own {
    #[serde(flatten)]
    named: Named,
    title: String,
    body: String,
    created_at: Timestamp,
    viewer_did_author: bool,
}

#[derive(Debug, Deserialize)]
struct Named {
    id: String,
    number: u64,
    repository: RepoName,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct New {
    #[serde(flatten)]
    named: Named,
    labels: Option<Nodes<Id>>,
    assignees: Option<Nodes<Id>>,
    issue_type: Option<Id>,
    project_items: Option<Nodes<OnProject>>,
}

#[derive(Debug, Deserialize)]
struct Id {
    id: String,
}

impl Place {
    /// Why nobody can create an issue here.
    fn refusal(&self) -> Result<(), Failed> {
        let why = match () {
            () if self.is_archived => ARCHIVED,
            () if !self.has_issues_enabled => NO_ISSUES,
            () => return Ok(()),
        };
        Err(Failed::Refused(why.into()))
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
        assignable_users,
    } = answer.repository;
    place.refusal()?;
    let missing = missing.as_ref();
    if let Some(why) = super::why(missing, "repository.issueTypes") {
        return Err(why);
    }
    let kind = kind.unwrap_or(NO_TYPE);
    place.kind(kind)?;
    let mut fields = Vec::new();
    if place.takes_fields() {
        fields.push(field(LABELS, "Labels", FormKind::Labels));
        if let Some(page) = assignable_users {
            let people = people(&on, (owner, name), page).await?;
            fields.push(field(ASSIGNEE, "Assignee", FormKind::Person(people)));
        }
    }
    let has_estimate = match project {
        Some(project) => match project.target(&on).await {
            Ok(target) => target.has_estimate && !target.is_closed,
            // The board shows the issues of the repos then.
            Err(error) if error.is_closed_to_us() => false,
            Err(error) => return Err(error),
        },
        None => false,
    };
    Ok(StoryForm {
        project: repo.into(),
        kinds: place.kinds(),
        kind: kind.into(),
        fields,
        cannot: Vec::new(),
        text: None,
        has_estimate,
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

/// Everybody who can get an issue of the repo, as far as somebody would look for them.
async fn people(
    on: &Reader,
    (owner, name): (&str, &str),
    mut page: People,
) -> Result<Vec<Choice>, Failed> {
    let mut people: Vec<Choice> = Vec::new();
    loop {
        let named = page.nodes.into_iter().flatten().map(|one| Choice {
            via: one.id,
            label: clean(&one.login),
        });
        people.extend(named);
        let after = page.page_info.end_cursor;
        let after = after.filter(|_| page.page_info.has_next_page);
        let Some(after) = after.filter(|_| people.len() < MOST_PEOPLE) else {
            return Ok(people);
        };
        let variables = json!({"owner": owner, "name": name, "after": after});
        let (next, _) = on.ask::<Answer<WithPeople>>(FORM, variables).await?.split();
        page = next.repository.assignable_users.ok_or_else(unreadable)?;
    }
}

/// What goes to GitHub, and what of the story can't go there.
struct Prepared {
    variables: Map<String, Value>,
    labels: Vec<String>,
    person: Option<String>,
    kind: Option<String>,
    project: Option<String>,
    left_out: BTreeSet<&'static str>,
    /// Fields of another repo or of a template that issues don't have.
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
            Ok(target) => Some(target),
            Err(error) if error.is_closed_to_us() => None,
            Err(error) => return Err(not_sent(error)),
        },
        None => None,
    };
    let prepared = prepare(&on, repo, story, target.as_ref()).await;
    let latest = Instant::now() + FRESH;
    let mut prepared = prepared.map_err(not_sent)?;
    if project.is_some() && prepared.project.is_none() {
        prepared.left_out.insert(PROJECT);
    }
    let variables = Value::Object(prepared.variables.clone());
    let sent = hands.change_until(latest, CREATE, variables).await;
    let (mut made, _) = sent.map_err(|error| of_change(to_change(error)))?.split();
    let issue = made["made"]["issue"].take();
    let issue: New = serde_json::from_value(issue).map_err(|_| of_change(unreadable()))?;
    let id = IssueId(issue.named.id.clone());
    prepared.compare(&issue);
    if let Some(project) = &prepared.project {
        let places = issue.project_items.iter().flat_map(|all| &all.nodes);
        let is_there = places.flatten().any(|place| place.is_on(project));
        // Without this, it could be missing on the board, and nobody would know why.
        if !is_there && let Err(why) = arrival::add(hands, start + SEND, project, &id).await {
            tracing::warn!("a new issue isn't on its Project: {why}");
            prepared.left_out.insert(PROJECT);
        }
    }
    let left_out = prepared.left_out.into_iter().map(String::from);
    Ok(Created {
        id,
        key: key(&issue.named.repository.name_with_owner, issue.named.number),
        left_out: left_out.chain(prepared.unknown).collect(),
        has_estimate: false,
    })
}

async fn prepare(
    on: &Reader,
    repo: &str,
    story: &NewStory,
    target: Option<&Target>,
) -> Result<Prepared, Failed> {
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
    let person = story.fields.get(ASSIGNEE);
    let person = person.and_then(|person| person["accountId"].as_str());
    let mut prepared = Prepared {
        variables: Map::new(),
        labels: Vec::new(),
        person: None,
        kind: None,
        project: target.filter(|it| !it.is_closed).map(|it| it.id.clone()),
        left_out: BTreeSet::new(),
        unknown: Vec::new(),
    };
    let known = [LABELS, ASSIGNEE];
    let unknown = story.fields.keys().filter(|id| !known.contains(&&***id));
    prepared.unknown = unknown.cloned().collect();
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
        ("projects", some_of(prepared.project.as_slice())),
    ];
    let all = all.into_iter();
    let all = all.filter_map(|(name, value)| Some((name.to_string(), value?)));
    prepared.variables = all.collect();
    Ok(prepared)
}

impl Prepared {
    /// GitHub drops what the login may not set, and gives no error for that.
    fn compare(&mut self, issue: &New) {
        let ids = |all: &Option<Nodes<Id>>| -> Vec<String> {
            let all = all.iter().flat_map(|all| &all.nodes).flatten();
            all.map(|one| one.id.clone()).collect()
        };
        let labels = ids(&issue.labels);
        if !self.labels.iter().all(|id| labels.contains(id)) {
            self.left_out.insert(LABELS);
        }
        let people = ids(&issue.assignees);
        if !self.person.iter().all(|id| people.contains(id)) {
            self.left_out.insert(ASSIGNEE);
        }
        let kind = issue.issue_type.as_ref().map(|kind| &kind.id);
        if self.kind.is_some() && self.kind.as_ref() != kind {
            self.left_out.insert(TYPE);
        }
    }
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

fn no_label(repo: &str, label: &str) -> Failed {
    let (repo, label) = (clean(repo), clean(label));
    let why = format!("{repo} has no label {label}. Create it on GitHub, or take it out here.");
    Failed::Refused(why)
}

fn not_sent(failed: Failed) -> PortError {
    of_change(failed.before_change())
}

/// Looks for the issue among those of the user since the first try. Never sends anything.
pub(super) async fn find(on: &Reader, lost: &LostStory) -> Result<Option<(Uuid, Created)>, Failed> {
    let (owner, name) = names(&lost.project)?;
    let Some(mark) = lost.marks.last() else {
        return Ok(None);
    };
    let on = &on.until(Instant::now() + LIMIT);
    let mut found: Vec<Named> = Vec::new();
    let mut since = None;
    let mut gap: Option<String> = None;
    let mut after: Option<String> = None;
    let mut is_whole = false;
    for _ in 0..MOST_PAGES {
        let variables = json!({"owner": owner, "name": name, "after": after});
        let asked = on.ask::<Answer<WithIssues>>(SINCE, variables).await?;
        let (answer, missing) = asked.split();
        // GitHub's clock is only known after an answer.
        let since = match since {
            Some(since) => since,
            None => *since.insert(by_github(on, lost.since).await?),
        };
        let page = answer.repository.issues;
        let why = reason(missing.as_ref(), "repository.issues");
        if why.is_some() || page.nodes.iter().any(Option::is_none) {
            gap.get_or_insert(why.unwrap_or_default());
        }
        let mut is_older = false;
        for issue in page.nodes.into_iter().flatten() {
            if issue.created_at < since {
                is_older = true;
            } else if issue.viewer_did_author
                && issue.title.trim() == lost.title.trim()
                && text(&issue.body) == text(&lost.text)
                && found.iter().all(|other| other.id != issue.named.id)
            {
                found.push(issue.named);
            }
        }
        let next = page.page_info.end_cursor;
        let next = next.filter(|_| page.page_info.has_next_page);
        if is_older || next.is_none() || next == after {
            is_whole = true;
            break;
        }
        after = next;
    }
    let keys = |found: &[Named]| -> Vec<_> {
        let keys = found
            .iter()
            .map(|it| key(&it.repository.name_with_owner, it.number));
        keys.collect()
    };
    let all = keys(&found);
    match &all[..] {
        [one] => {
            let created = Created {
                id: IssueId(found[0].id.clone()),
                key: one.clone(),
                left_out: Vec::new(),
                has_estimate: false,
            };
            Ok(Some((*mark, created)))
        }
        [] if is_whole && gap.is_none() => Ok(None),
        [] => {
            let why = gap.unwrap_or_default();
            Err(Failed::Refused(
                format!("{NOT_ALL} {why}").trim_end().into(),
            ))
        }
        [one, .., other] => Err(Failed::Refused(format!(
            "{one} and {other} both have this title and this text. Look at them on GitHub, then \
             throw this draft away."
        ))),
    }
}

#[cfg(test)]
mod tests;
