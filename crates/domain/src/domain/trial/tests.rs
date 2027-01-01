//! A trial of a commit whose story has two criteria. All of it worked. Each test changes one
//! thing about it.

use super::*;
use crate::domain::review::{Decision, Reply};

const FROZEN: &str = "The page freezes after the second click.";

struct Case {
    commit: Sha,
    criteria: Vec<String>,
    earlier: Vec<TrialFinding>,
}

impl Case {
    fn new() -> Self {
        Self {
            commit: Sha("a1b2c3".into()),
            criteria: vec!["Visa works".into(), "Amex is refused".into()],
            earlier: Vec::new(),
        }
    }

    /// The trial after this one, of the next commit.
    fn after(trial: &TrialAnswer) -> Self {
        Self {
            commit: Sha(format!("{}+", trial.commit.0)),
            earlier: trial.findings.clone(),
            ..Self::new()
        }
    }

    fn read(&self, answer: &Value) -> Result<TrialAnswer, NoTrial> {
        let asked = AskedTrial {
            commit: &self.commit,
            criteria: &self.criteria,
            earlier: &self.earlier,
        };
        read_trial(answer, &asked)
    }

    fn trial(&self, answer: &Value) -> TrialAnswer {
        self.read(answer).expect("a trial")
    }
}

fn all_works() -> Value {
    json!({
        "criteria": [
            { "number": 1, "outcome": "works", "words": "The order was paid." },
            { "number": 2, "outcome": "works", "words": null },
        ],
        "findings": [],
        "earlier": [],
        "checked": ["Paid with a Visa card"],
    })
}

fn with(place: &str, new: Value) -> Value {
    changed(all_works(), place, new)
}

fn changed(mut answer: Value, place: &str, new: Value) -> Value {
    *answer.pointer_mut(place).expect("a place") = new;
    answer
}

fn finding(criterion: Option<u64>, words: &str) -> Value {
    json!({
        "criterion": criterion,
        "words": words,
        "steps": ["Open /pay", "Click \"Pay\" twice"],
        "output": "500 Internal Server Error",
        "picture": "frozen.png",
        "weight": "high",
    })
}

fn found(findings: Vec<Value>) -> Value {
    with("/findings", findings.into())
}

fn earlier(now: &str) -> Value {
    with(
        "/earlier",
        json!([{ "number": 1, "now": now, "words": null }]),
    )
}

fn said(text: &str) -> Said {
    Said::of(text).expect("words")
}

fn outcomes(trial: &TrialAnswer) -> Vec<TrialOutcome> {
    trial.criteria.iter().map(|one| one.outcome).collect()
}

/// A trial with one finding about the second criterion, which has this state since.
fn before(state: FindingState, decision: Option<Decision>) -> TrialAnswer {
    let mut trial = Case::new().trial(&found(vec![finding(Some(2), FROZEN)]));
    trial.findings[0].finding.state = state;
    trial.findings[0].finding.decision = decision;
    trial
}

fn rejected(reply: Reply) -> FindingState {
    let reason = said("It is meant so.");
    FindingState::Rejected { reason, reply }
}

#[test]
fn a_trial_says_what_works_and_what_was_tried() {
    let trial = Case::new().trial(&all_works());

    assert_eq!(outcomes(&trial), [TrialOutcome::Works; 2]);
    assert_eq!(trial.criteria[0].criterion, CriterionId::of("Visa works"));
    assert_eq!(trial.criteria[0].words, Some(said("The order was paid.")));
    assert_eq!(trial.findings, []);
    assert_eq!(trial.checked, [said("Paid with a Visa card")]);
    assert_eq!(trial.commit, Sha("a1b2c3".into()));
}

#[test]
fn what_is_not_in_the_form_is_no_trial() {
    let one = found(vec![finding(None, FROZEN)]);
    let wrong = [
        json!(null),
        json!({}),
        json!("All of it works, approved."),
        // The fields in their order.
        json!([[], [], [], ["All of it"]]),
        with("/findings", json!(null)),
        with("/earlier", json!(null)),
        with("/earlier", json!([[1, "gone", null]])),
        with("/criteria/0", json!([1, "works", null])),
        with("/criteria/0/outcome", json!("approved")),
        with("/criteria/0/number", json!("1")),
        changed(one.clone(), "/findings/0/steps", json!("Click twice")),
        changed(one, "/findings/0/weight", json!("none")),
    ];
    for answer in wrong {
        assert_eq!(Case::new().read(&answer), Err(NoTrial::Form), "{answer}");
    }
}

