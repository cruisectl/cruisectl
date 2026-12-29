//! Every story that a text can mean, for those who decide who may read it.
//!
//! Links between pull requests and stories need to be right, and a text there has to say
//! what it means as GitHub and Jira read it. Here it is the other way round: rather one too
//! many than one too few.

use std::collections::HashSet;

use crate::clean::{HYPHENS, clean};
use crate::domain::{StoryKey, leading_number};

#[cfg(test)]
mod tests;

/// What stands between a repo and a number, in small letters. GitHub leads from the address of
/// a pull request to the issue with this number.
const MARKS: [&str; 4] = ["#", GH, "/issues/", "/pull/"];
const GH: &str = "gh-";
/// In the address of a board of GitHub, before the owner, the repo and the number of the issue
/// that is open there.
const ON_BOARD: &str = "issue=";
/// Signs that an address can hold only in this form.
const IN_ADDRESS: [(&str, &str); 6] = [
    ("%23", "#"),
    ("%2F", "/"),
    ("%2f", "/"),
    ("%7C", "|"),
    ("%7c", "|"),
    // It keeps Markdown from reading the next sign.
    ("\\", ""),
];
/// Nobody sees them, but they can stand in the middle of a name.
const UNSEEN: [char; 4] = ['\u{200c}', '\u{200d}', '\u{fe0e}', '\u{fe0f}'];

/// The keys of Jira and the issues of GitHub that a text can mean, also in code. Each is there
/// once. `own` are the repos to which the text can belong, if there are any.
pub fn every_story_in(text: &str, own: &[String]) -> Vec<StoryKey> {
    let text = plain(text);
    let small = text.to_ascii_lowercase();
    let mut found: Vec<String> = Vec::new();
    for mark in MARKS {
        for (at, _) in small.match_indices(mark) {
            let before = &text[..at];
            let Some(number) = number(&text[at + mark.len()..]) else {
                continue;
            };
            if mark == GH && before.ends_with(is_plain) {
                continue;
            }
            let repos = repos_before(before, own).into_iter();
            found.extend(repos.map(|repo| format!("{repo}#{number}")));
        }
    }
    for (at, _) in small.match_indices(ON_BOARD) {
        let mut parts = text[at + ON_BOARD.len()..].splitn(3, '|');
        if let (Some(owner), Some(name), Some(after)) = (parts.next(), parts.next(), parts.next())
            && let Some(number) = number(after)
        {
            found.push(format!("{owner}/{name}#{number}"));
        }
    }
    let issues = found.into_iter().map(StoryKey);
    let issues = issues.filter(|key| key.issue().is_some());
    let mut seen = HashSet::new();
    issues
        .chain(keys_of_jira(&text))
        .filter(|key| seen.insert(key.0.to_ascii_lowercase()))
        .collect()
}

/// All ways to write the same sign as one.
fn plain(text: &str) -> String {
    let mut text = clean(text).replace(UNSEEN, "").replace(HYPHENS, "-");
    text = text.replace('\u{ff03}', "#");
    for (coded, sign) in IN_ADDRESS {
        text = text.replace(coded, sign);
    }
    text
}

fn is_plain(c: char) -> bool {
    c.is_ascii_alphanumeric()
}

/// The number at the start, whatever comes after it: many languages need no space there.
fn number(text: &str) -> Option<&str> {
    let after = text.trim_start_matches(|c: char| c.is_ascii_digit());
    let digits = &text[..text.len() - after.len()];
    leading_number(digits).map(|(number, _)| number)
}

/// The repos whose issue a number after this text can mean. Only a whole name directly before
/// it leaves no doubt.
fn repos_before(before: &str, own: &[String]) -> Vec<String> {
    let direct = name_before(before);
    if let Some((Some(owner), name)) = direct {
        return vec![format!("{owner}/{name}")];
    }
    let mut repos = own.to_vec();
    // As in `**shop/pay**#12` or `shop/pay (#12)`.
    let near = name_before(before.trim_end_matches(|c: char| !c.is_alphanumeric()));
    for (owner, name) in [direct, near].into_iter().flatten() {
        let own_owners = own.iter().filter_map(|repo| Some(repo.split_once('/')?.0));
        let without_signs = name.trim_start_matches(['-', '_', '.']);
        for owner in owner.map_or_else(|| own_owners.collect(), |owner| vec![owner]) {
            repos.extend([name, without_signs].map(|name| format!("{owner}/{name}")));
        }
    }
    repos
}

/// The name of a repo at the end of the text, with its owner if that is there too.
fn name_before(text: &str) -> Option<(Option<&str>, &str)> {
    let is_in_name = |c: char| is_plain(c) || "-_.".contains(c);
    let rest = text.trim_end_matches(is_in_name);
    let name = &text[rest.len()..];
    // A number alone belongs to the issue before this one.
    let is_number = !name.contains(|c: char| c.is_ascii_alphabetic());
    if name.is_empty() || (is_number && !rest.ends_with('/')) {
        return None;
    }
    let name = name.strip_suffix(".git").unwrap_or(name);
    let owner = rest.strip_suffix('/').and_then(|rest| {
        let before = rest.trim_end_matches(|c: char| is_plain(c) || "-_".contains(c));
        let mut owner = rest[before.len()..].trim_start_matches(['-', '_']);
        // As in `#3/pay#12`.
        if before.ends_with('#') {
            owner = owner.trim_start_matches(|c: char| c.is_ascii_digit());
        }
        (!owner.is_empty()).then_some(owner)
    });
    Some((owner, name))
}

/// `UTF-8` looks like one too: only the caller knows which projects exist.
fn keys_of_jira(text: &str) -> impl Iterator<Item = StoryKey> {
    text.match_indices('-').filter_map(|(dash, _)| {
        let before = &text[..dash];
        let name = &before[before.trim_end_matches(is_plain).len()..];
        let name = name.trim_start_matches(|c: char| c.is_ascii_digit());
        let number = number(&text[dash + 1..])?;
        (name.len() > 1).then(|| StoryKey(format!("{}-{number}", name.to_ascii_uppercase())))
    })
}
