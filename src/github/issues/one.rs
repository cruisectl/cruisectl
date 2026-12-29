//! One issue as a whole, for somebody who opened it.

use std::time::Duration;

use jiff::Timestamp;
use serde::Deserialize;
use serde_json::json;
use tokio::time::Instant;

use super::list::Named;
use super::reason;
use super::status::{self, Planning, Preview, Without, with_and_without_preview};
use crate::adf;
use crate::clean::clean;
use crate::domain::{
    AuthorStanding, Block, Closed, IssueAuthor, Linked, Person, RepoRight, RichComment,
    StoryDetails, StoryKey, criteria, is_cut,
};
use crate::github::answer::Missing;
use crate::github::error::{Failed, unreadable};
use crate::github::prs::{About, Account, Answer, denied, person, person_or_bot};
use crate::github::reader::Reader;
use crate::http::aside::aside;

const PER_PAGE: usize = 100;
const MOST_COMMENTS: usize = 1000;
/// In bytes, as the UI gets them. More would not fit into one message.
const ROOM: usize = 8 * 1024 * 1024;
/// For all pages. The engine waits for 20 seconds, and after that nothing would be left.
pub(super) const LIMIT: Duration = Duration::from_secs(17);
pub(super) const NO_KEY: &str = "GitHub can't have an issue with this key, so nothing was asked.";
pub(super) const NO_TIME: &str = "GitHub has no place for logged time.";
const LOCKED: &str = "This issue is locked, so only those who may write to the repo can comment.";
const ARCHIVED: &str = "This repo is archived, so nobody can comment.";
const LACKS_SOME: &str = "GitHub didn't give everything about this issue, such as all sub-issues \
                          and links. Open it on GitHub to see the rest.";
const LACKS_COMMENTS: &str = "GitHub didn't give all comments, or not all about them.";
const STOPPING: &str = "cruisectl is stopping.";

/// Another issue in a list of this one.
macro_rules! other {
    ($status:expr) => {
        concat!(
            "{
        number title state stateReason
        repository { nameWithOwner }
        ",
            $status,
            "
      }"
        )
    };
}

