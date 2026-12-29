//! Finds a new issue again after GitHub's answer got lost.

use jiff::Timestamp;
use serde::Deserialize;
use serde_json::json;
use tokio::time::Instant;

use super::{ASSIGNEE, Id, LABELS, NO_TYPE, Named, PROJECT, TYPE, ids, labels, person, unknown};
use crate::domain::{Created, IssueId};
use crate::github::error::Failed;
use crate::github::issues::list::{Nodes, names};
use crate::github::issues::one::LIMIT;
use crate::github::issues::project::{Project, arrival};
use crate::github::issues::reason;
use crate::github::issues::talk::{by_github, text};
use crate::github::prs::PageInfo;
use crate::github::reader::Hands;
use crate::ports::{LostStory, LostStoryFate};

/// Of 100 issues each.
const MOST_PAGES: usize = 20;
const NOT_ALL: &str = "GitHub didn't give all your issues since then, so look there first.";
const NOT_ALL_BESIDES: &str = "There can be more, since GitHub didn't give all your issues.";
/// Nobody looks at more of them.
const MOST_NAMES: usize = 3;

/// One that GitHub hides makes the list useless, so it's only about those of the user.
const SINCE: &str = "query IssuesSince(
  $owner: String!, $name: String!, $me: String!, $after: String
) {
  viewer { login }
  repository(owner: $owner, name: $name) {
    issues(
      first: 100, after: $after, filterBy: {createdBy: $me}
      orderBy: {field: CREATED_AT, direction: DESC}
    ) {
      pageInfo { hasNextPage endCursor }
      nodes {
        id number title body createdAt viewerDidAuthor
        repository { nameWithOwner }
        labels(first: 100) { nodes { name } }
        assignees(first: 100) { nodes { id } }
        issueType { name }
      }
    }
  }
}";

#[derive(Debug, Deserialize)]
struct Since {
    viewer: Viewer,
    repository: WithIssues,
}

#[derive(Debug, Deserialize)]
struct Viewer {
    login: String,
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
    labels: Option<Nodes<Name>>,
    assignees: Option<Nodes<Id>>,
    issue_type: Option<Name>,
}

#[derive(Debug, Deserialize)]
struct Name {
    name: String,
}

/// Looks for the issue among those of the user since the first try. Only an issue that has all
/// that was sent, as far as GitHub took it, is the one. It then gets its place on the Project,
/// which always comes after the answer that got lost.
pub(in crate::github::issues) async fn find(
    hands: &Hands<'_>,
    project: Option<&Project<'_>>,
    lost: &LostStory,
) -> Result<LostStoryFate, Failed> {
    let (owner, name) = names(&lost.project)?;
    let Some(first) = lost.since() else {
        return Ok(LostStoryFate::NotThere);
    };
    let start = Instant::now();
    let on = hands.reader().until(start + LIMIT);
    let mut me = on.me().name.clone();
    let mut same: Vec<Own> = Vec::new();
    let mut alike: Vec<Own> = Vec::new();
    let mut gap: Option<String> = None;
    let mut after: Option<String> = None;
    let mut is_whole = false;
    for _ in 0..MOST_PAGES {
        let variables = json!({"owner": owner, "name": name, "me": me, "after": after});
        let (answer, missing) = on.ask::<Since>(SINCE, variables).await?.split();
        // Whoever has another name since has no issues under the old one.
        if !answer.viewer.login.eq_ignore_ascii_case(&me) {
            me = answer.viewer.login;
            continue;
        }
        // GitHub's clock is only known after an answer.
        let since = by_github(&on, first).await?;
        let page = answer.repository.issues;
        let why = reason(missing.as_ref(), "repository.issues");
        if why.is_some() || page.nodes.iter().any(Option::is_none) {
            gap.get_or_insert(why.unwrap_or_default());
        }
        let mut is_older = false;
        for issue in page.nodes.into_iter().flatten() {
            let known = |all: &[Own]| all.iter().any(|one| one.named.id == issue.named.id);
            if issue.created_at < since {
                is_older = true;
            } else if issue.viewer_did_author && !known(&same) && !known(&alike) {
                match issue.likeness(lost) {
                    Some(Likeness::Same) => same.push(issue),
                    Some(Likeness::Partly) => alike.push(issue),
                    None => {}
                }
            }
        }
        if is_older || !page.page_info.has_next_page {
            is_whole = true;
            break;
        }
        // Without another place to go on, there is more that nobody can read.
        let next = page.page_info.end_cursor;
        let Some(next) = next.filter(|next| Some(next) != after.as_ref()) else {
            break;
        };
        after = Some(next);
    }
    let is_whole = is_whole && gap.is_none();
    let unsure = |why: String| Ok(LostStoryFate::Unsure(why));
    // Otherwise the user would take these for all there are.
    let besides = |why: String| {
        let more = if is_whole { "" } else { NOT_ALL_BESIDES };
        unsure(format!("{why} {more}").trim_end().into())
    };
    match (&same[..], &alike[..]) {
        ([one], _) => {
            let mut left_out = one.lacks(lost);
            if let Some(project) = project
                && !arrival::bring(hands, &on, project, start, &one.id()).await
            {
                left_out.push(PROJECT.into());
            }
            left_out.extend(unknown(&lost.fields));
            let created = Created {
                id: one.id(),
                key: one.named.key(),
                left_out,
                has_estimate: false,
            };
            let mut mark = lost.tries[0].mark;
            for one_try in &lost.tries {
                if by_github(&on, one_try.at).await? <= one.created_at {
                    mark = one_try.mark;
                }
            }
            Ok(LostStoryFate::There(mark, created))
        }
        ([], []) if is_whole => Ok(LostStoryFate::NotThere),
        ([], []) => {
            let why = gap.unwrap_or_default();
            unsure(format!("{NOT_ALL} {why}").trim_end().into())
        }
        ([], [one]) => besides(format!(
            "{} looks like it, but something is different, so look at it on GitHub first.",
            one.named.key()
        )),
        ([], several) => besides(format!(
            "{} look like it, but something is different, so look at them on GitHub first.",
            all_of(several)
        )),
        (several, _) => besides(format!(
            "{} have the same title and text, so look at them on GitHub first.",
            all_of(several)
        )),
    }
}

