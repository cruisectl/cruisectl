//! What the merge in the folder lacks of the main branch.

use serde_json::{Value, json};

use super::Texts;
use crate::domain::Sha;
use crate::domain::work::{LostChange, LostFile, LostPlace, LostWhat, Open};

/// In one file. The rest is found with the next look.
const MOST_ELSEWHERE: usize = 10;

/// What the file lacks now. The place can have moved since the order was given, and what is there
/// can have changed. Then it is a loss of the same file that nobody else in the order is about.
pub(super) fn of<'a>(
    file: &LostFile,
    told: &[Open],
    taken: &[(Open, &LostChange)],
    now: &'a [LostChange],
) -> Option<&'a LostChange> {
    if let Some(same) = now.iter().find(|change| change.file == *file) {
        return Some(same);
    }
    let is_told = |file: &LostFile| {
        let point = Open::Lost(file.clone());
        told.contains(&point) || taken.iter().any(|(taken, _)| *taken == point)
    };
    let mut its = now.iter().filter(|change| change.file.name == file.name);
    its.find(|change| !is_told(&change.file))
}

/// Their numbers go on after the `others`, which are the comments and notes.
pub(super) fn all(
    others: usize,
    lost: &[(Open, &LostChange)],
    main: Option<&Sha>,
    texts: &Texts,
) -> Value {
    let numbered = (1 + others as u64..).zip(lost);
    let files = numbered.map(|(number, (_, change))| told(number, change, texts));
    json!({
        "main_commit": main.map(|main| texts.line(&main.0)),
        "files": files.collect::<Vec<_>>(),
    })
}

fn told(number: u64, change: &LostChange, texts: &Texts) -> Value {
    let elsewhere = change.elsewhere.iter().take(MOST_ELSEWHERE);
    let elsewhere = elsewhere.map(|(path, line)| format!("{}:{line}", texts.line(path)));
    let places = change.places.iter();
    let places = places.map(|one| place(one, change.what, texts));
    json!({
        "number": number,
        "file": texts.line(&change.file.name),
        "what": what(change.what),
        "places": places.collect::<Vec<_>>(),
        "more_lines": change.more,
        "elsewhere": elsewhere.collect::<Vec<_>>(),
    })
}

fn place(place: &LostPlace, what: LostWhat, texts: &Texts) -> Value {
    let lines = |all: &[String]| all.iter().map(|line| texts.whole(line)).collect::<Vec<_>>();
    // These lines are from nobody but the agent, so it must not take them for old ones of main.
    let [gone, there] = if what == LostWhat::Besides {
        ["replaced", "only_here"]
    } else {
        ["missing", "still_there"]
    };
    json!({
        "line": place.line,
        "was_in_conflict": place.was_in_conflict,
        gone: lines(&place.missing),
        there: lines(&place.still_there),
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
