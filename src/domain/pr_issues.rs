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
    /// Each with its reason, in the order in which they count.
    pub named: Vec<(StoryKey, Link)>,
    /// Whether GitHub told all issues that it closes.
    pub knows_closed: bool,
}

impl PrIssues {
    pub fn is_unasked(&self) -> bool {
        *self == Self::default()
    }
}

impl StoryKey {
    /// Whether a branch of this repo has the name of this story in it.
    pub fn is_named_in(&self, branch: &str, repo: &str) -> bool {
        if self.issue().is_some() {
            let mut all = issues_in_branch(branch, repo).into_iter();
            return all.any(|(key, _)| key.0.eq_ignore_ascii_case(&self.0));
        }
        let (branch, name) = (branch.to_lowercase(), self.in_branch(repo).to_lowercase());
        let is_end = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        let mut places = branch.match_indices(&name);
        places.any(|(at, name)| {
            is_end(branch[..at].chars().next_back())
                && is_end(branch[at + name.len()..].chars().next())
        })
    }
}

/// The issues that a branch of this repo names, in the order in which they count. A number
/// alone can mean anything, so that is only a [`Link::Number`]. It still comes before a word
/// such as `issue-7`, since our own names begin with it and go on with the title.
pub fn issues_in_branch(branch: &str, repo: &str) -> Vec<(StoryKey, Link)> {
    // The branch of a fork can come with its owner.
    let branch = branch.rsplit(':').next().unwrap_or_default();
    let last = branch.rsplit('/').next().unwrap_or_default();
    let of_repo = |number: &str| StoryKey(format!("{repo}#{number}"));
    let start = number(last).map(|number| {
        let is_sure = after_a_word(branch).any(|(other, _)| other == number);
        let link = if is_sure { Link::Branch } else { Link::Number };
        (of_repo(number), link)
    });
    let others = of_other_repos(last).map(|key| (key, Link::Branch));
    let words = after_a_word(branch).map(|(number, link)| (of_repo(number), link));
    let all = others.chain(start).chain(words);
    all.filter(|(key, _)| key.issue().is_some()).collect()
}

/// What [`StoryKey::in_branch`] makes of an issue of another repo. The number that comes
/// last is tried first, since the name of a repo can have some as well.
fn of_other_repos(name: &str) -> impl Iterator<Item = StoryKey> {
    let gaps = name.rmatch_indices('_').take(MOST_GAPS);
    gaps.filter_map(|(at, _)| {
        let number = number(&name[at + 1..])?;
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

/// Such a word can come from the title of another issue. So with another number in the branch,
/// it is only a guess, unless a part of the branch begins with it and no such number comes
/// before that.
fn after_a_word(branch: &str) -> impl Iterator<Item = (&str, Link)> {
    let ends = branch.match_indices('-').map(|(at, _)| at + 1);
    ends.filter_map(move |end| {
        let before = WORDS.iter().find_map(|word| {
            let start = end.checked_sub(word.len())?;
            let is_word = branch.get(start..end)?.eq_ignore_ascii_case(word);
            let before = &branch[..start];
            (is_word && !before.ends_with(char::is_alphanumeric)).then_some(before)
        })?;
        let number = number(&branch[end..])?;
        let is_start = before.is_empty() || before.ends_with('/');
        // What comes after the start of a part belongs to a title, such as `part-2`.
        let others = if is_start { before } else { branch };
        let is_sure = lone_numbers(others).all(|other| other == number);
        let link = if is_sure { Link::Branch } else { Link::Number };
        Some((number, link))
    })
}

fn lone_numbers(text: &str) -> impl Iterator<Item = &str> {
    let words = text.split(|c: char| !c.is_alphanumeric());
    words.filter(|word| !word.is_empty() && word.chars().all(|c| c.is_ascii_digit()))
}

/// The number at the start of this part of a branch. A version, such as `12.3`, is none.
fn number(part: &str) -> Option<&str> {
    let (number, after) = leading_number(part)?;
    (!after.starts_with('.')).then_some(number)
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
