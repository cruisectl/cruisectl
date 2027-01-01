//! What the merge in the folder lacks of the main branch.

use serde_json::{Value, json};

use super::Texts;
use crate::domain::Sha;
use crate::domain::work::{LostChange, LostFile, LostPlace, LostWhat, Open, cut_to_room, loss_of};

/// In one file. The rest is found with the next look.
const MOST_ELSEWHERE: usize = 10;

/// What the file lacks now, if nothing else in the order is about that.
pub(super) fn of<'a>(
    file: &LostFile,
    told: &[Open],
    taken: &[(Open, &LostChange)],
    now: &'a [LostChange],
) -> Option<&'a LostChange> {
    loss_of(file, now, |other| {
        let point = Open::Lost(other.clone());
        told.contains(&point) || taken.iter().any(|(taken, _)| *taken == point)
    })
}

/// Their numbers go on after the `others`, which are the comments and notes.
pub(super) fn all(
    others: usize,
    lost: &[(Open, &LostChange)],
    main: Option<&Sha>,
    texts: &Texts,
) -> Value {
    let mut changes: Vec<LostChange> = lost.iter().map(|(_, change)| (*change).clone()).collect();
    cut_to_room(&mut changes);
    let numbered = (1 + others as u64..).zip(&changes);
    let files = numbered.map(|(number, change)| told(number, change, texts));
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
        "what": what(change),
        "places": places.collect::<Vec<_>>(),
        "more_lines": change.more,
        "elsewhere": elsewhere.collect::<Vec<_>>(),
    })
}

fn place(place: &LostPlace, what: LostWhat, texts: &Texts) -> Value {
    let lines = |all: &[String]| all.iter().map(|line| texts.code(line)).collect::<Vec<_>>();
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

fn what(change: &LostChange) -> &'static str {
    match change.what {
        LostWhat::Besides if change.is_gone => {
            "Git had this file in the merge, but it isn't there any more"
        }
        what if change.is_gone && what != LostWhat::TooLong => {
            "the main branch has this file, but it isn't there"
        }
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
