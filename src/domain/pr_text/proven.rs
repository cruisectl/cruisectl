//! What shows that the criteria of the story are met, for people who don't have cruisectl.
//!
//! The words for the user are in `ui/screens/detail/proofs.rs`. These here are for colleagues, who
//! see neither the computer nor the page.

use super::code::span;
use super::private::{Private, safe_words};
use super::reviewed::{Shown, list};
use crate::domain::proof::{Proof, ProofState, RunBy, Seen, Target, Why};

const SEEN_THEN: &str = "This is what cruisectl saw when it wrote this. If a check runs again on \
    this commit, its result isn't in here.\n";

const RIGHT_THING: &str = "A test that passed can still test the wrong thing.\n";

const NOT_READ: &str = "cruisectl couldn't read the story, so these are the criteria that the \
    reviewing agent had.";

/// The proofs as the summary tells them.
pub struct Proven {
    /// Whether each criterion that the story has now has one.
    pub is_whole: bool,
    pub text: String,
}

/// The criteria that the proofs are about, in the same order.
#[derive(Clone, Copy, Debug)]
pub struct Criteria<'a> {
    pub shown: Shown,
    /// As the story has them now. `None` if nobody could read it, and then the proofs are about
    /// those that the review had.
    pub now: Option<&'a [String]>,
}

/// `None` if the story has no criteria.
pub fn proven(proofs: &[Proof], criteria: Criteria<'_>, private: &Private<'_>) -> Option<Proven> {
    let word = |text: &str| span(&safe_words(&private.taken_out(text)));
    let named = |name: &str| private.name(name).map(|name| span(&name));
    let missing = proofs.iter().filter(|proof| !proof.state.holds()).count();
    let has_words = criteria.shown == Shown::Words;
    let names = criteria.now.filter(|_| has_words);
    let names = names.filter(|names| names.len() == proofs.len());
    let mut sorted: Vec<(usize, &Proof)> = proofs.iter().enumerate().collect();
    sorted.sort_by_key(|(_, proof)| proof.state.rank());
    let lines = sorted.into_iter().map(|(at, proof)| {
        let name = names.map(|names| word(&names[at]));
        let name = name.unwrap_or_else(|| format!("Criterion {}", at + 1));
        format!("{name}: {}", state(proof, has_words, &named))
    });
    let mut title = title(proofs.len(), missing);
    if criteria.now.is_none() {
        title = format!("{title} {NOT_READ}");
    }
    let mut text = list(&title, lines, 0)?;
    if missing < proofs.len() {
        text = format!("{text}\n{SEEN_THEN}");
    }
    if proofs.iter().any(is_test_that_passed) {
        text = format!("{text}\n{RIGHT_THING}");
    }
    Some(Proven {
        is_whole: missing == 0 && criteria.now.is_some(),
        text,
    })
}

fn is_test_that_passed(proof: &Proof) -> bool {
    let ProofState::Holds { where_seen } = &proof.state else {
        return false;
    };
    matches!(where_seen, Seen::Test { .. })
}

fn title(all: usize, missing: usize) -> String {
    let has = match (all, all - missing) {
        (1, 0) => "The acceptance criterion has no proof".into(),
        (1, _) => "The acceptance criterion has a proof".into(),
        (_, 0) => format!("None of the {all} acceptance criteria has a proof"),
        (_, holds) => format!("{holds} of {all} acceptance criteria have a proof"),
    };
    if all == missing {
        return format!("{has} at this commit.");
    }
    format!(
        "{has} at this commit. The reviewing agent named what shows {}, and cruisectl looked \
         whether that is there and passed.",
        if all == 1 { "it" } else { "them" }
    )
}

/// The name as everybody can find it, or `None` if it can't be shown.
type Named<'a> = &'a dyn Fn(&str) -> Option<String>;

fn state(proof: &Proof, has_words: bool, named: Named<'_>) -> String {
    let target = proof.target.as_ref();
    let why = match &proof.state {
        ProofState::Holds { where_seen } => {
            let what = target.map_or_else(|| "it".into(), |target| name(target, named));
            return match where_seen {
                Seen::Test { line, by } => {
                    let place = match by {
                        RunBy::Us => "on the computer of the person who started the agent".into(),
                        RunBy::Ci(job) => named(&job.check)
                            .map_or_else(|| "in CI".into(), |job| format!("in the CI job {job}")),
                    };
                    format!("{what}, line {line}, passed {place}.")
                }
                Seen::Change => format!("the change adds {what}."),
                Seen::Check(job) => match named(&job.check) {
                    Some(check) => format!("the check {check} passed."),
                    None => "a check passed.".into(),
                },
            };
        }
        ProofState::Old => {
            return "no proof. The reviewing agent has only seen an older commit.".into();
        }
        ProofState::Missing(why) => *why,
    };
    let what = target.map(|target| {
        if has_words {
            return name(target, named);
        }
        let kind = match target {
            Target::Test { .. } => "test",
            Target::Change { .. } => "line",
            Target::Check { .. } => "check",
        };
        format!("the {kind} that the reviewing agent names")
    });
    let what = what.unwrap_or_else(|| "it".into());
    let is_change = matches!(target, Some(Target::Change { .. }));
    let why = match why {
        Why::NotReviewed => {
            "It is new or has changed, and the reviewing agent hasn't seen it like this.".into()
        }
        Why::NotMet => return "not met, as the reviewing agent says.".into(),
        Why::Unsure => "The reviewing agent can't tell whether it is met.".into(),
        Why::NoTarget => {
            "The reviewing agent says that it is met, but names nothing that shows it.".into()
        }
        Why::NotThere if is_change => format!("The change doesn't add {what}."),
        // It can have a name that nobody could match.
        Why::NotThere if matches!(target, Some(Target::Test { .. })) => {
            format!("cruisectl can't find {what} at this commit.")
        }
        Why::NotThere => format!("The commit doesn't have {what}."),
        Why::Skipped => format!("Nobody ran {what}, it was skipped."),
        Why::Failed => format!("It failed: {what}."),
        Why::NotSeen => format!("No run says that it passed: {what}."),
        Why::SeveralTests => format!("Several tests can be meant by {what}."),
        Why::NotRead => format!("cruisectl couldn't find out about {what}."),
    };
    format!("no proof. {why}")
}

fn name(target: &Target, named: Named<'_>) -> String {
    let at = |path: &str| named(path).unwrap_or_else(|| "a file whose name stays private".into());
    match target {
        Target::Test { path, name } => match named(name) {
            Some(name) => format!("the test {name} in {}", at(path)),
            None => format!("a test in {}", at(path)),
        },
        Target::Change { path, line } => format!("line {line} of {}", at(path)),
        Target::Check { name } => match named(name) {
            Some(name) => format!("the check {name}"),
            None => "a check".into(),
        },
    }
}

#[cfg(test)]
#[path = "proven_tests.rs"]
mod tests;
