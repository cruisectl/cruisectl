//! What the merge in the folder lacks of the main branch.

use serde_json::{Value, json};

use super::Texts;
use crate::domain::work::{LostChange, LostPlace, LostWhat, Open};

/// In one file. The rest is found with the next look.
const MOST_ELSEWHERE: usize = 10;

/// Their numbers go on after those of the comments.
pub(super) fn all(comments: usize, lost: &[(Open, &LostChange)], texts: &Texts) -> Vec<Value> {
    let numbered = (1 + comments as u64..).zip(lost);
    let all = numbered.map(|(number, (_, change))| told(number, change, texts));
    all.collect()
}

fn told(number: u64, change: &LostChange, texts: &Texts) -> Value {
    let elsewhere = change.elsewhere.iter().take(MOST_ELSEWHERE);
    let elsewhere = elsewhere.map(|(path, line)| format!("{}:{line}", texts.line(path)));
    json!({
        "number": number,
        "file": texts.line(&change.file.name),
        "what": what(change.what),
        "places": change.places.iter().map(|one| place(one, texts)).collect::<Vec<_>>(),
        "more_lines": change.more,
        "elsewhere": elsewhere.collect::<Vec<_>>(),
    })
}

fn place(place: &LostPlace, texts: &Texts) -> Value {
    let lines = |all: &[String]| all.iter().map(|line| texts.whole(line)).collect::<Vec<_>>();
    json!({
        "line": place.line,
        "was_in_conflict": place.was_in_conflict,
        "missing": lines(&place.missing),
        "still_there": lines(&place.still_there),
    })
}

fn what(what: LostWhat) -> &'static str {
    match what {
        LostWhat::Lines => {
            "lines of the main branch are missing, or lines that it has deleted are still there"
        }
        LostWhat::Deletion => {
            "the main branch has deleted or renamed this file, but it is still there"
        }
        LostWhat::LineEnds => "the main branch has changed the line ends, but they are as before",
        LostWhat::Kind => {
            "the main branch has changed whether this is a program or a link, but it is as before"
        }
        LostWhat::Content => {
            "the main branch has changed this file, but it isn't as there. Its lines can't be shown"
        }
        LostWhat::TooLong => "it took too long to compare this file, so it may lack nothing",
        LostWhat::Besides => {
            "nothing is missing, but something is there that neither side has, and it can change \
             what the lines of the main branch do"
        }
    }
}
