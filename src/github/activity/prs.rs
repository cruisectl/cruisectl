//! What the user did in a pull request.

use jiff::Timestamp;
use serde::Deserialize;

use super::commits::Made;
use super::repo::LEFT_OUT;
use super::{Asking, is_explained, note};
use crate::clean::clean;
use crate::domain::report::{Done, Item, Missing, Place, Unread};
use crate::domain::{PrId, PrIssues, Sha, StoryKey};
use crate::github::mentions::mentions;
use crate::github::named_issues::{ClosedIssue, PrTexts, issues};
use crate::github::prs::{Account, Part, is_ai, is_same, person, verdict};
use crate::ports::{ActivePr, GitHubActivity};

/// More would only be made to be a burden.
const MOST_NAMES: usize = 100;
const TOO_LONG: &str = "There is more in it than cruisectl reads.";

/// Needs the variable `$closes`.
macro_rules! basic {
    () => {
        concat!(
            "fragment Basic on PullRequest {
  number title body url headRefName isCrossRepository headRepositoryOwner { login }
  createdAt mergedAt mergedBy { ...Who } mergeCommit { oid }
  author { ...Who }
  ",
            crate::github::named_issues::closes!(),
            "
}
"
        )
    };
}
pub(super) use basic;

/// GitHub makes a review of its own for each answer about lines. So the reviews of the
/// user have all of their answers, too.
macro_rules! inside {
    () => {
        "fragment Inside on PullRequest {
  commits(last: 100) { totalCount nodes { commit { ...Made } } }
  reviews(last: 50, author: $me) {
    totalCount
    nodes {
      url state body submittedAt author { ...Who }
      comments(first: 50) { totalCount nodes { url replyTo { author { ...Who } } } }
    }
  }
  comments(last: 50) { totalCount nodes { url createdAt author { ...Who } } }
}
"
    };
}
pub(super) use inside;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Basic {
    pub number: u32,
    title: String,
    body: String,
    pub url: String,
    head_ref_name: String,
    is_cross_repository: bool,
    head_repository_owner: Option<Owner>,
    created_at: Timestamp,
    merged_at: Option<Timestamp>,
    pub merged_by: Option<Account>,
    merge_commit: Option<Commit>,
    author: Option<Account>,
    closing_issues_references: Option<Part<ClosedIssue>>,
}

#[derive(Debug, Deserialize)]
struct Commit {
    oid: String,
}

#[derive(Debug, Deserialize)]
struct Owner {
    login: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct MyPr {
    #[serde(flatten)]
    pub basic: Basic,
    commits: Option<Part<InPr>>,
    reviews: Option<Part<Review>>,
    comments: Option<Part<Comment>>,
}

#[derive(Debug, Deserialize)]
struct InPr {
    commit: Made,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Review {
    url: String,
    state: String,
    body: String,
    /// `None` as long as nobody else can see it.
    submitted_at: Option<Timestamp>,
    author: Option<Account>,
    comments: Option<Part<Line>>,
}

/// A comment about lines.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    url: String,
    /// The comment that began the conversation, if it isn't this one.
    reply_to: Option<First>,
}

#[derive(Debug, Deserialize)]
struct First {
    author: Option<Account>,
}

/// A comment below the pull request.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Comment {
    url: String,
    created_at: Timestamp,
    author: Option<Account>,
}

pub(super) fn is_me(account: Option<&Account>, asking: &Asking<'_>) -> bool {
    account.is_some_and(|account| is_same(&person(Some(account)), asking.on.me()))
}

impl Basic {
    /// For the engine, which decides about its story.
    pub fn active(&self, asking: &Asking<'_>, id: PrId, commits: Vec<Sha>) -> ActivePr {
        let mut names: Vec<StoryKey> = Vec::new();
        for mention in mentions(&self.head_ref_name, &self.title, &self.body) {
            if names.len() < MOST_NAMES && !names.contains(&mention.key) {
                names.push(mention.key);
            }
        }
        let owner = self.head_repository_owner.as_ref();
        let owner = owner.map_or("unknown", |owner| &owner.login);
        let branch = &self.head_ref_name;
        let issues = if asking.issues {
            self.issues(&id.repo)
        } else {
            PrIssues::default()
        };
        ActivePr {
            id,
            title: clean(&self.title),
            branch: if self.is_cross_repository {
                format!("{owner}:{branch}")
            } else {
                branch.clone()
            },
            names,
            issues,
            commits,
        }
    }