fn all_of(issues: &[Own]) -> String {
    let names = issues.iter().map(|one| one.named.key().0);
    let mut names: Vec<_> = names.take(MOST_NAMES).collect();
    let last = match issues.len() - names.len() {
        0 => names.pop().unwrap_or_default(),
        more => format!("{more} more"),
    };
    format!("{} and {last}", names.join(", "))
}

/// How much an issue has of what was sent.
enum Likeness {
    Same,
    Partly,
}

impl Own {
    fn id(&self) -> IssueId {
        IssueId(self.named.id.clone())
    }

    /// `None` if it has nothing to do with it. Someone can have changed the title or the text
    /// since, also a workflow right after the creation.
    fn likeness(&self, lost: &LostStory) -> Option<Likeness> {
        let sent = text(&lost.text);
        let has_title = self.title == lost.title;
        let has_text = text(&self.body) == sent;
        if has_title && has_text && self.has_only_ours(lost) {
            Some(Likeness::Same)
        } else {
            let is_alike = has_title || (has_text && !sent.is_empty());
            is_alike.then_some(Likeness::Partly)
        }
    }

    fn has_label(&self, name: &str) -> bool {
        let mut labels = self.label_names();
        labels.any(|label| label.eq_ignore_ascii_case(name))
    }

    fn label_names(&self) -> impl Iterator<Item = &str> {
        let all = self.labels.iter().flat_map(|all| &all.nodes).flatten();
        all.map(|label| &*label.name)
    }

    /// Whether its type and its labels can come from this story. GitHub drops all labels or
    /// none, and a workflow can add some to ours.
    fn has_only_ours(&self, lost: &LostStory) -> bool {
        let is_our_kind = self
            .issue_type
            .as_ref()
            .is_none_or(|kind| kind.name == lost.kind);
        let ours = labels(lost.fields.get(LABELS));
        let has_ours = !ours.is_empty() && ours.iter().all(|label| self.has_label(label));
        is_our_kind && (has_ours || self.label_names().next().is_none())
    }

    /// What GitHub dropped without a word.
    fn lacks(&self, lost: &LostStory) -> Vec<String> {
        let labels = labels(lost.fields.get(LABELS));
        let has_labels = labels.iter().all(|label| self.has_label(label));
        let people = ids(self.assignees.as_ref());
        let has_person = person(&lost.fields).is_none_or(|id| people.iter().any(|one| one == id));
        let has_kind = lost.kind == NO_TYPE || self.issue_type.is_some();
        let all = [
            (ASSIGNEE, has_person),
            (LABELS, has_labels),
            (TYPE, has_kind),
        ];
        let lacks = all.into_iter().filter(|(_, has)| !has);
        lacks.map(|(name, _)| name.to_string()).collect()
    }
}
