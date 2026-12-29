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
        LossNow::Agreed => vec![
            ours("You have agreed to this file as it is now:"),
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
            let start = [ours(what(change)), name];
            start.into_iter().chain(of_change(change)).collect()
        }
    };
    if !is_whole(&asked.now) {
        let rest = "Not all of it is shown here, but what you decide counts for all of it.";
        let text = if matches!(&asked.now, LossNow::Lacks(change) if change.is_gone) {
            format!("{rest} Look at the file in the main branch first.")
        } else {
            let place = folder.map_or(".".into(), |folder| format!(": {}", clean_code(folder)));
            format!("{rest} Look at the file in the work folder first{place}")
        };
        texts.extend([Text::Gap, ours(text)]);
    }
    // Whoever compares the file themselves, or ends the merge by hand, needs it.
    let needs_main = !is_whole(&asked.now) || matches!(asked.now, LossNow::Unread(_));
    if let Some(main) = main.filter(|_| needs_main) {
        let main: String = clean(&main.0).chars().take(12).collect();
        texts.push(ours(format!(
            "The main branch is merged as of commit {main}."
        )));
    }
    match (&asked.reason, &asked.now) {
        (_, LossNow::Nothing | LossNow::Agreed) | (None, LossNow::Unread(_)) => {}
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
            let is_shown = match change.what {
                LostWhat::Content | LostWhat::TooLong => false,
                LostWhat::Lines | LostWhat::Besides => !change.places.is_empty(),
                LostWhat::Deletion | LostWhat::LineEnds | LostWhat::Kind => true,
            };
            let lines = change.places.iter();
            let mut lines = lines.flat_map(|place| place.missing.iter().chain(&place.still_there));
            let is_cut = lines.any(|line| line.ends_with('…'));
            is_shown && !is_cut && change.more == 0 && change.elsewhere.len() <= MOST_ELSEWHERE
        }
        LossNow::Nothing | LossNow::Agreed | LossNow::Unread(_) => true,
    }
}

fn what(change: &LostChange) -> &'static str {
    match change.what {
        LostWhat::Besides if change.is_gone => {
            "Git had this file in the merge, but it isn't there any more:"
        }
        what if change.is_gone && what != LostWhat::TooLong => {
            "The main branch has this file, but the merge doesn't:"
        }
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
        texts.extend(of_place(place, change));
    }
    let has_lines = matches!(change.what, LostWhat::Lines | LostWhat::Besides);
    if has_lines && change.places.is_empty() && change.more == 0 {
        texts.extend([Text::Gap, ours("It can't be shown here.")]);
    }
    texts.extend(unseen_spaces(change));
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

/// Otherwise the user would find exactly such a line in the file, and not see why it is missing.
fn unseen_spaces(change: &LostChange) -> Vec<Text> {
    let lines = change.places.iter();
    let lines = lines.flat_map(|place| place.missing.iter().chain(&place.still_there));
    let has = |is_so: fn(&str) -> bool| lines.clone().any(|line| is_so(line));
    let tabs = has(|line| line.contains('\t'));
    let ends = has(|line| line.ends_with(char::is_whitespace));
    // Such as one that doesn't break.
    let others = has(|line| line.contains(|c: char| c.is_whitespace() && !matches!(c, ' ' | '\t')));
    let said = [
        tabs.then_some("Each tab is shown as four spaces here."),
        ends.then_some("Some of these lines have spaces or tabs at their end."),
        others.then_some("Some of these lines have special spaces."),
    ];
    let said: Vec<&str> = said.into_iter().flatten().collect();
    if said.is_empty() {
        return Vec::new();
    }
    vec![Text::Gap, ours(said.join(" "))]
}

fn of_place(place: &LostPlace, change: &LostChange) -> Vec<Text> {
    let end = if place.was_in_conflict {
        ", where both sides had changed something:"
    } else {
        ":"
    };
    let mut texts = vec![Text::Gap];
    if !change.is_gone {
        texts.push(ours(format!("At line {}{end}", place.line)));
    }
    let [missing, still_there] = if change.what == LostWhat::Besides {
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
