//! The forms of the answers, with the check that we do for `OpenCode`. It knows only some
//! words of JSON Schema, so a new one in a form has to be added there.

use serde_json::{Value, json};

use crate::agent::opencode_answer;
use crate::domain::Sha;
use crate::domain::agreed::{Agreed, objections_shape, read_checks, replies_shape};
use crate::domain::pr_text::KnownLogins;
use crate::domain::review::{AskedReview, read_review};
use crate::domain::samples::{noted, wish};
use crate::domain::trial::{self, AskedTrial, read_trial};
use crate::domain::work::{Answer, FindingId, Open, OrderId, Settled, read_answers};
use crate::engine::works::outside::Reading;
use crate::engine::works::plan::Checks;
use crate::engine::works::tests::team::story;
use crate::engine::works::{build, fix, plan, review};
use crate::ready::{read_answer, ready_job};

pub(super) fn check(answer: &Value, shape: &Value) -> Result<Value, String> {
    opencode_answer(&format!("Done.\n```json\n{answer:#}\n```"), shape)
}

pub(super) fn find(answer: &Value, shape: &Value) -> Option<Value> {
    check(answer, shape).ok()
}

#[test]
fn a_plan_of_opencode_is_read() {
    let shape = plan::shape(Checks::NotAsked);
    let good = json!({"steps": ["a"], "tests": ["b"], "risks": [], "cannot": null});
    let stuck = json!({"steps": [], "tests": [], "risks": [], "cannot": "No."});
    for answer in [&good, &stuck] {
        assert_eq!(find(answer, &shape).as_ref(), Some(answer));
    }
    assert!(matches!(plan::read(&good), Reading::Plan { .. }));
    assert!(matches!(plan::read(&stuck), Reading::GaveUp(_)));

    for bad in [
        json!({"steps": ["a"], "tests": ["b"], "cannot": null}),
        json!({"steps": 1, "tests": [], "risks": [], "cannot": null}),
        json!({"steps": [1], "tests": [], "risks": [], "cannot": null}),
        json!({"steps": [], "tests": [], "risks": [], "cannot": false}),
        json!({"steps": [], "tests": [], "risks": [], "cannot": null, "more": 1}),
        json!({"cannot": null}),
    ] {
        assert_eq!(find(&bad, &shape), None, "{bad}");
    }
}

#[test]
fn a_plan_of_opencode_with_checks_is_read() {
    let shape = plan::shape(Checks::Whole);
    let check = |kind: &str, path: Value| json!({ "kind": kind, "what": "a", "path": path });
    let with = |checks: Value| json!({"steps": ["a"], "tests": [], "risks": [], "checks": checks, "cannot": null});
    let good = with(json!([
        { "number": 1, "check": check("test", json!("tests/pay.rs")) },
        { "number": 2, "check": check("run", Value::Null) },
        { "number": 3, "check": check("look", Value::Null) },
    ]));
    let list = Agreed::of(&["a", "b", "c"].map(String::from));
    assert_eq!(find(&good, &shape).as_ref(), Some(&good));
    assert!(read_checks(&good["checks"], &list).is_ok());
    // A missing path counts as null.
    let no_path = with(json!([{ "number": 1, "check": { "kind": "look", "what": "a" } }]));
    let found = find(&no_path, &shape).expect("an answer");
    assert_eq!(found["checks"][0]["check"]["path"], Value::Null);

    for bad in [
        json!({"steps": ["a"], "tests": [], "risks": [], "cannot": null}),
        with(json!("a")),
        with(json!([{ "number": "1", "check": check("look", Value::Null) }])),
        with(json!([{ "number": 1, "check": check("guess", Value::Null) }])),
        with(json!([{ "number": 1, "check": null }])),
        with(json!([{ "check": check("look", Value::Null) }])),
    ] {
        assert_eq!(find(&bad, &shape), None, "{bad}");
    }
}

