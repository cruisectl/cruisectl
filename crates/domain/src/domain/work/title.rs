//! Checks that refuse the title of the pull request.
//!
//! No change of the files helps against them. So they start no round of the agent: the title
//! is changed once, and after that the user is asked.

use super::points::failed_checks;
use super::{Attempt, Counts, Facts, KnownCheck, Work};
use crate::domain::{Check, CheckState};

/// With one of these, a title is the one of a pull request.
const OF_PR: [&str; 8] = [
    "pr",
    "prs",
    "pull",
    "semantic",
    "conventional",
    "commit",
    "commits",
    "commitlint",
];
/// Next to these alone, a title can't be the one of something else.
const GENERIC: [&str; 14] = [
    "title",
    "check",
    "checks",
    "checker",
    "lint",
    "linter",
    "lints",
    "validate",
    "validation",
    "validator",
    "verify",
    "enforce",
    "format",
    "the",
];
/// Any other word says that a check does something else too. Then its name isn't enough.
const HARMLESS: [&str; 16] = [
    "a",
    "are",
    "convention",
    "conventions",
    "for",
    "in",
    "is",
    "job",
    "main",
    "of",
    "request",
    "requests",
    "rules",
    "run",
    "titles",
    "valid",
];
const QUOTES: [(char, char); 7] = [
    ('"', '"'),
    ('\'', '\''),
    ('`', '`'),
    ('“', '”'),
    ('‘', '’'),
    ('«', '»'),
    ('[', ']'),
];

/// What a failed check has to do with the title.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Relation {
    /// It surely refuses the one that the pull request has.
    Refuses,
    /// It is about titles, so no agent can help. But another title may not help either.
    IsAbout,
    None,
}

/// Whether another title may help and nobody has tried one yet.
pub(super) fn may_repair(work: &Work, facts: &Facts) -> bool {
    facts.can_retitle && !work.counts.is_retitled && !refusing_title(work, facts).is_empty()
}

/// The work once its only try is used up. It counts before anything is sent, so that there
/// is no second one after a crash.
pub(super) fn with_try(work: Work, facts: &Facts) -> Work {
    let checks = refusing_title(&work, facts);
    let attempts = checks.iter().filter_map(attempt_of);
    Work {
        refused: attempts.collect(),
        counts: Counts {
            is_retitled: true,
            ..work.counts
        },
        ..work
    }
}

/// Keeps the checks that have refused a title. Once it has changed, an old error doesn't
/// quote it any more.
pub(super) fn remember(work: Work, facts: &Facts) -> Work {
    let mut title_checks = work.title_checks.clone();
    for check in refusing_title(&work, facts) {
        let known = as_known(&check);
        if !title_checks.contains(&known) {
            title_checks.push(known);
        }
    }
    Work {
        title_checks,
        ..work
    }
}

/// The runs that have only seen the title before ours. GitHub doesn't start all of them
/// again by itself when a title changes.
pub(super) fn stale_runs(work: &Work, facts: &Facts) -> Vec<u64> {
    let checks = about_title(work, facts);
    let attempts = checks.iter().filter_map(attempt_of);
    let stale = attempts.filter(|attempt| work.refused.contains(attempt));
    let mut runs: Vec<u64> = stale.map(|attempt| attempt.run).collect();
    runs.dedup();
    runs
}

fn attempt_of(check: &Check) -> Option<Attempt> {
    Some(Attempt {
        run: check.run?,
        attempt: check.attempt?,
    })
}

fn as_known(check: &Check) -> KnownCheck {
    KnownCheck {
        workflow: check.workflow_id,
        name: check.name.clone(),
    }
}

/// The failed checks that surely refuse the title.
pub fn refusing_title(work: &Work, facts: &Facts) -> Vec<Check> {
    let mut checks = failed_checks(&facts.evidence);
    checks.retain(|check| relation(work, facts, check) == Relation::Refuses);
    checks
}

/// The failed checks that no change of the files can turn green.
pub(super) fn about_title(work: &Work, facts: &Facts) -> Vec<Check> {
    let mut checks = failed_checks(&facts.evidence);
    checks.retain(|check| relation(work, facts, check) != Relation::None);
    checks
}