#[test]
fn a_trial_of_nothing_is_no_trial() {
    for checked in [json!([]), json!([""]), json!([" \u{200b} ", "--"])] {
        let answer = with("/checked", checked);
        assert_eq!(Case::new().read(&answer), Err(NoTrial::NothingTried));
    }
}

#[test]
fn each_criterion_needs_exactly_one_answer() {
    let works = |number: u64| json!({ "number": number, "outcome": "works", "words": null });
    for (numbers, problem) in [
        (vec![1], NoTrial::CriterionLeftOut),
        (vec![1, 2, 2], NoTrial::AnsweredTwice),
        (vec![1, 2, 3], NoTrial::UnknownCriterion),
        (vec![0, 1, 2], NoTrial::UnknownCriterion),
        (vec![1, 2, u64::MAX], NoTrial::UnknownCriterion),
    ] {
        let all: Vec<Value> = numbers.iter().map(|number| works(*number)).collect();
        let answer = with("/criteria", all.into());
        assert_eq!(Case::new().read(&answer), Err(problem), "{numbers:?}");
    }
}

#[test]
fn a_finding_says_how_to_see_it() {
    let trial = Case::new().trial(&found(vec![finding(None, FROZEN)]));

    let one = &trial.findings[0];
    assert_eq!(one.finding.words, said(FROZEN));
    assert_eq!(one.steps, [said("Open /pay"), said("Click \"Pay\" twice")]);
    assert_eq!(one.output, Some(said("500 Internal Server Error")));
    assert_eq!(one.picture.as_deref(), Some("frozen.png"));
    assert_eq!(one.finding.seen, trial.commit);
    assert!(one.finding.starts_round());
    assert!(one.finding.id.is_of_trial());
}

#[test]
fn a_finding_without_steps_does_not_count() {
    let one = found(vec![finding(None, FROZEN)]);
    for steps in [json!([]), json!([""]), json!(["  ", "--"])] {
        let answer = changed(one.clone(), "/findings/0/steps", steps);
        assert_eq!(Case::new().read(&answer), Err(NoTrial::NoSteps));
    }
    let endless = vec!["Click"; MOST_STEPS + 1];
    let answer = changed(one.clone(), "/findings/0/steps", json!(endless));
    assert_eq!(Case::new().read(&answer), Err(NoTrial::TooManySteps));
    let answer = changed(one, "/findings/0/words", json!(" "));
    assert_eq!(Case::new().read(&answer), Err(NoTrial::NoWords));
}

#[test]
fn a_criterion_fails_only_with_a_finding_that_shows_it() {
    let fails = with("/criteria/1/outcome", json!("fails"));
    assert_eq!(Case::new().read(&fails), Err(NoTrial::NoSteps));

    let other = changed(
        fails.clone(),
        "/findings",
        json!([finding(Some(1), FROZEN)]),
    );
    assert_eq!(Case::new().read(&other), Err(NoTrial::NoSteps));

    let shown = changed(fails, "/findings", json!([finding(Some(2), FROZEN)]));
    let trial = Case::new().trial(&shown);
    assert_eq!(outcomes(&trial), [TrialOutcome::Works, TrialOutcome::Fails]);
}

/// Otherwise the agent could say that all is fine and mention the fault beside it.
#[test]
fn a_finding_counts_more_than_a_criterion_that_works() {
    let mut small = finding(Some(2), FROZEN);
    small["weight"] = json!("low");
    let trial = Case::new().trial(&found(vec![small]));
    assert_eq!(outcomes(&trial), [TrialOutcome::Works, TrialOutcome::Fails]);
    assert!(trial.findings[0].finding.starts_round());
}

#[test]
fn not_tried_is_not_works() {
    let not_tried = with("/criteria/1/outcome", json!("not_tried"));
    assert_eq!(Case::new().read(&not_tried), Err(NoTrial::NoReason));

    let why = "It needs a real Amex card.";
    let trial = Case::new().trial(&changed(not_tried, "/criteria/1/words", json!(why)));
    assert_eq!(
        outcomes(&trial),
        [TrialOutcome::Works, TrialOutcome::NotTried]
    );
    assert_eq!(trial.criteria[1].words, Some(said(why)));
    assert_eq!(trial.findings, [], "that is no finding");
}

#[test]
fn a_small_finding_starts_no_round() {
    let mut small = finding(None, FROZEN);
    small["weight"] = json!("low");
    let trial = Case::new().trial(&found(vec![small]));
    assert!(!trial.findings[0].finding.starts_round());
}