#[test]
fn what_opencode_says_after_building_is_read() {
    let shape = build::shape(false);
    let text = json!({"title": "Add a form", "summary": "It has one.", "sections": []});
    let built = json!({"pull_request": text, "cannot": null});
    let stuck = json!({"pull_request": text, "cannot": "The tests need a server."});
    for answer in [&built, &stuck] {
        assert_eq!(find(answer, &shape).as_ref(), Some(answer));
    }
    assert!(matches!(build::read(&built, &[]), Reading::Built(_)));
    assert!(matches!(build::read(&stuck, &[]), Reading::GaveUp(_)));

    for bad in [
        json!({}),
        json!({"cannot": null}),
        json!({"pull_request": {"title": "Add a form"}, "cannot": null}),
        json!({"pull_request": text, "cannot": 1}),
        json!({"pull_request": text, "cannot": null, "steps": []}),
    ] {
        assert_eq!(find(&bad, &shape), None, "{bad}");
    }
}

#[test]
fn what_opencode_says_about_notes_after_building_is_read() {
    let shape = build::shape(true);
    let text = json!({"title": "Add a form", "summary": "It has one.", "sections": []});
    let with = |answers: Value| json!({"answers": answers, "pull_request": text, "cannot": null});
    let good = with(json!([{ "number": 1, "how": "rejected", "reason": "It is used." }]));
    assert_eq!(find(&good, &shape).as_ref(), Some(&good));
    let without = json!({"pull_request": text, "cannot": null});
    assert_eq!(find(&without, &shape), None);

    let id = OrderId(4);
    let point = Open::Noted { id, note: noted() };
    let told = [wish(), point.clone()];
    let Reading::Built(built) = build::read(&good, &told) else {
        panic!("it was built");
    };
    let how = Settled::Rejected("It is used.".into());
    assert_eq!(built.answers, [Answer { point, how }]);
    // The agent would be asked again, and what it did to the files stays.
    let unknown = with(json!([{ "number": 2, "how": "fixed", "reason": null }]));
    assert!(matches!(build::read(&without, &told), Reading::WrongForm(why) if why.again));
    assert!(matches!(build::read(&unknown, &told), Reading::WrongForm(why) if why.again));
}

#[test]
fn what_opencode_says_after_a_fix_is_read() {
    let shape = fix::shape();
    let text = json!({"title": "Add a form", "summary": "It has one.", "sections": []});
    let answer = |number: Value, how: &str, reason: Value| {
        let one = json!({ "number": number, "how": how, "reason": reason });
        json!({ "answers": [one], "pull_request": text, "cannot": null })
    };
    let asked = [Open::Finding(FindingId("f".into()))];
    let settled = |answer: &Value| read_answers(answer, &asked, &[]).map(|_| ());
    let fixed = answer(json!(1), "fixed", Value::Null);
    let rejected = answer(json!(1), "rejected", json!("Nobody pays in yen."));
    let nothing = json!({ "answers": [], "pull_request": text, "cannot": null });
    let stuck = json!({ "answers": [], "pull_request": text, "cannot": "Which yen?" });
    for answer in [&fixed, &rejected, &nothing, &stuck] {
        assert_eq!(find(answer, &shape).as_ref(), Some(answer));
        assert_eq!(settled(answer), Ok(()));
    }

    for bad in [
        json!({ "pull_request": text, "cannot": null }),
        json!({ "answers": [], "cannot": null }),
        json!({ "answers": [], "pull_request": text }),
        json!({ "answers": {}, "pull_request": text, "cannot": null }),
        answer(json!("1"), "fixed", Value::Null),
        answer(json!(1), "ignored", Value::Null),
    ] {
        assert_eq!(find(&bad, &shape), None, "{bad}");
    }
    let no_reason = json!({ "answers": [{ "number": 1, "how": "fixed" }], "pull_request": text, "cannot": null });
    assert!(find(&no_reason, &shape).is_some());
}

