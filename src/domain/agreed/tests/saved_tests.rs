//! The saved form, which newer versions have to read.

use super::*;

/// If this fails, lists that are saved already can't be read any more. Then read the old form
/// too instead of changing the text here.
#[test]
fn saved_lists_stay_readable() {
    let saved = include_str!("saved_list.json");

    let list: Agreed = serde_json::from_str(saved).expect("readable");

    assert_eq!(list, sample());
    let text = serde_json::to_string_pretty(&list).expect("JSON");
    assert_eq!(text, saved.trim_end());
}

/// Has every state and every kind of check.
fn sample() -> Agreed {
    let secrets = || run("Secrets");
    let objection = || words("It never reads a log.");
    let disputed = |reason| State::Disputed {
        way: secrets(),
        objection: objection(),
        reason,
    };
    let states = [
        State::Open,
        State::NotProposed,
        State::Proposed(test("pays with a Visa card")),
        State::NotRead(secrets()),
        State::Objected {
            way: secrets(),
            objection: objection(),
        },
        disputed(Some(words("It does."))),
        disputed(None),
        changed(look("the log"), Some("This is clearer.")),
        changed(look("the log"), None),
        State::Settled(Way::test("pays", None).expect("a check")),
        State::ByUser(look("the button to pay")),
        State::Told {
            way: Some(secrets()),
            objection: Some(objection()),
        },
        State::Told {
            way: None,
            objection: None,
        },
        State::AsTold(look("the log")),
        State::Without,
    ];
    let points = states.into_iter().zip(1..).map(|(state, number)| Point {
        criterion: format!("Criterion {number}"),
        state,
    });
    Agreed {
        points: points.collect(),
        gone: vec![Point {
            criterion: LOOKS.into(),
            state: State::ByUser(look("the button")),
        }],
    }
}