    fn issues(&self, repo: &str) -> PrIssues {
        let texts = PrTexts {
            repo,
            page: &self.url,
            branch: &self.head_ref_name,
            title: &self.title,
            body: &self.body,
        };
        issues(&texts, self.closing_issues_references.as_ref())
    }

    /// The commit that the merge made. After a rebase it is the last one of many.
    pub fn merge_commit(&self) -> Option<String> {
        self.merge_commit.as_ref().map(|commit| commit.oid.clone())
    }

    fn opening(&self, asking: &Asking<'_>, pr: &PrId) -> Option<Item> {
        let (pr, title) = (pr.clone(), clean(&self.title));
        let done = Done::Opened { pr, title };
        let item = asking.item(Some(self.created_at), done, self.url.clone());
        item.filter(|_| is_me(self.author.as_ref(), asking))
    }

    pub fn merge(&self, asking: &Asking<'_>, pr: &PrId) -> Option<Item> {
        let (pr, title) = (pr.clone(), clean(&self.title));
        let done = Done::Merged { pr, title };
        let item = asking.item(Some(self.merged_at?), done, self.url.clone());
        item.filter(|_| is_me(self.merged_by.as_ref(), asking))
    }
}

impl MyPr {
    /// Whether all of its commits were read, and GitHub knows who wrote them.
    pub fn has_all_commits(&self) -> bool {
        let is_known = |commit: &InPr| commit.commit.user().is_some();
        let is_whole = |commits: &Part<InPr>| {
            commits.is_whole() && commits.nodes.iter().flatten().all(is_known)
        };
        self.commits.as_ref().is_some_and(is_whole)
    }

    /// `of_repo` is what the user knows already about the whole repo.
    pub fn tell(
        &self,
        asking: &Asking<'_>,
        id: PrId,
        of_repo: &[Unread],
        all: &mut GitHubActivity,
        unread: &mut Vec<Unread>,
    ) {
        let place = id.to_string();
        let mut lacks = Lacking {
            place: &place,
            of_repo,
            unread,
        };
        let mut items = Vec::new();
        items.extend(self.basic.opening(asking, &id));
        items.extend(self.basic.merge(asking, &id));
        let commits = self.commits_of_mine(asking, &id, &mut lacks);
        let shas = commits.iter().filter_map(|item| match &item.done {
            Done::Committed { sha, .. } => Some(sha.clone()),
            _ => None,
        });
        let shas = shas.collect();
        items.extend(commits);
        self.add_reviews(asking, &id, &mut lacks, &mut items);
        self.add_answers(asking, &id, &mut lacks, &mut items);
        if !items.is_empty() {
            all.prs.push(self.basic.active(asking, id, shas));
            all.facts.items.extend(items);
        }
    }

    fn commits_of_mine(
        &self,
        asking: &Asking<'_>,
        id: &PrId,
        lacks: &mut Lacking<'_>,
    ) -> Vec<Item> {
        let commits = lacks.whole(self.commits.as_ref(), &[Missing::Commits], |_| true);
        let commits: Vec<&Made> = commits.into_iter().map(|x| &x.commit).collect();
        let is_unknown =
            |made: &&&Made| made.user().is_none() && asking.time.contains(&made.authored_date);
        let unknown = commits.iter().filter(is_unknown).count();
        // Those of others are nothing that the user could do something about.
        if unknown > 0 && is_me(self.basic.author.as_ref(), asking) {
            let why = format!(
                "GitHub doesn't know who wrote {unknown} of its commits. If that was you, add the \
                 email address of your commits to your account on GitHub."
            );
            note(lacks.unread, Missing::Commits, lacks.place, &why);
        }
        let mine = commits
            .into_iter()
            .filter(|made| is_me(made.user(), asking));
        mine.filter_map(|made| made.item(asking, &id.repo))
            .collect()
    }