#[test]
fn what_opencode_says_about_a_story_is_read() {
    let job = ready_job(&story(), None, &KnownLogins::none());
    let shape = job.shape.schema();
    let ready = json!({"readiness": "ready", "reason": "", "parts": [], "questions": []});
    let unclear = json!({
        "readiness": "unclear", "reason": "Who?", "parts": ["a"], "questions": ["Who pays?"],
    });
    for answer in [&ready, &unclear] {
        assert_eq!(find(answer, &shape).as_ref(), Some(answer));
        assert!(read_answer(answer).is_ok());
    }

    for bad in [
        json!({}),
        json!({"readiness": "ready"}),
        json!({"readiness": 1, "reason": "", "parts": [], "questions": []}),
        json!({"readiness": "ready", "reason": null, "parts": [], "questions": []}),
        json!({"readiness": "ready", "reason": "", "parts": 1, "questions": []}),
        json!({"readiness": "ready", "reason": "", "parts": [], "questions": [], "more": 1}),
    ] {
        assert_eq!(find(&bad, &shape), None, "{bad}");
    }
}

#[test]
fn a_review_of_opencode_is_read() {
    let shape = review::shape();
    let commit = Sha("a1".into());
    let asked = AskedReview {
        commit: &commit,
        criteria: &["Visa works".into()],
        has_description: true,
        changes: &[],
        earlier: &[],
    };
    let proof = json!({ "kind": "test", "path": "src/pay.rs", "line": null, "name": "pays" });
    let good = json!({
        "criteria": [
            { "number": 1, "answer": "met", "words": "The form takes one", "proof": proof },
        ],
        "description": "fits",
        "findings": [{
            "about": "code",
            "criterion": null,
            "path": "src/pay.rs",
            "line": 2,
            "words": "It forgets yen",
            "weight": "high",
        }],
        "earlier": [{ "number": 1, "now": "gone", "line": null, "words": "Yen work" }],
        "checked": ["The form"],
    });
    let with = |part: &str, value: Value| {
        let mut answer = good.clone();
        answer[part] = value;
        answer
    };
    let empty = with("findings", json!([]));
    let first = with("earlier", json!([]));
    for answer in [&good, &empty, &first] {
        assert_eq!(find(answer, &shape).as_ref(), Some(answer));
    }
    let review = read_review(&first, &asked).expect("a review");
    assert_eq!(review.findings.len(), 1);

    for bad in [
        with("checked", json!(1)),
        with("description", json!("maybe")),
        with("findings", json!([{ "words": "It forgets yen" }])),
        with("more", json!(1)),
        json!({ "findings": [] }),
    ] {
        assert_eq!(find(&bad, &shape), None, "{bad}");
    }
}

/// An outcome or a weight that we don't know would be guessed at otherwise.
#[test]
fn what_opencode_says_about_a_trial_is_read() {
    let shape = trial::shape();
    let answer = |outcome: &str, weight: &str| {
        let finding = json!({
            "criterion": 1, "words": "Nothing happens.", "steps": ["Press Pay"],
            "output": null, "picture": null, "weight": weight,
        });
        json!({
            "criteria": [{ "number": 1, "outcome": outcome, "words": "I pressed Pay." }],
            "findings": [finding], "earlier": [], "checked": ["The button"],
        })
    };
    let good = answer("fails", "high");
    assert_eq!(find(&good, &shape).as_ref(), Some(&good));
    let asked = AskedTrial {
        commit: &Sha("c0".into()),
        criteria: &["Pay".into()],
        earlier: &[],
    };
    assert!(read_trial(&good, &asked).is_ok());

    let without = |name: &str| {
        let mut answer = good.clone();
        answer.as_object_mut().expect("an answer").remove(name);
        answer
    };
    for bad in [
        answer("perhaps", "high"),
        answer("fails", "medium"),
        without("criteria"),
        without("findings"),
        without("earlier"),
        without("checked"),
    ] {
        assert_eq!(find(&bad, &shape), None, "{bad}");
    }
}

