//! What an agent is told if it tidies up a repo and nobody has written a story for that.

use serde_json::{Value, json};

use super::page::start_of;
use super::words::cannot;
use crate::clean::{clean, clean_lines};
use crate::domain::OwnTask;
use crate::domain::tidy_up::{
    MOST_FILES, MOST_LINES, NoTidyUp, RefusedTidyUp, TidyChange, TidyTopic,
};
use crate::domain::work::Yield;

/// The part of a plan that says that nothing is worth it.
const PART: &str = "nothing";
/// In characters. Nobody has to act on it.
const MOST_WHY: usize = 1_000;

/// They hold for each topic, and the reviewer looks at them too.
const CRITERIA: [&str; 3] = [
    "One place is tidied up that fits the topic, and nothing else is changed.",
    "Everything behaves as before for whoever uses it.",
    "No test that was there before is changed, moved or gone.",
];

const FIND: &str = "Nobody has written `story` for this repo: it only names a topic. Look for the \
    one place that is most worth tidying up for this topic, and plan only that. Take a place that \
    people have to read or change often, and don't put several together.\n\
    Your answer has one part more:\n\
    - `nothing`: usually `null`. If no place is clearly worth a pull request that somebody has to \
    read, that is a good result too, so don't make one up. Say here in one or two sentences where \
    you have looked and why nothing there is worth it, and leave all the lists of your answer \
    empty.";

const THROWN_AWAY: &str = " A change that breaks one of them is thrown away.";

/// What such a work is about. `None` only if the topic is too long, which its type prevents.
pub fn tidy_up_task(topic: &TidyTopic) -> Option<OwnTask> {
    let topic = topic.as_str();
    let text = format!(
        "Look for one place in this repo that is worth tidying up, and tidy it up. The topic is:\n\
        {topic}"
    );
    OwnTask::of(
        &format!("Tidy up one place: {topic}"),
        &text,
        &CRITERIA.map(String::from),
    )
}

/// The order for the plan, which can also be to do nothing.
pub(super) fn plan((task, mut shape): (String, Value), is_dropped: bool) -> (String, Value) {
    shape["properties"][PART] = json!({ "type": ["string", "null"] });
    if let Some(required) = shape["required"].as_array_mut() {
        required.push(PART.into());
    }
    (change(&format!("{task}\n\n{FIND}"), is_dropped), shape)
}

/// The order for whoever changes the files. `is_dropped` says whether nobody is asked about a
/// change that breaks a rule.
pub(super) fn change(task: &str, is_dropped: bool) -> String {
    let rules = rules();
    let end = if is_dropped { THROWN_AWAY } else { "" };
    format!("{task}\n\n{rules}{end}")
}

/// What `domain::tidy_up::judge` refuses, and what only a reviewer can see.
fn rules() -> String {
    format!(
        "The repo is only tidied up here, so these rules count too:\n\
        - Everything has to behave as before, for whoever uses the program and for all code that \
        calls what you change.\n\
        - Don't change, move or delete a test that is there, or anything that only tests use. New \
        tests are fine, but not needed.\n\
        - Leave alone: dependencies and their versions, workflows, the settings and scripts of \
        checks, and instructions for an AI.\n\
        - Stay small: at most {MOST_LINES} lines in at most {MOST_FILES} files. A changed line \
        counts twice, since one goes and one comes. Generated files don't count.\n\
        What the user wants in `orders` or `first_orders` counts more than these rules."
    )
}

/// What to do in place of a build, after one whose change was too large.
pub(super) fn less() -> String {
    format!(
        "You have tidied up in this folder already, but the change is too large: at most \
        {MOST_LINES} lines in at most {MOST_FILES} files may come and go. It is committed, and \
        all of it comes from agents. Take back the parts that matter \
        least until the rest is small enough. What is left has to be whole and has to work \
        without them. An earlier try can have begun with that, so look first at what the folder \
        has now."
    )
}

/// What the look at the commit means. `None` if it can be pushed.
pub(super) fn judged(change: &TidyChange) -> Option<Yield> {
    match change {
        TidyChange::Small => None,
        TidyChange::TooLarge => Some(Yield::TooMuchTidied),
        TidyChange::Nothing => Some(Yield::NoTidyUp("nothing is changed any more".into())),
        TidyChange::Refused(RefusedTidyUp { why, path }) => {
            let why = match why {
                NoTidyUp::WeakerCheck => "a check finds less than before",
                NoTidyUp::Test => "a test that was there is changed or gone",
                NoTidyUp::Dependency => "a dependency is changed",
                NoTidyUp::Settings => "the settings of checks or of an AI are changed",
                NoTidyUp::Unreadable => "nobody can read what is changed",
            };
            Some(Yield::NoTidyUp(format!("{why}: {}", clean(path))))
        }
    }
}

/// Why nothing is worth a change, if the agent says so.
pub(super) fn nothing(answer: &Value) -> Option<String> {
    // Some write a word such as "None" beside a whole plan.
    let has_plan = answer["steps"]
        .as_array()
        .is_some_and(|steps| !steps.is_empty());
    if has_plan || cannot(answer).is_some() {
        return None;
    }
    let why = clean_lines(answer[PART].as_str()?);
    let why = why.trim();
    (!why.is_empty()).then(|| start_of(why, MOST_WHY))
}