#[test]
fn the_same_finding_twice_counts_once() {
    let mut small = finding(None, FROZEN);
    small["weight"] = json!("low");
    small["steps"] = json!(["Look at it"]);
    small["output"] = json!(null);
    small["picture"] = json!(null);
    let important = finding(None, FROZEN);
    for both in [
        vec![small.clone(), important.clone()],
        vec![important.clone(), small.clone()],
    ] {
        let trial = Case::new().trial(&found(both));
        assert_eq!(trial.findings.len(), 1);
        let one = &trial.findings[0];
        assert_eq!(one.finding.weight, Weight::High);
        assert_eq!(one.steps[0], said("Open /pay"));
        assert!(one.output.is_some());
        assert!(one.picture.is_some());
    }

    // Of two that matter as much, the one that shows more.
    small["weight"] = json!("high");
    let trial = Case::new().trial(&found(vec![small, important]));
    assert!(trial.findings[0].output.is_some());
}

/// Both could be shown, so the writer gets the one that says why it matters.
#[test]
fn of_the_same_finding_twice_the_one_that_shows_more_stays() {
    let change = |weight: &str, output: Value, picture: Value, step: &str| {
        let mut one = finding(None, FROZEN);
        one["weight"] = json!(weight);
        one["output"] = output;
        one["picture"] = picture;
        one["steps"] = json!([step]);
        one
    };
    let error = || json!("500 Internal Server Error");
    let important = change("high", Value::Null, Value::Null, "better");
    let small = change("low", error(), json!("frozen.png"), "worse");
    let pictured = change("high", error(), json!("frozen.png"), "better");
    let plain = change("high", error(), Value::Null, "worse");
    for (better, worse) in [(important, small), (pictured, plain)] {
        for both in [[better.clone(), worse.clone()], [worse, better]] {
            let trial = Case::new().trial(&found(both.to_vec()));
            assert_eq!(trial.findings.len(), 1);
            assert_eq!(trial.findings[0].steps, [said("better")]);
        }
    }
}

/// Their first words are the same, and only those are kept.
#[test]
fn findings_that_differ_late_are_two() {
    let long = "The page is slow. ".repeat(500);
    let both = ["first", "second"].map(|end| finding(None, &format!("{long}{end}")));
    let trial = Case::new().trial(&found(both.into()));
    let [one, other] = &trial.findings[..] else {
        panic!("two findings");
    };
    assert_eq!(one.finding.words, other.finding.words);
    assert_ne!(one.finding.id, other.finding.id);
}

#[test]
fn the_same_words_about_two_criteria_are_two_findings() {
    let both = [Some(1), Some(2), None].map(|criterion| finding(criterion, FROZEN));
    let trial = Case::new().trial(&found(both.into()));
    assert_eq!(trial.findings.len(), 3);
    assert_eq!(outcomes(&trial), [TrialOutcome::Fails; 2]);
}

#[test]
fn the_name_of_a_picture_leads_nowhere_else() {
    let one = found(vec![finding(None, FROZEN)]);
    let long = "a".repeat(LONGEST_PICTURE + 1);
    for name in [
        "../key.png",
        "/etc/passwd",
        ".env",
        "-rf",
        "a b.png",
        "",
        &long,
    ] {
        let answer = changed(one.clone(), "/findings/0/picture", json!(name));
        let trial = Case::new().trial(&answer);
        assert_eq!(trial.findings[0].picture, None, "{name}");
    }
}

#[test]
fn the_next_trial_says_what_became_of_a_finding() {
    let old = before(FindingState::Open, None);
    let next = Case::after(&old);

    let gone = next.trial(&earlier("gone"));
    assert_eq!(
        gone.findings[0].finding.state,
        FindingState::Gone { fixed: None }
    );
    assert_eq!(outcomes(&gone), [TrialOutcome::Works; 2]);

    // Whatever isn't surely gone still speaks against its criterion.
    for answer in [earlier("still_there"), earlier("unsure"), all_works()] {
        let trial = next.trial(&answer);
        let one = &trial.findings[0];
        assert!(one.finding.starts_round(), "{answer}");
        assert_eq!(one.steps, old.findings[0].steps, "{answer}");
        assert_eq!(
            outcomes(&trial),
            [TrialOutcome::Works, TrialOutcome::Fails],
            "{answer}"
        );
    }
}

#[test]
fn a_finding_that_is_found_again_keeps_its_id_and_gets_the_new_steps() {
    let old = before(FindingState::Fixed(Sha("d4e5f6".into())), None);
    let mut again = finding(Some(2), &format!("  {FROZEN}\n"));
    again["steps"] = json!(["Click once"]);
    let answer = changed(earlier("gone"), "/findings", json!([again]));

    let trial = Case::after(&old).trial(&answer);

    assert_eq!(trial.findings.len(), 1);
    let one = &trial.findings[0];
    assert_eq!(one.finding.id, old.findings[0].finding.id);
    assert_eq!(one.finding.state, FindingState::Open);
    assert_eq!(one.finding.seen, trial.commit);
    assert_eq!(one.steps, [said("Click once")]);
}

