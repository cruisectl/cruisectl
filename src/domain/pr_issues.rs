//! Issues on GitHub that a pull request or its branch names.

use serde::{Deserialize, Serialize};

use super::{Link, StoryKey};

#[cfg(test)]
#[path = "pr_issues_tests.rs"]
mod tests;

/// The longest number that is still taken for an issue.
const MAX_DIGITS: usize = 10;
/// What comes right before the number of an issue in a branch.
const WORDS: [&str; 2] = ["issue-", "gh-"];
/// A branch with more of them is made to be a burden.
const MOST_GAPS: usize = 20;

/// What a pull request says about issues on GitHub. Which of them are on the board, only the
/// engine knows. By default, nobody has asked.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrIssues {
    /// Each with its reason, the surest ones first.
    pub named: Vec<(StoryKey, Link)>,
    /// Whether GitHub told all issues that it closes.
    pub knows_closed: bool,
}

impl PrIssues {
    pub fn is_unasked(&self) -> bool {
        *self == Self::default()
    }
}

/// The issues that a branch of this repo names, the surest ones first. A number alone can
/// mean anything, so that is only a [`Link::Number`].
pub fn issues_in_branch(branch: &str, repo: &str) -> Vec<(StoryKey, Link)> {
    // The branch of a fork can come with its owner.
    let branch = branch.rsplit(':').next().unwrap_or_default();
    let last = branch.rsplit('/').next().unwrap_or_default();
    let of_repo = |number: &str| StoryKey(format!("{repo}#{number}"));
    // A version, such as `12.3`, is no issue.
    let start = leading_number(last).filter(|(_, after)| !after.starts_with('.'));
    let sure = of_other_repos(last).chain(after_a_word(branch).map(of_repo));
    let sure = sure.map(|key| (key, Link::Branch));
    let guess = start.map(|(number, _)| (of_repo(number), Link::Number));
    let all = sure.chain(guess);
    all.filter(|(key, _)| key.issue().is_some()).collect()
}

/// What [`StoryKey::in_branch`] makes of an issue of another repo. The number that comes
/// last is tried first, since the name of a repo can have some as well.
fn of_other_repos(name: &str) -> impl Iterator<Item = StoryKey> {
    let gaps = name.rmatch_indices('_').take(MOST_GAPS);
    gaps.filter_map(|(at, _)| {
        let (number, _) = leading_number(&name[at + 1..])?;
        let (owner, repo) = name[..at].split_once('.')?;
        let parts: Vec<&str> = repo.split('.').collect();
        let last = parts.len() - 1;
        let parts = parts.iter().enumerate().map(|(at, part)| {
            let is_gap = at < last && part.chars().all(|c| c == '_');
            part.strip_prefix('_').filter(|_| is_gap).unwrap_or(part)
        });
        let repo = parts.collect::<Vec<_>>().join(".");
        Some(StoryKey(format!("{owner}/{repo}#{number}")))
    })
}

fn after_a_word(branch: &str) -> impl Iterator<Item = &str> {
    WORDS.iter().flat_map(move |word| {
        let ends = branch.match_indices('-').map(|(at, _)| at + 1);
        ends.filter_map(move |end| {
            let start = end.checked_sub(word.len())?;
            let is_word = branch.get(start..end)?.eq_ignore_ascii_case(word);
            let is_whole = !branch[..start].ends_with(char::is_alphanumeric);
            let (number, _) = leading_number(&branch[end..])?;
            (is_word && is_whole).then_some(number)
        })
    })
}

/// The number at the start of the text and what comes after it, if that is no other letter
/// or digit.
pub fn leading_number(text: &str) -> Option<(&str, &str)> {
    let after = text.trim_start_matches(|c: char| c.is_ascii_digit());
    let digits = &text[..text.len() - after.len()];
    let is_whole = !after.starts_with(char::is_alphanumeric);
    let is_number = (1..=MAX_DIGITS).contains(&digits.len()) && !digits.starts_with('0');
    (is_whole && is_number).then_some((digits, after))
}