/// The agent repeats what it was asked for before, so a late plan keeps its checks.
#[test]
fn a_plan_that_is_not_asked_for_checks_keeps_those_that_it_has() {
    use crate::engine::works::agreed::{TRIES, read_plan};

    let shape = plan::shape(Checks::NotAsked);
    let check = json!({ "kind": "look", "what": "a", "path": null });
    let entries = json!([{ "number": 1, "check": check }, { "number": 2, "check": check }]);
    let with = |checks: Value| json!({"steps": ["a"], "tests": [], "risks": [], "checks": checks, "cannot": null});
    let list = Agreed::of(&["a", "b"].map(String::from));
    let late = TRIES + 1;

    let good = with(entries);
    let places = json!([{ "file": "src/a.rs", "from": null, "to": null, "why": "x" }]);
    for answer in [good.clone(), with(json!("a")), with(json!(5))] {
        assert_eq!(find(&answer, &shape).as_ref(), Some(&answer));
    }
    let mut answer = good.clone();
    answer["places"] = places;
    assert_eq!(find(&answer, &shape).as_ref(), Some(&answer));
    let mut unknown = good.clone();
    unknown["more"] = json!(1);
    assert_eq!(find(&unknown, &shape), None);

    let first = read_plan(1, Some(&list), &good);
    assert!(matches!(
        first,
        Reading::Plan {
            checks: Some(_),
            ..
        }
    ));
    assert!(first == read_plan(late, Some(&list), &good));

    let nothing = json!({"steps": ["a"], "tests": [], "risks": [], "cannot": null});
    let wrong = with(json!([{ "number": 1, "check": "x" }]));
    let gone = read_plan(late, Some(&list), &nothing);
    assert!(matches!(
        gone,
        Reading::Plan {
            checks: Some(_),
            ..
        }
    ));
    assert!(gone != first);
    let bad = read_plan(late, Some(&list), &wrong);
    assert!(matches!(
        bad,
        Reading::Plan {
            checks: Some(_),
            ..
        }
    ));
    assert!(bad != first);
}

/// What an agent has noticed is never worth another try, whatever its form is.
#[test]
fn an_answer_of_opencode_counts_whatever_it_has_noticed() {
    let text = json!({"title": "Add a form", "summary": "It has one.", "sections": []});
    let review = json!({
        "criteria": [], "description": "fits", "findings": [], "earlier": [], "checked": [],
    });
    let answers = [
        (
            plan::shape(Checks::NotAsked),
            json!({"steps": ["a"], "tests": [], "risks": [], "cannot": null}),
        ),
        (
            plan::shape(Checks::Whole),
            json!({"steps": ["a"], "tests": [], "risks": [], "checks": [], "cannot": null}),
        ),
        (
            build::shape(false),
            json!({"pull_request": text, "cannot": null}),
        ),
        (
            build::shape(true),
            json!({"answers": [], "pull_request": text, "cannot": null}),
        ),
        (
            fix::shape(),
            json!({"answers": [], "pull_request": text, "cannot": null}),
        ),
        (review::shape(), review),
    ];
    let good = json!([{ "file": "src/pay.rs", "line": 1, "what": "a", "why": "b" }]);
    for (shape, answer) in answers {
        assert_eq!(find(&answer, &shape).as_ref(), Some(&answer), "{shape}");
        for noticed in [good.clone(), json!([]), json!([{ "what": 1 }]), json!("a")] {
            let mut answer = answer.clone();
            answer["noticed"] = noticed;
            assert_eq!(find(&answer, &shape).as_ref(), Some(&answer), "{shape}");
        }
        // The program that checks the form shows the agent what is wanted.
        let wanted = &shape["properties"]["noticed"]["anyOf"][0];
        assert_eq!(*wanted, crate::domain::noticed::shape());
    }
}

