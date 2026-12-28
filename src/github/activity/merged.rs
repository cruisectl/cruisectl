//! The pull requests that were merged in some time, whoever did it.

use std::collections::VecDeque;
use std::ops::Range;

use jiff::Timestamp;
use serde::Deserialize;
use serde_json::json;

use super::prs::Basic;
use super::repo::{LEFT_OUT, MOST, Named, PER_PAGE, TIME, TOO_MANY, cursor, refusal};
use super::{Asking, NO_REPOS, ends_all, note};
use crate::domain::PrId;
use crate::domain::report::Missing as Lacks;
use crate::github::answer::{Denied, Missing};
use crate::github::error::Failed;
use crate::github::line::Whose;
use crate::github::named_issues::CLOSES;
use crate::github::one::{Gather, Listing, Next};
use crate::github::reader::Reader;
use crate::github::repos::Watched;
use crate::github::workflows::owner_and_name;
use crate::ports::{MergedPr, MergedPrs};

const MERGED_PRS: &str = concat!(
    "query MergedPrs(
  $owner: String!, $name: String!, $search: String!, $first: Int!, $after: String
  $closes: Boolean!
) {
  repository(owner: $owner, name: $name) { nameWithOwner }
  prs: search(type: ISSUE_ADVANCED, query: $search, first: $first, after: $after) {
    totalCount: issueCount
    pageInfo { hasNextPage endCursor }
    nodes { ...on PullRequest { ...Basic } }
  }
}
",
    super::prs::basic!(),
    crate::github::one::said::who!()
);

#[derive(Debug, Deserialize)]
struct Answer {
    repository: Option<Named>,
    prs: Option<Listing<Basic>>,
}

struct Repo<'a> {
    /// As the settings have it.
    id: &'a str,
    /// The search doesn't find anything under an earlier name.
    name: String,
    prs: Gather<Basic>,
    has_answered: bool,
}

pub(in crate::github) async fn read(
    on: &Reader,
    watched: &Watched,
    time: &Range<Timestamp>,
) -> Result<MergedPrs, Failed> {
    if watched.repos.is_empty() {
        return Err(Failed::NotSent(NO_REPOS.into()));
    }
    let end = Whose::User.end();
    let asking = Asking {
        on: on.for_user().until(end),
        ai_reviewers: &watched.ai_reviewers,
        issues: watched.issues,
        time,
    };
    let mut all = MergedPrs::default();
    let mut stopped: Option<Failed> = None;
    let mut has_answer = false;
    let repos = watched.repos.iter().map(|id| Repo {
        id,
        name: id.clone(),
        prs: Gather::default(),
        has_answered: false,
    });
    // One page of each repo after the other, so that a busy one keeps no other out.
    let mut open: VecDeque<Repo<'_>> = repos.collect();
    while let Some(mut repo) = open.pop_front() {
        let asked = match &stopped {
            Some(why) => Err(why.clone()),
            None => repo.ask(&asking, &mut all).await,
        };
        has_answer |= repo.has_answered;
        match asked {
            Ok(true) => open.push_back(repo),
            Ok(false) => repo.tell(&asking, &mut all),
            Err(why @ Failed::Login(_)) => return Err(why),
            Err(why) => {
                note(&mut all.unread, Lacks::PullRequests, repo.id, &why);
                if ends_all(&why, end) {
                    stopped = Some(why);
                }
                repo.tell(&asking, &mut all);
            }
        }
    }
    match stopped {
        Some(why) if !has_answer => Err(why),
        _ => Ok(all),
    }
}

impl Repo<'_> {
    /// Reads one page. Returns whether there is more to ask for.
    async fn ask(&mut self, asking: &Asking<'_>, all: &mut MergedPrs) -> Result<bool, Failed> {
        let time = asking.time;
        let (owner, name) = owner_and_name(&self.name)?;
        let (start, end) = (time.start.strftime(TIME), time.end.strftime(TIME));
        let search = format!(
            "repo:{} is:pr is:merged merged:{start}..{end} sort:created-desc",
            self.name
        );
        let variables = json!({
            "owner": owner,
            "name": name,
            "search": search,
            "first": PER_PAGE,
            "after": cursor(&self.prs),
            "closes": asking.issues,
        });
        let asked = asking.on.ask::<Answer>(MERGED_PRS, variables).await?;
        let (answer, missing) = asked.split();
        let Some(repo) = answer.repository else {
            return Err(refusal(missing.as_ref()));
        };
        if !repo.name_with_owner.eq_ignore_ascii_case(&self.name) {
            // It is asked once more, under the name of today.
            self.name = repo.name_with_owner;
            return Ok(true);
        }
        self.has_answered = true;
        let place = |why: &Failed, all: &mut MergedPrs| {
            note(&mut all.unread, Lacks::PullRequests, self.id, why);
        };
        match missing {
            None => {}
            Some(Missing::Items) => place(&Failed::Sso { link: None }, all),
            Some(Missing::Denied(denied)) => {
                // Without them, the pull request itself is still there, and it says so.
                let is_issue = |denied: &&Denied| denied.path.contains(CLOSES);
                let denied = denied.iter().filter(|denied| !is_issue(denied));
                denied.for_each(|denied| place(&denied.why, all));
            }
        }
        self.prs.add(answer.prs);
        Ok(self.prs.next() != Next::End && self.prs.items.len() < MOST)
    }

    fn tell(self, asking: &Asking<'_>, all: &mut MergedPrs) {
        let is_explained = all
            .unread
            .iter()
            .any(|x| x.place.as_deref() == Some(self.id));
        if !is_explained && self.prs.next() != Next::End {
            note(&mut all.unread, Lacks::PullRequests, self.id, TOO_MANY);
        } else if !is_explained && self.prs.lacks_some() {
            note(&mut all.unread, Lacks::PullRequests, self.id, LEFT_OUT);
        }
        for pr in self.prs.items {
            let id = PrId {
                repo: self.id.into(),
                number: pr.number,
            };
            // A list can shift while its pages are read.
            if all.prs.iter().all(|known| known.pr.id != id) {
                all.prs.push(MergedPr {
                    pr: pr.active(asking, id, Vec::new()),
                    url: pr.url,
                });
            }
        }
    }
}
