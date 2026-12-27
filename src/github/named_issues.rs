//! The issues that a pull request names, and those that it closes.
//!
//! GitHub counts a word such as "Fixes" only if the pull request goes into the default
//! branch, and issues can be linked by hand. So it is asked what gets closed, and the rest
//! is only what the texts say.

use std::collections::HashSet;

use serde::Deserialize;

use super::prs::{Part, without_comments};
use crate::clean::clean;
use crate::domain::{Link, PrIssues, StoryKey, issues_in_branch, leading_number};

#[cfg(test)]
mod tests;

/// No text names more issues than this, unless it is made to be a burden.
const MOST_NAMED: usize = 100;
/// GitHub's own hosts, where an address of an issue has this form.
const HOSTS: [&str; 2] = ["github.com", "www.github.com"];
const HOSTS_OF_COMPANIES: &str = ".ghe.com";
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
pub(super) struct Closed {
    number: u64,
    repository: RepoName,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RepoName {
    name_with_owner: String,
}

/// The texts of a pull request.
pub(super) struct Texts<'a> {
    /// Where it is, with its owner. A number alone means an issue there.
    pub repo: &'a str,
    /// Without the owner of a fork.
    pub branch: &'a str,
    pub title: &'a str,
    pub body: &'a str,
}

/// All of them, the surest ones first. `closed` is `None` if GitHub didn't tell.
pub(super) fn issues(texts: &Texts, closed: Option<&Part<Closed>>) -> PrIssues {
    let with = |link| move |key| (key, link);
    let branch = issues_in_branch(texts.branch, texts.repo);
    let (guess, sure): (Vec<_>, Vec<_>) = branch
        .into_iter()
        .partition(|(_, link)| *link == Link::Number);
    // What GitHub doesn't show there is mostly an example from a template.
    let body = in_text(&without_comments(texts.body), texts.repo);
    let title = in_text(texts.title, texts.repo);
    let texts = sure
        .into_iter()
        .chain(title.into_iter().map(with(Link::Title)))
        .chain(guess)
        .chain(body.into_iter().map(with(Link::Guess)));
    let mut others: Vec<(StoryKey, Link)> = Vec::new();
    for (key, link) in texts {
        if others.len() < MOST_NAMED && !has(&others, &key) {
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

fn has(named: &[(StoryKey, Link)], key: &StoryKey) -> bool {
    named.iter().any(|(known, _)| is_same(known, key))
}

/// GitHub doesn't tell repos apart by capital letters.
fn is_same(one: &StoryKey, other: &StoryKey) -> bool {
    one.0.eq_ignore_ascii_case(&other.0)
}

/// The issues that a text names, in its order.
fn in_text(text: &str, repo: &str) -> Vec<StoryKey> {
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
        let repo = repo_of_page(&text[..at])?;
        Some((at, repo, &text[at + PAGE.len()..]))
    });
    let mut found: Vec<_> = signs.chain(words).chain(addresses).collect();
    found.sort_by_key(|(at, ..)| *at);
    let mut seen = HashSet::new();
    let keys = found.into_iter().filter_map(|(_, repo, after)| {
        let (number, _) = leading_number(after)?;
        let key = StoryKey(format!("{repo}#{number}"));
        let is_new = key.issue().is_some() && seen.insert(key.0.to_ascii_lowercase());
        is_new.then_some(key)
    });
    keys.take(MOST_NAMED).collect()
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

/// The repo in the address of a page on GitHub that ends with it.
fn repo_of_page(address: &str) -> Option<&str> {
    let (rest, name) = address.rsplit_once('/')?;
    let (rest, owner) = rest.rsplit_once('/')?;
    let (scheme, host) = rest.rsplit_once('/')?;
    let host = host.to_ascii_lowercase();
    let is_github = HOSTS.contains(&&*host) || host.ends_with(HOSTS_OF_COMPANIES);
    let start = address.len() - owner.len() - name.len() - 1;
    (scheme.ends_with(":/") && is_github).then(|| &address[start..])
}