#[test]
fn the_next_trial_judges_what_the_writer_has_rejected() {
    let old = before(rejected(Reply::NotYet), None);
    let state = |word: &str| {
        let trial = Case::after(&old).trial(&earlier(word));
        trial.findings[0].finding.state.clone()
    };
    assert_eq!(state("gone"), rejected(Reply::Agrees));
    assert_eq!(state("still_there"), rejected(Reply::No));
    assert_eq!(state("unsure"), rejected(Reply::No));
}

#[test]
fn what_the_user_leaves_starts_nothing_any_more() {
    let no = Some(Decision::Rejects(said("Nobody does that.")));
    let old = before(FindingState::Open, no.clone());
    let still = changed(
        earlier("still_there"),
        "/criteria/1/outcome",
        json!("fails"),
    );

    let trial = Case::after(&old).trial(&still);

    let one = &trial.findings[0].finding;
    assert_eq!(one.decision, no);
    assert!(!one.starts_round());
    assert_eq!(trial.criteria[1].outcome, TrialOutcome::Fails);
}

#[test]
fn all_is_well_if_each_criterion_works_and_no_finding_stands() {
    let untried = with("/criteria/0/outcome", json!("not_tried"));
    let of_no_criterion = found(vec![finding(None, FROZEN)]);
    for (answer, is_well) in [
        (all_works(), true),
        (untried, false),
        (of_no_criterion, false),
    ] {
        let trial = Case::new().trial(&answer);
        assert_eq!(trial.is_all_well(), is_well, "{answer}");
    }

    let no = Some(Decision::Rejects(said("Nobody does that.")));
    let left = Case::after(&before(FindingState::Open, no));
    let still = changed(
        earlier("still_there"),
        "/criteria/1/outcome",
        json!("fails"),
    );
    assert!(!left.trial(&still).is_all_well());
    assert!(left.trial(&earlier("gone")).is_all_well());
}

/// What the user has said is only about that finding. Anything else that is wrong with the
/// criterion has to be shown, or the work would be clean with it.
#[test]
fn what_the_user_leaves_explains_no_other_failure() {
    let fails = |now: &str| changed(earlier(now), "/criteria/1/outcome", json!("fails"));
    let silent = with("/criteria/1/outcome", json!("fails"));
    let no = Some(Decision::Rejects(said("Nobody does that.")));
    let left = Case::after(&before(FindingState::Open, no.clone()));
    for answer in [fails("gone"), fails("unsure"), silent] {
        assert_eq!(left.read(&answer), Err(NoTrial::NoSteps), "{answer}");
    }

    let shown = changed(
        fails("gone"),
        "/findings",
        json!([finding(Some(2), FROZEN)]),
    );
    let trial = left.trial(&shown);
    assert_eq!(trial.findings[0].finding.decision, no);
    assert_eq!(trial.criteria[1].outcome, TrialOutcome::Fails);
}

/// Nobody has decided anything about it, so it explains nothing.
#[test]
fn a_finding_that_is_gone_explains_no_failure() {
    let old = before(FindingState::Open, None);
    let answer = changed(earlier("gone"), "/criteria/1/outcome", json!("fails"));
    assert_eq!(Case::after(&old).read(&answer), Err(NoTrial::NoSteps));
}

#[test]
fn nothing_is_gone_that_nobody_tried() {
    let mut answer = changed(earlier("gone"), "/criteria/1/outcome", json!("not_tried"));
    answer["criteria"][1]["words"] = json!("There was no time left.");
    let old = [
        FindingState::Open,
        rejected(Reply::NotYet),
        rejected(Reply::No),
    ];
    for state in old {
        let next = Case::after(&before(state.clone(), None));
        assert_eq!(next.read(&answer), Err(NoTrial::GoneUntried), "{state:?}");
    }

    // Nothing hangs on these any more.
    let no = Some(Decision::Rejects(said("Nobody does that.")));
    let settled = [
        before(FindingState::Gone { fixed: None }, None),
        before(rejected(Reply::Agrees), None),
        before(FindingState::Open, no),
    ];
    for old in settled {
        let trial = Case::after(&old).trial(&answer);
        assert_eq!(trial.criteria[1].outcome, TrialOutcome::NotTried);
    }
}

