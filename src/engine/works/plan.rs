//! The step in which an agent only looks around and says what it would do.

use jiff::Timestamp;
use serde_json::{Value, json};

use super::outside::Reading;
use super::words::{CANNOT, cannot, refused};
use super::{found_places, noticed};
use crate::domain::agreed::checks_shape;
use crate::domain::work::{Step, StepEnd, Yield};
use crate::store::{StepLine, StepPart, StepResult};

const TASK: &str = "Make a plan for this story. You can only read now, and you build it in the \
    next step. Look at the code first, so that the plan fits into it. Your answer has:\n\
    - `steps`: what to do, one after the other, in short sentences.\n\
    - `tests`: what the tests will show, with at least one for each criterion of the story.\n\
    - `risks`: what can go wrong, and what you aren't sure of. The user reads it. It can be \
    empty.";

const CHECKS: &str = "- `checks`: how somebody can see later that each criterion in `criteria` is \
    met. You settle that now, before you build. Give exactly one entry for each of them, with its \
    `number`, and in `check`:";

/// What a check has in it.
pub(super) const FORM_OF_CHECK: &str = "\u{20} - `kind`: `test` for a test that runs by itself, \
    `run` for a run of a pipeline on the pull request, or `look` for something that only a person \
    can see in the app. Take `test` wherever a test can show it.\n\
    \u{20} - `what`: what the test shows, the name of the run, or where to look and what has to be \
    there. One or two short sentences. If people can see in several places what the \
    criterion asks for, a `test` or a `look` names each of them, such as a list and a page.\n\
    \u{20} - `path`: the file that the test will be in, from the root of the repo. `null` if it isn't \
    a test.";

const LEFT_OUT: &str = "\u{20} Name a check also for a criterion that the user doesn't want or has \
    changed. It is about the criterion as it is in the story, and you don't have to build it for \
    that. If a criterion is itself about tests, its check is these tests, also if they belong to \
    other criteria: say in `what` what they cover together, and give the file with most of them as \
    `path`.";

/// About a part that an earlier try can have had.
const NOT_ASKED: &str = "Only if you were asked for it before. Otherwise leave it out.";

/// Whether the answer has to name checks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Checks {
    /// An answer that has them all the same is no wrong one: the agent can repeat them from
    /// before.
    NotAsked,
    /// An answer that lacks most of them is none. If the user has said how to check one, an
    /// answer that lacks any is none.
    Whole,
    /// They are asked for, but an answer counts whatever it has there. The programs of the
    /// agents refuse one as a whole if a part has another form, and the plan would be lost.
    Any,
}

/// What to do, and the form of the answer.
pub(super) fn order(checks: Checks) -> (String, Value) {
    (task(checks), shape(checks))
}

fn task(checks: Checks) -> String {
    let checks = match checks {
        Checks::NotAsked => String::new(),
        // Without checks, no other agent looks at the plan and needs the places.
        Checks::Whole | Checks::Any => {
            let places = found_places::task(Step::Plan);
            format!("\n{CHECKS}\n{FORM_OF_CHECK}\n{LEFT_OUT}\n- {places}")
        }
    };
    format!("{TASK}{checks}\n- {}\n- {CANNOT}", noticed::task())
}

pub(super) fn shape(checks: Checks) -> Value {
    let list = json!({ "type": "array", "items": { "type": "string" } });
    let mut shape = json!({
        "type": "object",
        "properties": {
            "steps": list,
            "tests": list,
            "risks": list,
            "cannot": { "type": ["string", "null"] },
        },
        "required": ["steps", "tests", "risks", "cannot"],
        "additionalProperties": false,
    });
    match checks {
        Checks::NotAsked => {
            // The agent reads this form.
            let any = json!({ "description": NOT_ASKED });
            shape["properties"]["checks"] = any.clone();
            shape["properties"]["places"] = any;
        }
        Checks::Whole => {
            shape["properties"]["checks"] = checks_shape();
            shape["required"] = json!(["steps", "tests", "risks", "checks", "cannot"]);
        }
        Checks::Any => shape["properties"]["checks"] = json!({}),
    }
    let shape = noticed::with_part(shape);
    if checks == Checks::NotAsked {
        shape
    } else {
        found_places::with_part(shape, Step::Plan)
    }
}

/// Without the checks, which are read with the list that the agent got.
pub(super) fn read(answer: &Value) -> Reading {
    if let Some(why) = cannot(answer) {
        return Reading::GaveUp(why);
    }
    let steps = texts(&answer["steps"]);
    if steps.is_empty() {
        return refused("the agent gave no plan");
    }
    let list = |name: &str, lines: Vec<String>| {
        (!lines.is_empty()).then(|| format!("{name}\n{}", lines.join("\n")))
    };
    let steps = steps.iter().zip(1..);
    let steps = steps.map(|(step, number)| format!("{number}. {step}"));
    let points = |name: &str| {
        let texts = texts(&answer[name]);
        texts.iter().map(|text| format!("- {text}")).collect()
    };
    let parts = [
        list("Steps", steps.collect()),
        list("Tests", points("tests")),
        list("Risks", points("risks")),
    ];
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    Reading::Plan {
        text: parts.join("\n\n"),
        checks: None,
    }
}

fn texts(list: &Value) -> Vec<&str> {
    let texts = list.as_array().into_iter().flatten();
    let texts = texts.filter_map(Value::as_str).map(str::trim);
    texts.filter(|text| !text.is_empty()).collect()
}

/// The newest plan of a work, and when it was made.
pub(super) fn newest(steps: &[StepLine]) -> Option<(&str, Timestamp)> {
    steps.iter().rev().find_map(|line| match &line.part {
        StepPart::Ended {
            result: StepResult::Said(StepEnd::Done(Yield::Plan(text) | Yield::PlanWithChecks(text))),
            at,
            ..
        } => Some((text.as_str(), *at)),
        _ => None,
    })
}