/// The comments come from the newest on. Everything else is only on the first page.
macro_rules! whole_issue {
    ($_:expr, $of_issue:expr) => {
        concat!(
            "query WholeIssue(
  $owner: String!, $name: String!, $number: Int!, $first: Int!, $before: String
  $isFirst: Boolean!
) {
  repository(owner: $owner, name: $name) {
    viewerPermission
    isArchived
    issue(number: $number) {
      ...Whole @include(if: $isFirst)
      comments(last: $first, before: $before) {
        totalCount
        pageInfo { hasPreviousPage startCursor }
        nodes {
          fullDatabaseId createdAt body isMinimized minimizedReason
          author { ...Who }
        }
      }
    }
  }
}
fragment Whole on Issue {
  number url title body updatedAt locked
  viewerDidAuthor authorAssociation
  author { ...Who }
  lastEditedAt
  userContentEdits(first: 100) { pageInfo { hasNextPage } nodes { by: editor { ...Who } } }
  timelineItems(first: 100, itemTypes: [RENAMED_TITLE_EVENT]) {
    pageInfo { hasNextPage }
    nodes { ...on RenamedTitleEvent { by: actor { ...Who } } }
  }
  repository { nameWithOwner }
  subIssues(first: 100) { totalCount nodes ",
            $crate::github::issues::one::other!($of_issue),
            " }
  blockedBy(first: 50) { totalCount nodes ",
            $crate::github::issues::one::other!($of_issue),
            " }
  blocking(first: 50) { totalCount nodes ",
            $crate::github::issues::one::other!($of_issue),
            " }
  relatesTo(first: 50) { totalCount nodes ",
            $crate::github::issues::one::other!($of_issue),
            " }
  duplicateOf ",
            $crate::github::issues::one::other!($of_issue),
            "
}
fragment Who on Actor {
  __typename login ...on User { databaseId } ...on Bot { databaseId }
  ...on Mannequin { databaseId }
}"
        )
    };
}
use other;

const WHOLE_ISSUE: [&str; 2] = with_and_without_preview!(whole_issue);

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WithPage {
    #[serde(flatten)]
    about: About,
    is_archived: bool,
    issue: Option<Page>,
}

#[derive(Debug, Deserialize)]
struct Page {
    comments: Option<Comments>,
    /// Only on the first page.
    #[serde(flatten)]
    whole: Option<Whole>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Whole {
    #[serde(flatten)]
    named: Named,
    url: String,
    title: String,
    body: String,
    updated_at: Timestamp,
    locked: bool,
    viewer_did_author: bool,
    author_association: String,
    author: Option<Account>,
    /// Only for the text, not for the title.
    last_edited_at: Option<Timestamp>,
    user_content_edits: Option<Changes>,
    timeline_items: Option<Changes>,
    sub_issues: Option<Others>,
    blocked_by: Option<Others>,
    blocking: Option<Others>,
    relates_to: Option<Others>,
    duplicate_of: Option<Other>,
}

/// Who changed the text or the title, one entry each time.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Changes {
    page_info: More,
    nodes: Vec<Option<Change>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct More {
    has_next_page: bool,
}

#[derive(Debug, Deserialize)]
struct Change {
    by: Option<Account>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Others {
    total_count: usize,
    nodes: Vec<Option<Other>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Other {
    #[serde(flatten)]
    named: Named,
    title: String,
    state: String,
    state_reason: Option<String>,
    status: Option<Planning>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Comments {
    total_count: u64,
    page_info: Before,
    nodes: Vec<Option<Comment>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Before {
    has_previous_page: bool,
    start_cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Comment {
    full_database_id: Option<String>,
    created_at: Timestamp,
    body: String,
    is_minimized: bool,
    minimized_reason: Option<String>,
    author: Option<Account>,
}

/// If the issue still has `known` comments, only the newest ones are read. What goes
/// wrong with the older ones doesn't hide the issue itself.
pub(super) async fn read(
    on: &Reader,
    preview: &Preview,
    key: &StoryKey,
    known: Option<u64>,
) -> Result<StoryDetails, Failed> {
    let (owner, name, number) = parts(key).ok_or_else(|| Failed::Refused(NO_KEY.into()))?;
    let on = on.until(Instant::now() + LIMIT);
    let mut thread = Thread::default();
    let mut whole = None;
    let mut before: Option<String> = None;
    loop {
        let variables = json!({
            "owner": owner,
            "name": name,
            "number": number,
            "first": PER_PAGE,
            "before": before,
            "isFirst": whole.is_none(),
        });
        let asked = preview.ask::<Answer<WithPage>>(&on, WHOLE_ISSUE, variables);
        let page = match asked.await {
            Ok(found) => page_of(found.split()),
            Err(error) => Err(error),
        };
        let mut page = match page {
            Ok(page) => page,
            Err(error) if whole.is_none() => return Err(error),
            Err(error) => {
                thread.problem = Some(error.to_string());
                break;
            }
        };
        if whole.is_none() {
            whole = Some(page.first.take().ok_or_else(unreadable)?);
        }
        if let Some(why) = page.lacks_comments {
            thread.lacks(&why);
        }
        let Some(comments) = page.comments else {
            thread.lacks("");
            break;
        };
        let cursor = comments.page_info.start_cursor.clone();
        let cursor = cursor.filter(|_| comments.page_info.has_previous_page);
        thread.add(comments).await?;
        let is_known = thread.total == known;
        if is_known || thread.is_full() || cursor.is_none() || cursor == before {
            break;
        }
        before = cursor;
    }
    let whole = whole.ok_or_else(unreadable)?;
    let size = whole.issue.body.len();
    let details = move || details_of(whole);
    let details = aside(size, details).await.ok_or_else(stopping)?;
    Ok(thread.with(details))
}

/// The owner, the repo and the number of a key such as `shop/pay#12`.
pub(super) fn parts(key: &StoryKey) -> Option<(&str, &str, u32)> {
    let (repo, number) = key.issue()?;
    let (owner, name) = repo.split_once('/')?;
    Some((owner, name, number))
}

fn stopping() -> Failed {
    Failed::NoAnswer(STOPPING.into())
}

/// What a page of the comments brings.
struct Found {
    /// Only on the first page.
    first: Option<First>,
    comments: Option<Comments>,
    /// Why some comments can be missing, or something about them.
    lacks_comments: Option<String>,
}

/// Everything but the comments.
struct First {
    issue: Whole,
    right: RepoRight,
    is_archived: bool,
    /// Whether GitHub gave all that we asked for.
    has_all: bool,
}

fn page_of((answer, missing): (Answer<WithPage>, Option<Missing>)) -> Result<Found, Failed> {
    const ISSUE: &str = "repository.issue";
    const COMMENTS: &str = "repository.issue.comments";
    let missing = missing.as_ref();
    let repo = answer.repository;
    let Some(page) = repo.issue else {
        let why = denied(missing, ISSUE).into_iter().next();
        return Err(why.map_or_else(unreadable, |denied| denied.why.clone()));
    };
    let has_all = match missing {
        None => true,
        Some(Missing::Items) => false,
        Some(Missing::Denied { parts, and_items }) => {
            !and_items && parts.len() == denied(missing, COMMENTS).len()
        }
    };
    Ok(Found {
        first: page.whole.map(|issue| First {
            issue,
            right: repo.about.right(),
            is_archived: repo.is_archived,
            has_all,
        }),
        comments: page.comments,
        lacks_comments: reason(missing, COMMENTS),
    })
}

/// Only somebody of whom GitHub says so belongs to the repo. If it `has_all`, GitHub gave all
/// that we asked for, and somebody who is missing is gone.
fn author_of(issue: &Whole, has_all: bool) -> IssueAuthor {
    let account = issue.author.as_ref();
    let standing = match account {
        _ if issue.viewer_did_author => AuthorStanding::You,
        None if has_all => AuthorStanding::Gone,
        None => AuthorStanding::Unclear,
        Some(account) if account.is_bot() => AuthorStanding::App,
        Some(account) if account.is_placeholder() => AuthorStanding::Outside,
        Some(account) if !account.is_user() => AuthorStanding::Unclear,
        Some(_) => match &*issue.author_association {
            "OWNER" | "MEMBER" | "COLLABORATOR" => AuthorStanding::OfRepo,
            "CONTRIBUTOR" | "FIRST_TIME_CONTRIBUTOR" | "FIRST_TIMER" | "MANNEQUIN" | "NONE" => {
                AuthorStanding::Outside
            }
            _ => AuthorStanding::Unclear,
        },
    };
    IssueAuthor {
        person: account.map(|account| person(Some(account))),
        standing,
        changed_by: changed_by(issue, has_all),
    }
}

/// See [`IssueAuthor::changed_by`]. GitHub doesn't say what the others are to the repo: an app,
/// or somebody who could edit the issue before it was moved here, can be nobody of it.
fn changed_by(issue: &Whole, has_all: bool) -> Option<Vec<Person>> {
    let of_text = issue.user_content_edits.as_ref();
    let is_edited = issue.last_edited_at.is_some();
    let is_told = match of_text {
        Some(edits) => !(is_edited && edits.nodes.is_empty()),
        // GitHub can have refused the time too, which looks the same as none.
        None => !is_edited && has_all,
    };
    if !is_told {
        return None;
    }
    let author = issue.author.as_ref();
    let mut others: Vec<Person> = Vec::new();
    for changes in of_text.into_iter().chain([issue.timeline_items.as_ref()?]) {
        if changes.page_info.has_next_page {
            return None;
        }
        for change in &changes.nodes {
            let by = change.as_ref()?.by.as_ref();
            if by.is_none() && !has_all {
                return None;
            }
            let is_author = match (by, author) {
                (Some(by), Some(author)) => by.is_surely(author),
                // Nobody can tell two accounts apart that are gone. The first entry is the text
                // as the author wrote it.
                (None, None) => true,
                _ => false,
            };
            let who = person_or_bot(by);
            if !is_author && !others.contains(&who) {
                others.push(who);
            }
        }
    }
    Some(others)
}

fn details_of(first: First) -> StoryDetails {
    let First {
        issue: whole,
        right,
        is_archived,
        mut has_all,
    } = first;
    let author = author_of(&whole, has_all);
    let mut linked = |others: Option<Others>, relation: &str| -> Vec<Linked> {
        let Some(others) = others else {
            return Vec::new();
        };
        let nodes: Vec<_> = others.nodes.into_iter().flatten().collect();
        has_all &= nodes.len() == others.total_count;
        nodes.into_iter().map(|it| it.linked(relation)).collect()
    };
    let subtasks = linked(whole.sub_issues, "");
    let links = [
        (whole.blocked_by, "is blocked by"),
        (whole.blocking, "blocks"),
        (whole.relates_to, "relates to"),
    ];
    let mut links: Vec<_> = links
        .into_iter()
        .flat_map(|(others, relation)| linked(others, relation))
        .collect();
    links.extend(whole.duplicate_of.map(|it| it.linked("duplicates")));
    let mut description = blocks(&whole.body);
    let criteria = criteria(&description);
    if !has_all {
        // What is too long to read has to end with the words for that.
        let end = description.len() - usize::from(is_cut(&description));
        description.insert(end, Block::Label(LACKS_SOME.into()));
    }
    let comments = no_comments(right, is_archived, whole.locked);
    StoryDetails {
        key: whole.named.key(),
        title: clean(&whole.title),
        author: Some(author),
        description,
        criteria,
        comments: Vec::new(),
        older_comments: 0,
        comment_total: 0,
        comments_problem: None,
        subtasks,
        links,
        attachments: Vec::new(),
        url: clean(&whole.url),
        closed: Closed {
            comments: comments.map(Into::into),
            time: Some(NO_TIME.into()),
        },
        updated: Some(whole.updated_at),
    }
}

/// Why nobody can comment, or not this user.
pub(super) fn no_comments(
    right: RepoRight,
    is_archived: bool,
    is_locked: bool,
) -> Option<&'static str> {
    if is_archived {
        return Some(ARCHIVED);
    }
    // GitHub refuses it for everybody else, and a right that nobody told may be there.
    let is_reader = matches!(right, RepoRight::Read | RepoRight::Triage);
    (is_locked && is_reader).then_some(LOCKED)
}

/// The text as the screen draws it. What Markdown hides, such as a comment in HTML or the
/// title of a link, is shown: an agent could read it too.
pub(super) fn blocks(markdown: &str) -> Vec<Block> {
    adf::read(&adf::from_github(markdown))
}

impl Other {
    fn linked(self, relation: &str) -> Linked {
        let (own, reason) = (self.status.as_ref(), self.state_reason.as_deref());
        Linked {
            relation: relation.into(),
            key: self.named.key(),
            title: clean(&self.title),
            status: status::of(own, Without::Preview, &self.state, reason).name,
        }
    }
}

impl Comment {
    fn shown(self) -> RichComment {
        let mut text = blocks(&self.body);
        if self.is_minimized {
            let why = self.minimized_reason.as_deref().map(clean);
            let why = why.filter(|why| !why.is_empty());
            let why = why.map_or(String::new(), |why| format!(" as {why}"));
            text.insert(0, Block::Label(format!("Hidden on GitHub{why}:")));
        }
        RichComment {
            id: self
                .full_database_id
                .as_deref()
                .map(clean)
                .unwrap_or_default(),
            author: person(self.author.as_ref()),
            at: self.created_at,
            text,
            audience: None,
        }
    }
}

#[derive(Default)]
struct Thread {
    /// Newest first.
    comments: Vec<RichComment>,
    /// How many GitHub told, also those that it didn't give.
    count: usize,
    /// The bytes of all comments.
    size: usize,
    has_no_room: bool,
    /// As on the first page.
    total: Option<u64>,
    problem: Option<String>,
}

impl Thread {
    async fn add(&mut self, page: Comments) -> Result<(), Failed> {
        self.total.get_or_insert(page.total_count);
        self.count += page.nodes.len();
        if page.nodes.iter().any(Option::is_none) {
            self.lacks("");
        }
        let nodes: Vec<_> = page.nodes.into_iter().flatten().collect();
        let size = nodes.iter().map(|comment| comment.body.len()).sum();
        let shown = move || -> Vec<_> {
            let shown = nodes.into_iter().rev().map(Comment::shown);
            let size = |it: &RichComment| serde_json::to_vec(it).map_or(ROOM, |json| json.len());
            shown.map(|comment| (size(&comment), comment)).collect()
        };
        for (size, comment) in aside(size, shown).await.ok_or_else(stopping)? {
            self.has_no_room |= self.size + size > ROOM;
            if self.has_no_room {
                break;
            }
            self.size += size;
            self.comments.push(comment);
        }
        Ok(())
    }

    /// The first reason counts, as the others are the same most of the time.
    fn lacks(&mut self, why: &str) {
        let text = format!("{LACKS_COMMENTS} {why}");
        self.problem.get_or_insert(text.trim_end().into());
    }

    fn is_full(&self) -> bool {
        self.has_no_room || self.count >= MOST_COMMENTS
    }

    fn with(mut self, details: StoryDetails) -> StoryDetails {
        self.comments.reverse();
        let total = self.total.unwrap_or_default();
        let read = u64::try_from(self.comments.len()).unwrap_or(u64::MAX);
        StoryDetails {
            older_comments: total.saturating_sub(read),
            comment_total: total,
            comments: self.comments,
            comments_problem: self.problem,
            ..details
        }
    }
}

#[cfg(test)]
mod tests;
