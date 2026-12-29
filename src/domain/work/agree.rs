//! How each criterion of a story will be checked, settled before an agent builds it. The list
//! itself is in [`crate::domain::agreed`], and only the engine has the newest one.

use serde::{Deserialize, Serialize};

use super::text::OTHER_REVIEWER;
use super::turn::Turn;
use super::user::start_afresh;
use super::{Hold, Need, Next, Step, Work};
use crate::domain::agreed::{Agreed, Left, Point, State, Way};
use crate::domain::checks::quoted;
use crate::domain::proof::CriterionId;

/// What is left to do about the checks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChecksLeft {
    Nothing,
    /// The story has got a criterion that the plan doesn't know.
    Plan,
    /// The agent that reviews hasn't read all of them.
    Reading,
    /// The agent that plans hasn't answered an objection.
    Reply,
    /// The user decides about some of these.
    Decision(Agreed),
    /// This version can't read them, and they can hold what the user has decided.
    Unread,
}

impl ChecksLeft {
    pub fn of(list: &Agreed) -> Self {
        match list.left() {
            Left::Check => Self::Plan,
            Left::Reading => Self::Reading,
            Left::Reply => Self::Reply,
            Left::Decision => Self::Decision(list.clone()),
            Left::Nothing => Self::Nothing,
        }
    }

    /// Whether this can be left after the step. Otherwise the step didn't do its part, and
    /// would be done again without an end.
    pub(super) fn can_follow(&self, step: Step) -> bool {
        match step {
            Step::Agree => *self != Self::Reading,
            Step::Reply => *self != Self::Reply,
            // It only didn't begin because something is left.
            Step::Build => *self != Self::Nothing,
            _ => false,
        }
    }
}

impl Turn<'_> {
    /// The engine keeps the list, and only a question has one here. Once the user has nothing to
    /// decide in it any more, it is answered. Nobody can decide about a criterion that the story
    /// has lost since the question.
    pub(super) fn set_check(
        self,
        work: Work,
        criterion: &CriterionId,
        way: &Way,
        criteria: &[String],
    ) -> Next {
        let Some(Hold::Needs(Need::ChecksOpen(list))) = &work.hold else {
            return Next::rest(work);
        };
        let list = list.clone().for_story(criteria);
        let Some(list) = list.decided(criterion, way.clone()) else {
            return Next::rest(work);
        };
        if !list.waiting_for(Left::Decision).is_empty() {
            let hold = Some(Hold::Needs(Need::ChecksOpen(list)));
            return Next::rest(Work { hold, ..work });
        }
        self.go_to(start_afresh(work), Step::Build)
    }

    pub(super) fn after_checks(self, work: Work, left: &ChecksLeft) -> Next {
        match left {
            ChecksLeft::Nothing => self.go_to(work, Step::Build),
            ChecksLeft::Plan => self.go_to(work, Step::Plan),
            ChecksLeft::Reading => self.go_to(work, Step::Agree),
            ChecksLeft::Reply => self.go_to(work, Step::Reply),
            ChecksLeft::Decision(list) => self.ask(work, Need::ChecksOpen(list.clone())),
            ChecksLeft::Unread => self.ask(work, Need::ChecksUnread),
        }
    }
}

/// The step that settles the checks, if it came to nothing and the user is asked about that.
pub(super) fn unsettled(work: &Work) -> Option<Step> {
    match work.hold {
        Some(Hold::Needs(Need::ChecksNotSettled { step, .. })) => Some(step),
        _ => None,
    }
}

pub(super) fn not_settled(step: Step, why: &str) -> String {
    let why = quoted(why.trim_end_matches('.'));
    if step.is_by_reviewer() {
        format!(
            "The second agent couldn't read how the criteria will be checked: {why}. Fix the cause \
             and check again, or go on to decide about the checks yourself. {OTHER_REVIEWER}"
        )
    } else {
        format!(
            "The agent that builds couldn't answer what the second one has against its checks: \
             {why}. Fix the cause and check again, or go on to decide about them yourself."
        )
    }
}

pub(super) const UNREAD: &str = "This version can't read how the criteria of the story will be \
    checked. Update cruisectl, or go on without that.";

/// Both sides stand beside it.
pub(super) fn question(list: &Agreed) -> String {
    let open = list.waiting_for(Left::Decision);
    let has_check = open.iter().any(|(_, point)| point.way().is_some());
    let criteria = match open.len() {
        1 => "1 criterion".into(),
        many => format!("{many} criteria"),
    };
    let go_on = if has_check {
        "Go on to take the checks of the agent that builds"
    } else {
        "Go on without a check"
    };
    // Whoever answers about one of them has seen the others too.
    let others = if has_check && open.len() > 1 {
        " The checks that you don't mention stay."
    } else {
        ""
    };
    format!(
        "Before the story is built: it's open how to check {criteria}. {go_on}, or tell it what \
         you want instead.{others} Also go on if it doesn't have to build that part."
    )
}

/// One text for each criterion that the user has to know about: those that they decide about,
/// and then those whose check nobody has read since it was changed.
pub(super) fn both_sides(list: &Agreed) -> Vec<String> {
    let open = list.waiting_for(Left::Decision).into_iter();
    let settled = list.waiting_for(Left::Nothing).into_iter();
    let changed = settled.filter(|(_, point)| matches!(point.state(), State::Changed { .. }));
    open.chain(changed).map(|(_, point)| sides(point)).collect()
}

fn sides(point: &Point) -> String {
    const NO_ANSWER: &str = "no answer";
    let mut lines = vec![format!("Criterion: {}", in_one_line(point.criterion()))];
    let mut add = |name: &str, text: &str| lines.push(format!("{name}: {}", in_one_line(text)));
    match point.state() {
        State::NotProposed => add("Check", "none, since no agent has said how to check it"),
        State::NotRead(way) => {
            add("Check", &told(way));
            add("Second agent", NO_ANSWER);
        }
        State::Disputed {
            way,
            objection,
            reason,
        } => {
            add("Check", &told(way));
            add("Second agent, against it", objection.as_str());
            let reason = reason.as_ref().map_or(NO_ANSWER, |reason| reason.as_str());
            add("Agent that builds, for it", reason);
        }
        State::Changed {
            way,
            objection,
            reason,
        } => {
            add("New check, which nobody has read", &told(way));
            add("Second agent, against the old one", objection.as_str());
            if let Some(reason) = reason {
                add("Agent that builds", reason.as_str());
            }
        }
        _ => {}
    }
    lines.join("\n")
}

fn told(way: &Way) -> String {
    match way {
        Way::Test {
            shows,
            path: Some(path),
        } => format!("a test in {}: {}", path.as_str(), shows.as_str()),
        Way::Test { shows, path: None } => format!("a test: {}", shows.as_str()),
        Way::Run { name } => format!("the run {}", name.as_str()),
        Way::Look { at } => format!("you look at it: {}", at.as_str()),
    }
}

/// Else the words of an agent could look like a line of ours.
fn in_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
