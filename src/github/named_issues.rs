//! The issues that a pull request names, and those that it closes.
//!
//! GitHub counts a word such as "Fixes" only if the pull request goes into the default
//! branch, and issues can be linked by hand. So it is asked what gets closed, and the rest
//! is only what the texts say.

use std::collections::HashSet;

use serde::Deserialize;

use self::shown::{shown, without_code};
use super::prs::Part;
use crate::clean::clean;
use crate::domain::{Link, PrIssues, StoryKey, issues_in_branch, leading_number};

mod shown;
#[cfg(test)]
mod tests;

/// No text names more issues than this, unless it is made to be a burden.
const MOST_NAMED: usize = 100;
/// What comes between a repo and the number of an issue there, in small letters.
const PAGE: &str = "/issues/";
/// Another way to write the `#` before a number.
const WORD: &str = "gh-";

/// Needs the variable `$closes`. By hand, ten can be linked.
macro_rules! closes {
    () => {
        "closingIssuesReferences(first: 20) @include(if: $closes) {
    totalCount
    nodes { number repository { nameWithOwner } }
  }"
    };
}
pub(super) use closes;

/// Where GitHub names the part of an answer that it refused. Whoever may read a pull
/// request may still lack the right to see issues, and that says nothing about the rest.
pub(super) const CLOSES: &str = ".closingIssuesReferences";

#[derive(Debug, Deserialize)]
pub(super) struct ClosedIssue {
    number: u64,
    repository: RepoOfIssue,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RepoOfIssue {
    name_with_owner: String,
}

/// The texts of a pull request.
pub(super) struct PrTexts<'a> {
    /// Where it is, with its owner. A number alone means an issue there.
    pub repo: &'a str,
    /// Its address. Another host has other issues.
    pub page: &'a str,
    /// Without the owner of a fork.
    pub branch: &'a str,
    pub title: &'a str,
    pub body: &'a str,
}

/// All of them, in the order in which they count. `closed` is `None` if GitHub didn't tell.
///
/// The number at the start of a branch comes before the title, although it is only a guess.
/// So if they mean different issues, neither is sure.
pub(super) fn issues(texts: &PrTexts, closed: Option<&Part<ClosedIssue>>) -> PrIssues {
    let with = |link| move |key| (key, link);
    let host = texts.page.split('/').nth(2).unwrap_or_default();
    let title = in_text(&without_code(texts.title), texts.repo, host);
    let body = in_text(&shown(texts.body), texts.repo, host);
    let branch = issues_in_branch(texts.branch, texts.repo);
    let branch = branch.into_iter().map(|(key, link)| {
        let is_in_title = link == Link::Number && title.iter().any(|other| is_same(other, &key));
        (key, if is_in_title { Link::Title } else { link })
    });
    let branch: Vec<_> = branch.collect();
    let texts = branch
        .into_iter()
        .chain(title.into_iter().map(with(Link::Title)))
        .chain(body.into_iter().map(with(Link::Guess)));
    let mut others: Vec<(StoryKey, Link)> = Vec::new();
    for (key, link) in texts {
        if !has(&others, &key) {
            others.push((key, link));
        }
    }
    let nodes = closed
        .into_iter()
        .flat_map(|part| part.nodes.iter().flatten());
    let closes = nodes.map(|issue| {
        let repo = clean(&issue.repository.name_with_owner);
        StoryKey(format!("{repo}#{}", issue.number))
    });
    // Of several, the one that it names first is what it is about.
    let mut closes: Vec<StoryKey> = closes.collect();
    let place = |key: &StoryKey| others.iter().position(|(other, _)| is_same(other, key));
    closes.sort_by_key(|key| place(key).unwrap_or(usize::MAX));
    let mut named: Vec<_> = closes.into_iter().map(with(Link::Closes)).collect();
    others.retain(|(key, _)| !has(&named, key));
    named.extend(others);
    named.truncate(MOST_NAMED);
    PrIssues {
        named,
        knows_closed: closed.is_some_and(Part::is_whole),
    }
}

