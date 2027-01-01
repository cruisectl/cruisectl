//! What the review of a second agent says, for people who don't have cruisectl.
//!
//! The findings that are done are only counted. Each of the others gets a line, so that a
//! colleague sees what needs a look and who has decided it. All words of agents and of the
//! user stand in code, where they do nothing.

use super::code::span;
use super::confidential::without_secrets;
use super::private::safe_words;
use super::summary::{Count, SecondReview};
use crate::domain::review::{
    About, AiFinding, Decision, Described, FindingState, PlaceFound, Reply, ReviewAnswer, Said,
};

/// In characters, for each of the three lists. All of the description has to fit into what
/// GitHub takes.
const MOST: usize = 2_000;
const NO_WORDS: &str = "Everybody can see this repository, so what the agents say about this \
    stays with the person who started them.\n";

/// A review as the summary tells it.
pub struct Reviewed {
    pub count: Count,
    pub text: String,
}

impl Reviewed {
    pub fn review(&self) -> SecondReview {
        SecondReview::Done(self.count)
    }
}

/// How much of a review others may read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// Also the story and the words of agents and of the user.
    Words,
    /// Nothing that somebody wrote about the story. A reviewer compares the change with it, so
    /// its words quote it all the time.
    Places,
}

/// `told` takes out what only the engine knows, such as its logins.
pub fn reviewed(answer: &ReviewAnswer, shown: Shown, told: &dyn Fn(&str) -> String) -> Reviewed {
    let word = |text: &str| span(&safe_words(&told(text)));
    let has_words = shown == Shown::Words;
    let mut count = Count::default();
    let mut open = Vec::new();
    // Whatever is wrong comes before what is only too much.
    let is_needless = |finding: &&AiFinding| finding.about == About::NotNeeded;
    let (needless, others): (Vec<_>, Vec<_>) = answer.findings.iter().partition(is_needless);
    for finding in others.into_iter().chain(needless) {
        count.found += 1;
        open.extend(state(finding, &mut count).map(|State { text, reason }| {
            let reason = reason.filter(|_| has_words);
            let reason = reason.map(|reason| format!(": {}", word(reason.as_str())));
            // Its words may only name the part.
            let needless = if is_needless(&finding) {
                "The reviewer says that the story doesn't need this. "
            } else {
                ""
            };
            let state = format!("{needless}{text}{}", reason.unwrap_or_else(|| ".".into()));
            if has_words {
                line(finding, &state, &word)
            } else {
                format!("{}. {state}", seen_place(finding))
            }
        }));
    }
    let left_out = answer.left_out.high + answer.left_out.low;
    count.found += left_out;
    count.open += left_out;
    let has_more = !answer.findings.is_empty() || !answer.checked.is_empty();
    let checked = answer.checked.iter().map(|said| word(said.as_str()));
    let checked = list("It has checked:", checked, answer.left_out.checked);
    let unsure = "It can't tell whether the title and the description fit the change.\n";
    let blocks = [
        list("Its points that nobody has fixed:", open, left_out),
        checked.filter(|_| has_words),
        (answer.description == Some(Described::Unsure)).then(|| unsure.into()),
        (!has_words && has_more).then(|| NO_WORDS.into()),
    ];
    let blocks: Vec<String> = blocks.into_iter().flatten().collect();
    let text = blocks.join("\n");
    Reviewed { count, text }
}

/// How many findings there are, and what became of them.
pub fn count_of<'a>(findings: impl IntoIterator<Item = &'a AiFinding>) -> Count {
    let mut count = Count::default();
    for finding in findings {
        count.found += 1;
        state(finding, &mut count);
    }
    count
}

/// What became of a finding.
struct State<'a> {
    /// Without a full stop.
    text: String,
    reason: Option<&'a Said>,
}

/// Counts the finding, and says what became of it if it isn't done.
fn state<'a>(finding: &'a AiFinding, count: &mut Count) -> Option<State<'a>> {
    let only = |text: &str| {
        Some(State {
            text: text.into(),
            reason: None,
        })
    };
    let rejected = |who: &str, reason| {
        Some(State {
            text: format!("Rejected by {who}"),
            reason: Some(reason),
        })
    };
    match (&finding.decision, &finding.state) {
        // The word of the user counts more than what any agent says.
        (Some(Decision::Rejects(reason)), _) => {
            count.dismissed += 1;
            rejected("the person who started the agent", reason)
        }
        (_, FindingState::Gone { fixed: Some(_) }) => {
            count.fixed += 1;
            None
        }
        (_, FindingState::Gone { fixed: None }) => {
            count.settled += 1;
            None
        }
        (_, FindingState::Fixed(_)) => {
            count.open += 1;
            only(
                "The agent that wrote the change says that it is fixed. Nobody has checked that \
                 yet",
            )
        }
        (Some(Decision::Wants), _) => {
            count.open += 1;
            only("Open. The person who started the agent wants it fixed")
        }
        (None, FindingState::Open) => {
            count.open += 1;
            only("Open")
        }
        (None, FindingState::Rejected { reason, reply }) => {
            let reviewer = match reply {
                Reply::Agrees => "and the reviewer agrees",
                Reply::No => "but the reviewer still sees it",
                Reply::NotYet => "and the reviewer hasn't answered yet",
            };
            let is_agreed = *reply == Reply::Agrees;
            count.rejected += usize::from(is_agreed);
            count.disputed += usize::from(!is_agreed);
            let who = format!("the agent that wrote the change, {reviewer}");
            rejected(&who, reason)
        }
    }
}

/// Where a finding is, as far as the change really has this place. An agent could write
/// anything into the name of another file.
fn seen_place(finding: &AiFinding) -> String {
    let place = finding.place.as_ref();
    match place.filter(|place| place.found != PlaceFound::NoFile) {
        Some(place) => {
            // Nobody has seen the line in a large file, for example.
            let line = place.line.filter(|_| place.found == PlaceFound::Yes);
            let line = line.map(|line| format!(", line {line}"));
            let path = span(&without_secrets(&place.path));
            format!("{path}{}", line.unwrap_or_default())
        }
        None => "No place in the change".into(),
    }
}

fn line(finding: &AiFinding, state: &str, word: &dyn Fn(&str) -> String) -> String {
    let place = finding.place.as_ref().map(|place| {
        let line = place.line.map(|line| format!(", line {line}"));
        format!(" ({}{})", word(&place.path), line.unwrap_or_default())
    });
    let words = word(finding.words.as_str());
    format!("{words}{}. {state}", place.unwrap_or_default())
}

/// As many as fit. `more` were left out before.
pub(super) fn list(
    title: &str,
    points: impl IntoIterator<Item = String>,
    more: usize,
) -> Option<String> {
    let mut lines = String::new();
    let mut left = MOST;
    let mut hidden = more;
    for point in points {
        let point = format!("* {point}\n");
        let size = point.chars().count();
        if hidden > more || size > left {
            hidden += 1;
            continue;
        }
        left -= size;
        lines += &point;
    }
    let more = match hidden {
        0 => String::new(),
        _ => format!("* {hidden} more that aren't listed here\n"),
    };
    let is_empty = lines.is_empty() && more.is_empty();
    (!is_empty).then(|| format!("{title}\n\n{lines}{more}"))
}

#[cfg(test)]
#[path = "reviewed_tests.rs"]
mod tests;