fn relation(work: &Work, facts: &Facts, check: &Check) -> Relation {
    let mut errors = facts.errors.iter().filter(|error| error.is_of(check));
    let error = errors.find(|error| !error.text.trim().is_empty());
    let is_quoted = error.is_some_and(|error| quotes(&error.text, &facts.title));
    let can_mean_title = error.is_none_or(|error| speaks_of_title(&error.text, &facts.title));
    // One that ran out of time has refused nothing.
    let has_failed = check.state == CheckState::Failed;
    if is_for_titles(check) {
        if has_failed && (is_quoted || can_mean_title) {
            Relation::Refuses
        } else {
            Relation::IsAbout
        }
    } else if !has_failed || !can_mean_title {
        Relation::None
    } else if is_quoted {
        Relation::Refuses
    } else if work.title_checks.contains(&as_known(check)) {
        Relation::IsAbout
    } else {
        Relation::None
    }
}

/// Whether the check does nothing else, as far as its names tell. A job with a name for
/// anything, such as "main", does what its workflow is called.
fn is_for_titles(check: &Check) -> bool {
    let workflow = check.workflow.as_deref().unwrap_or_default();
    names_title(&check.name) || (is_harmless(&words(&check.name)) && names_title(workflow))
}

/// Whether something with this name is only about the titles of pull requests.
fn names_title(name: &str) -> bool {
    let words = words(name);
    let has = |word: &str| words.iter().any(|other| other == word);
    let is_of_pr = OF_PR.into_iter().any(has);
    let is_semantic = has("semantic") && ["pr", "prs", "pull"].into_iter().any(has);
    let is_alone = || words.iter().all(|word| GENERIC.contains(&word.as_str()));
    let is_named =
        is_semantic || (has("titles") && is_of_pr) || (has("title") && (is_of_pr || is_alone()));
    is_named && is_harmless(&words)
}

fn is_harmless(words: &[String]) -> bool {
    let mut words = words.iter().map(String::as_str);
    words.all(|word| {
        let lists: [&[&str]; 3] = [&OF_PR, &GENERIC, &HARMLESS];
        lists.iter().any(|list| list.contains(&word))
    })
}

/// The words in small letters, also those of `PRTitle` and `prTitle`.
fn words(name: &str) -> Vec<String> {
    let signs: Vec<char> = name.chars().collect();
    let mut words = vec![String::new()];
    for (at, sign) in signs.iter().enumerate() {
        let before = at.checked_sub(1).map(|before| signs[before]);
        let is_next_small = signs.get(at + 1).is_some_and(|next| next.is_lowercase());
        let begins = sign.is_uppercase()
            && before.is_some_and(|c| c.is_lowercase() || (c.is_uppercase() && is_next_small));
        if begins || !sign.is_alphanumeric() {
            words.push(String::new());
        }
        if sign.is_alphanumeric()
            && let Some(word) = words.last_mut()
        {
            word.extend(sign.to_lowercase());
        }
    }
    words.retain(|word| !word.is_empty());
    words
}

/// Whether an error has all of this title, and not as a part of a longer one.
fn quotes(error: &str, title: &str) -> bool {
    let title = one_line(title);
    error.lines().map(one_line).any(|line| {
        let mut places = line.match_indices(&title);
        places.any(|(at, _)| is_whole(&line[..at], &line[at + title.len()..]))
    })
}

/// Words of ours can be in the output of any test, so a quote alone says nothing.
fn speaks_of_title(error: &str, title: &str) -> bool {
    // The title itself can have this word.
    let others = one_line(error).replace(&one_line(title), " ");
    words(&others)
        .iter()
        .any(|word| word == "title" || word == "titles")
}

/// Whether nothing of a longer title is around it: it has quotes, or it ends its line after
/// a colon or alone.
fn is_whole(before: &str, after: &str) -> bool {
    let is_in = |(opening, closing)| before.ends_with(opening) && after.starts_with(closing);
    let is_last = after.is_empty() && (before.is_empty() || before.ends_with(": "));
    is_last || QUOTES.into_iter().any(is_in)
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