#[tokio::test(start_paused = true)]
async fn form_guidance_survives_rejection_and_settles_after_a_valid_fix() {
    use super::review_tests::{finds_nothing, jobs, office};
    use super::{Hold, Need, Open, Phase, Step, Turn, Wish};

    for validate_in_agent in [false, true] {
        let bad = || {
            let malformed = Turn::answers(json!({}));
            if validate_in_agent {
                malformed.with_checked_form()
            } else {
                malformed
            }
        };
        let turns = [finds_nothing(), bad(), bad(), bad(), bad(), Turn::fixes("")];
        let (stage, id) = office(turns).await;
        stage.until_phase(id, Phase::Clean).await;
        stage.wish(id, Wish::SendBack("Use a list".into())).await;
        stage.until_held(id).await;
        assert!(!stage.saved(id).work.answer_retries.is_empty());

        stage
            .wish(id, Wish::SendBack("Include the required fields".into()))
            .await;
        stage.until_step(id, Step::Fix).await;
        let hold = stage.until_held(id).await;
        assert!(matches!(hold, Hold::Needs(Need::NoProgress { open, .. })
            if matches!(open.as_slice(), [Open::Wish { text, .. }] if text == "Use a list")));

        assert!(stage.saved(id).work.answer_retries.is_empty());
        let jobs = jobs(&stage);
        let guidance = json!(["Include the required fields"]);
        for job in &jobs[jobs.len() - 2..] {
            assert_eq!(job.data["answer_guidance"], guidance);
            assert_eq!(job.data["orders"], json!(["Use a list"]));
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_valid_build_settles_form_guidance_without_a_file_change() {
    use super::review_tests::{jobs, plan};
    use super::{Stage, Step, Team, Turn, Wish, new_work, settings};

    let bad = || Turn::answers(json!({}));
    let turns = [Turn::plans(), bad(), bad(), bad(), Turn::builds("")];
    let stage = Stage::with_team(plan(), settings(), Some(Team::new(turns)));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until_held(id).await;
    assert!(!stage.saved(id).work.answer_retries.is_empty());
    let files = || stage.world.truth().folders["feat/pay-1"].files.clone();
    let before = files();

    stage
        .wish(id, Wish::SendBack("Include the required fields".into()))
        .await;
    stage.until_step(id, Step::Build).await;
    stage
        .until(id, "guidance settled", |state| {
            state.saved.work.answer_retries.is_empty()
        })
        .await;
    assert_eq!(files(), before);
    assert_eq!(
        jobs(&stage)[4].data["answer_guidance"],
        json!(["Include the required fields"])
    );
}

/// Where null would mean a success or a yes, a missing part is no answer. Anywhere else it is null.
#[test]
fn only_a_marked_part_is_an_error_if_opencode_finds_it_missing() {
    let text = json!({"title": "Add a form", "summary": "It has one.", "sections": []});
    let without = |answer: &Value, name: &str| {
        let mut answer = answer.clone();
        answer.as_object_mut().expect("an answer").remove(name);
        answer
    };
    for (shape, answer) in [
        (
            build::shape(false),
            json!({"pull_request": text, "cannot": null}),
        ),
        (
            build::shape(true),
            json!({"answers": [], "pull_request": text, "cannot": null}),
        ),
        (
            fix::shape(),
            json!({"answers": [], "pull_request": text, "cannot": null}),
        ),
    ] {
        assert_eq!(find(&answer, &shape).as_ref(), Some(&answer));
        assert_eq!(find(&without(&answer, "cannot"), &shape), None, "{answer}");
    }

    let list = json!([{ "number": 1, "objection": null }]);
    let shape = json!({"type": "object", "properties": { "checks": objections_shape() }});
    let answer = json!({ "checks": list });
    assert_eq!(find(&answer, &shape).as_ref(), Some(&answer));
    let missing = json!({ "checks": [{ "number": 1 }] });
    assert_eq!(find(&missing, &shape), None);
    let shape = json!({"type": "object", "properties": { "checks": replies_shape() }});
    let reply = json!({ "checks": [{ "number": 1, "check": null, "reason": null }] });
    assert_eq!(find(&reply, &shape).as_ref(), Some(&reply));
    let missing = json!({ "checks": [{ "number": 1, "reason": null }] });
    assert_eq!(find(&missing, &shape), None);

    for checks in [Checks::NotAsked, Checks::Whole] {
        let shape = plan::shape(checks);
        let mut answer = json!({"steps": ["a"], "tests": [], "risks": [], "cannot": null});
        if checks == Checks::Whole {
            answer["checks"] = json!([]);
        }
        let found = find(&without(&answer, "cannot"), &shape);
        assert_eq!(found.as_ref(), Some(&answer));
        assert!(matches!(plan::read(&answer), Reading::Plan { .. }));
    }
}
