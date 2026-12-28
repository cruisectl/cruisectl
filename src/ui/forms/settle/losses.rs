//! What there is to read about a file that may lack something of the main branch.

use super::words::{Text, code, ours, quoted};
use crate::clean::clean_code;
use crate::domain::Sha;
use crate::domain::work::{AskedLoss, LossNow, LostChange, LostPlace, LostWhat};
use crate::ui::screens::words::count;
use crate::ui::text::clean;

const MOST_ELSEWHERE: usize = 10;

/// `folder` is the work folder, if it is known, and `writer` the name of the agent.
/// `main` is the commit that is being merged.
pub fn of_loss(
    asked: &AskedLoss,
    folder: Option<&str>,
    writer: &str,
    main: Option<&Sha>,
) -> Vec<Text> {
    let name = Text::Code(clean_code(&asked.file.name));
    let mut texts = match &asked.now {
        LossNow::Nothing => vec![
            ours("This file doesn't lack it any more:"),
            name,
            Text::Gap,
            ours("If you go on, the tests run, and then the merge is committed."),
        ],
        LossNow::Unread(why) => vec![
            ours(format!(
                "cruisectl couldn't compare this file: {}.",
                clean(why)
            )),
            name,
            Text::Gap,
            ours("If you go on, it is compared once more."),
        ],
        LossNow::Lacks(change) => {
            let start = [ours(what(change.what)), name];
            start.into_iter().chain(of_change(change)).collect()
        }
    };
    if !is_whole(&asked.now) {
        let place = folder.map_or(".".into(), |folder| format!(": {}", clean_code(folder)));
        let text = format!(
            "Not all of it is shown here, but a yes counts for all of it. Look at the file in the \
             work folder first{place}"
        );
        texts.extend([Text::Gap, ours(text)]);
        if let Some(main) = main {
            let main: String = clean(&main.0).chars().take(12).collect();
            texts.push(ours(format!(
                "The main branch is merged as of commit {main}."
            )));
        }
    }
    match (&asked.reason, &asked.now) {
        (_, LossNow::Nothing) | (None, LossNow::Unread(_)) => {}
        (Some(reason), _) => {
            texts.extend([Text::Gap, ours(format!("{writer} says why it is so:"))]);
            texts.extend(quoted(reason));
        }
        (None, LossNow::Lacks(_)) => {
            texts.extend([Text::Gap, ours("No reason for it is known.")]);
        }
    }
    if matches!(asked.now, LossNow::Lacks(_)) {
        let doubt = "cruisectl only compares lines, so the merge can be right all the same.";
        texts.extend([Text::Gap, ours(doubt)]);
    }
    texts
}

/// Whether nothing is left out of what is shown.
pub fn is_whole(now: &LossNow) -> bool {
    match now {
        LossNow::Lacks(change) => {
            let is_shown = !matches!(change.what, LostWhat::Content | LostWhat::TooLong);
            let lines = change.places.iter();
            let mut lines = lines.flat_map(|place| place.missing.iter().chain(&place.still_there));
            let is_cut = lines.any(|line| line.ends_with('…'));
            is_shown && !is_cut && change.more == 0 && change.elsewhere.len() <= MOST_ELSEWHERE
        }
        LossNow::Nothing | LossNow::Unread(_) => true,
    }
}

fn what(what: LostWhat) -> &'static str {
    match what {
        LostWhat::Lines => {
            "The main branch has changed this file, and the merge may lack some of that:"
        }
        LostWhat::Besides => {
            "All lines of the main branch are in this file. But it also has something that \
             neither side had, and that can change what those lines do:"
        }
        LostWhat::Deletion => {
            "The main branch has deleted or renamed this file, but it is still here:"
        }
        LostWhat::LineEnds => {
            "The main branch has changed how the lines of this file end, but they are as before:"
        }
        LostWhat::Kind => {
            "The main branch has changed whether this file is a program or a link, but it is as \
             before:"
        }
        LostWhat::Content => {
            "The main branch has changed this file, but it isn't as there, and its lines can't be \
             shown:"
        }
        LostWhat::TooLong => "It took too long to compare this file, so it may lack nothing:",
    }
}

fn of_change(change: &LostChange) -> Vec<Text> {
    let mut texts = Vec::new();
    for place in &change.places {
        texts.extend(of_place(place, change.what));
    }
    if change.more > 0 {
        let more = count(
            change.more,
            "more line has no room here.",
            "more lines have no room here.",
        );
        texts.extend([Text::Gap, ours(more)]);
    }
    if !change.elsewhere.is_empty() {
        let start = "These places have lines of the main branch that belong somewhere else:";
        texts.extend([Text::Gap, ours(start)]);
        let shown = change.elsewhere.iter().take(MOST_ELSEWHERE);
        texts.extend(shown.map(|(path, line)| Text::Code(format!("{}:{line}", clean_code(path)))));
        let more = change.elsewhere.len().saturating_sub(MOST_ELSEWHERE);
        if more > 0 {
            let more = count(more, "more place", "more places");
            texts.push(ours(format!("There are {more}.")));
        }
    }
    texts
}

fn of_place(place: &LostPlace, what: LostWhat) -> Vec<Text> {
    let end = if place.was_in_conflict {
        ", where both sides had changed something:"
    } else {
        ":"
    };
    let mut texts = vec![Text::Gap, ours(format!("At line {}{end}", place.line))];
    let [missing, still_there] = if what == LostWhat::Besides {
        [
            "Git had this there, and now it is gone:",
            "Neither side had this:",
        ]
    } else {
        [
            "This of the main branch isn't there:",
            "The main branch has removed this, but it is still there:",
        ]
    };
    for (start, lines) in [(missing, &place.missing), (still_there, &place.still_there)] {
        if !lines.is_empty() {
            texts.push(ours(start));
            texts.extend(lines.iter().flat_map(|line| code_or_blank(line)));
        }
    }
    texts
}

/// A line without any text is a line too.
fn code_or_blank(line: &str) -> Vec<Text> {
    let texts = code(line);
    if texts.is_empty() {
        vec![Text::Code(String::new())]
    } else {
        texts
    }
}