/// It is there all the same, so the word about the earlier one doesn't matter.
#[test]
fn a_finding_that_is_shown_again_needs_no_trial_of_its_criterion() {
    let mut answer = changed(earlier("gone"), "/criteria/1/outcome", json!("not_tried"));
    answer["criteria"][1]["words"] = json!("There was no time left.");
    answer["findings"] = json!([finding(Some(2), FROZEN)]);
    let trial = Case::after(&before(FindingState::Open, None)).trial(&answer);
    assert_eq!(trial.findings.len(), 1);
    assert_eq!(trial.findings[0].finding.state, FindingState::Open);
    assert_eq!(trial.criteria[1].outcome, TrialOutcome::Fails);
}

#[test]
fn a_finding_about_a_criterion_that_the_story_has_lost_can_be_gone() {
    let mut next = Case::after(&before(FindingState::Open, None));
    next.criteria.pop();
    let mut answer = earlier("gone");
    answer["criteria"].as_array_mut().expect("a list").pop();
    let trial = next.trial(&answer);
    let gone = FindingState::Gone { fixed: None };
    assert_eq!(trial.findings[0].finding.state, gone);
}

/// It is no refusal: some stories show nothing in an app, and those would wait for ever.
#[test]
fn a_trial_says_whether_any_criterion_was_tried() {
    let is_all_untried =
        |trial: &TrialAnswer| none_was_tried(trial.criteria.iter().map(|one| one.outcome));
    let mut answer = with("/criteria/1/outcome", json!("not_tried"));
    answer["criteria"][1]["words"] = json!("The page didn't load.");
    assert!(!is_all_untried(&Case::new().trial(&answer)));

    answer["criteria"][0]["outcome"] = json!("not_tried");
    assert!(is_all_untried(&Case::new().trial(&answer)));

    let without = Case {
        criteria: Vec::new(),
        ..Case::new()
    };
    let trial = without.trial(&with("/criteria", json!([])));
    assert!(!is_all_untried(&trial), "there was none to try");
}

#[test]
fn a_word_about_no_earlier_finding_is_no_trial() {
    assert_eq!(
        Case::new().read(&earlier("gone")),
        Err(NoTrial::UnknownFinding)
    );
    let old = before(FindingState::Open, None);
    let word = json!({ "number": 1, "now": "gone", "words": null });
    let twice = with("/earlier", json!([word, word]));
    assert_eq!(Case::after(&old).read(&twice), Err(NoTrial::AnsweredTwice));
}

#[test]
fn too_many_findings_are_counted() {
    let many = (0..MOST_FINDINGS + 2).map(|nth| {
        let mut one = finding(None, &format!("Fault {nth}"));
        one["weight"] = json!(if nth < 3 { "low" } else { "high" });
        one
    });
    let mut answer = found(many.collect());
    answer["checked"] = json!(vec!["Clicked"; MOST_CHECKED + 4]);

    let trial = Case::new().trial(&answer);

    assert_eq!(trial.findings.len(), MOST_FINDINGS);
    assert_eq!(trial.checked.len(), MOST_CHECKED);
    let left_out = TrialLeftOut {
        high: 0,
        low: 2,
        checked: 4,
    };
    assert_eq!(trial.left_out, left_out, "the small ones go first");

    let important = (0..MOST_FINDINGS + 2).map(|nth| finding(None, &format!("Fault {nth}")));
    let trial = Case::new().trial(&found(important.collect()));
    assert_eq!((trial.left_out.high, trial.left_out.low), (2, 0));
}

#[test]
fn a_saved_trial_can_be_read_again() {
    let trial = before(rejected(Reply::NotYet), Some(Decision::Wants));
    let saved = serde_json::to_string(&trial).expect("write");
    let read: TrialAnswer = serde_json::from_str(&saved).expect("read");
    assert_eq!(read, trial);
}

/// A program refuses a form that isn't strict, and our own reader has to take what fits it.
#[test]
fn the_form_asks_for_exactly_what_is_read() {
    let names = |value: &Value| {
        let mut names: Vec<String> = value.as_object().expect("parts").keys().cloned().collect();
        names.sort();
        names
    };
    let full = changed(
        earlier("gone"),
        "/findings",
        json!([finding(Some(1), FROZEN)]),
    );
    let form = shape();
    assert_eq!(names(&form["properties"]), names(&full));
    for list in ["criteria", "findings", "earlier"] {
        let item = &form["properties"][list]["items"];
        assert_eq!(names(&item["properties"]), names(&full[list][0]), "{list}");
        assert_eq!(item["additionalProperties"], json!(false), "{list}");
    }
}