    fn add_reviews(
        &self,
        asking: &Asking<'_>,
        id: &PrId,
        lacks: &mut Lacking<'_>,
        items: &mut Vec<Item>,
    ) {
        let is_own = is_me(self.basic.author.as_ref(), asking);
        let start = asking.time.start;
        let both = [Missing::Reviews, Missing::Answers];
        let is_new = |oldest: Option<&Review>| {
            let at = oldest.and_then(|review| review.submitted_at);
            at.is_none_or(|at| at >= start)
        };
        let reviews = lacks.whole(self.reviews.as_ref(), &both, is_new);
        for review in reviews {
            let Some(at) = review.submitted_at.filter(|at| asking.time.contains(at)) else {
                continue;
            };
            // The question asks for a name, and that can belong to somebody else by now.
            if !is_me(review.author.as_ref(), asking) {
                continue;
            }
            let lines = lacks.whole(review.comments.as_ref(), &[Missing::Answers], |_| true);
            // The comments that weren't read can be anything.
            let has_more = !review.comments.as_ref().is_some_and(Part::is_whole);
            let says_something = review.state != "COMMENTED"
                || !review.body.trim().is_empty()
                || has_more
                || lines.iter().any(|line| line.reply_to.is_none());
            if says_something && !is_own {
                let done = Done::Reviewed {
                    pr: id.clone(),
                    title: clean(&self.basic.title),
                    verdict: verdict(&review.state),
                };
                items.extend(asking.item(Some(at), done, review.url.clone()));
            }
            // On the work of a colleague, the user can also have begun the conversation.
            let is_answer = |line: &&&Line| {
                let first = line.reply_to.as_ref();
                first.is_some_and(|first| !is_own || !is_me(first.author.as_ref(), asking))
            };
            for line in lines.iter().filter(is_answer) {
                items.extend(answer(asking, id, at, &line.url));
            }
        }
    }

    /// A comment on the work of a colleague is an answer to them. On the user's own, somebody
    /// has to have said something before. What bots write there is no question.
    fn add_answers(
        &self,
        asking: &Asking<'_>,
        id: &PrId,
        lacks: &mut Lacking<'_>,
        items: &mut Vec<Item>,
    ) {
        let start = asking.time.start;
        let is_new = |oldest: Option<&Comment>| oldest.is_none_or(|x| x.created_at >= start);
        let answers = [Missing::Answers];
        let comments = lacks.whole(self.comments.as_ref(), &answers, is_new);
        let is_somebody = |account: Option<&Account>| {
            let is_bot = account.is_some_and(|account| is_ai(account, asking.ai_reviewers));
            !is_bot && !is_me(account, asking)
        };
        let mut has_other = is_somebody(self.basic.author.as_ref());
        for comment in comments {
            if !is_me(comment.author.as_ref(), asking) {
                has_other |= is_somebody(comment.author.as_ref());
            } else if has_other {
                items.extend(answer(asking, id, comment.created_at, &comment.url));
            } else if asking.time.contains(&comment.created_at) {
                // Whom it answers may be among those that weren't read.
                lacks.whole(self.comments.as_ref(), &answers, |_| true);
            }
        }
    }
}

fn answer(asking: &Asking<'_>, id: &PrId, at: Timestamp, link: &str) -> Option<Item> {
    let done = Done::Answered(Place::Pr(id.clone()));
    asking.item(Some(at), done, link.into())
}

/// Tells what a pull request lacks.
struct Lacking<'a> {
    place: &'a str,
    of_repo: &'a [Unread],
    unread: &'a mut Vec<Unread>,
}

impl Lacking<'_> {
    /// What is there of a list. If that isn't all, `matters` gets the first one and says
    /// whether the user has to know.
    fn whole<'a, T>(
        &mut self,
        list: Option<&'a Part<T>>,
        kinds: &[Missing],
        matters: impl Fn(Option<&T>) -> bool,
    ) -> Vec<&'a T> {
        let nodes = list.into_iter().flat_map(|list| list.nodes.iter());
        let items: Vec<&T> = nodes.flatten().collect();
        let why = match list {
            Some(list) if list.is_whole() || !matters(items.first().copied()) => None,
            Some(_) => Some(TOO_LONG),
            None => Some(LEFT_OUT),
        };
        for (kind, why) in kinds.iter().filter_map(|kind| Some((kind, why?))) {
            if list.is_none() && is_explained(*kind, self.of_repo) {
                continue;
            }
            note(self.unread, *kind, self.place, why);
        }
        items
    }
}