/// Every issue that a text of this repo can mean, also as code. For those who decide who may
/// read it: rather one too many than one too few.
pub fn every_issue_in(text: &str, repo: &str) -> Vec<StoryKey> {
    all_in_text(text, repo, repo_at_end)
}

fn has(named: &[(StoryKey, Link)], key: &StoryKey) -> bool {
    named.iter().any(|(known, _)| is_same(known, key))
}

/// GitHub doesn't tell repos apart by capital letters.
fn is_same(one: &StoryKey, other: &StoryKey) -> bool {
    one.0.eq_ignore_ascii_case(&other.0)
}

/// The first issues that a text names, in its order.
fn in_text(text: &str, repo: &str, host: &str) -> Vec<StoryKey> {
    let mut keys = all_in_text(text, repo, |address| repo_of_page(address, host));
    keys.truncate(MOST_NAMED);
    keys
}

/// `repo_of` says which repo it is whose page of an issue has an address with this start.
fn all_in_text<'a>(
    text: &'a str,
    repo: &'a str,
    repo_of: impl Fn(&'a str) -> Option<&'a str>,
) -> Vec<StoryKey> {
    let signs = text.match_indices('#').filter_map(|(at, _)| {
        let repo = repo_before(&text[..at], repo)?;
        Some((at, repo, &text[at + 1..]))
    });
    let small = text.to_ascii_lowercase();
    let words = small.match_indices(WORD).filter_map(|(at, _)| {
        let is_whole = !text[..at].ends_with(|c: char| c.is_alphanumeric() || "-_/".contains(c));
        is_whole.then(|| (at, repo, &text[at + WORD.len()..]))
    });
    let addresses = small.match_indices(PAGE).filter_map(|(at, _)| {
        let repo = repo_of(&text[..at])?;
        Some((at, repo, &text[at + PAGE.len()..]))
    });
    let mut found: Vec<_> = signs.chain(words).chain(addresses).collect();
    found.sort_by_key(|(at, ..)| *at);
    let mut seen = HashSet::new();
    let keys = found.into_iter().filter_map(|(_, repo, after)| {
        let (number, after) = leading_number(after)?;
        let mut after = after.chars();
        // As in `#1.2`, but not at the end of a sentence.
        let is_version =
            after.next() == Some('.') && after.next().is_some_and(|c| c.is_ascii_digit());
        if is_version {
            return None;
        }
        let key = StoryKey(format!("{repo}#{number}"));
        let is_new = key.issue().is_some() && seen.insert(key.0.to_ascii_lowercase());
        is_new.then_some(key)
    });
    keys.collect()
}

/// The repo whose issue is meant by a `#` after this text: the one that is written there, or
/// else `own`. `None` if the `#` belongs to something else.
fn repo_before<'a>(before: &'a str, own: &'a str) -> Option<&'a str> {
    let is_part = |c: char| c.is_ascii_alphanumeric() || "-_./".contains(c);
    let start = before.trim_end_matches(is_part);
    let name = &before[start.len()..];
    if start.ends_with(|c: char| c.is_alphanumeric() || (name.is_empty() && "#&".contains(c))) {
        return None;
    }
    // An issue checks later whether it can be a repo.
    Some(if name.is_empty() { own } else { name })
}

/// The repo at the end of an address on any host, also without the start of the address.
fn repo_at_end(address: &str) -> Option<&str> {
    let (rest, name) = address.rsplit_once('/')?;
    let is_part = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c);
    let owner = rest.trim_end_matches(is_part).len();
    // An issue checks later whether it can be a repo.
    (owner < rest.len() && !name.is_empty()).then(|| &address[owner..])
}

/// The repo in the address of a page on this host that ends with it.
fn repo_of_page<'a>(address: &'a str, host: &str) -> Option<&'a str> {
    let (rest, name) = address.rsplit_once('/')?;
    let (rest, owner) = rest.rsplit_once('/')?;
    let (scheme, its_host) = rest.rsplit_once('/')?;
    let its_host = its_host.to_ascii_lowercase();
    let is_here = its_host.strip_prefix("www.").unwrap_or(&its_host) == host;
    let start = address.len() - owner.len() - name.len() - 1;
    (scheme.ends_with(":/") && is_here).then(|| &address[start..])
}
