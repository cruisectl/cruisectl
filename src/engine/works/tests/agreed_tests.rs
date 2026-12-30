//! The checks that the plan names for the criteria of its story.

use serde_json::{Value, json};

use super::draft_tests::with_message;
use super::readiness_tests::unclear;
use super::*;
use crate::domain::agreed::{Agreed, State, Way};
use crate::domain::proof::CriterionId;
use crate::domain::samples::key_edge;

pub(super) const VISA: &str = "Visa works";
pub(super) const AMEX: &str = "Amex works";
pub(super) const YEN: &str = "Yen work";

pub(super) async fn office(
    criteria: &[&str],
    turns: impl IntoIterator<Item = Turn>,
) -> (Stage, Arc<Team>, WorkId) {
    let team = Team::new(turns);
    team.change_story(|story| story.criteria = texts(criteria));
    let stage = Stage::with_team(
        with_message("PAY-1 Pay by card"),
        settings(),
        Some(team.clone()),
    );
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    (stage, team, id)
}

pub(super) fn texts(criteria: &[&str]) -> Vec<String> {
    criteria.iter().map(|text| (*text).into()).collect()
}

fn asks() -> Turn {
    Turn::answers(json!({
        "steps": [], "tests": [], "risks": [], "checks": [], "cannot": "Which cards?",
    }))
}

/// Names something to look at for this number.
pub(super) fn look(number: usize, what: &str) -> Value {
    json!({ "number": number, "check": { "kind": "look", "what": what, "path": null } })
}

/// The one who reviews has nothing against it.
fn settled(what: &str) -> State {
    State::Settled(Way::look(what).expect("a check"))
}

pub(super) fn by_user(what: &str) -> State {
    State::ByUser(Way::look(what).expect("a check"))
}

/// The note with the list, if there is one.
pub(super) fn note(stage: &Stage, id: WorkId) -> Option<Note> {
    let store = stage.store.lock().expect("the store");
    let notes = store.notes(NoteKind::Proof, id).expect("load").items;
    notes.into_iter().find(|note| note.id == "agreed-checks")
}

pub(super) fn save(stage: &Stage, id: WorkId, note: Note) {
    let mut store = stage.store.lock().expect("the store");
    store
        .save_notes(NoteKind::Proof, id, &[note])
        .expect("save");
}

pub(super) fn note_of(list: &Agreed) -> Note {
    Note {
        id: "agreed-checks".into(),
        version: 1,
        json: json!(list),
    }
}

/// Each criterion of the saved list with its state.
pub(super) fn list(stage: &Stage, id: WorkId) -> Vec<(String, State)> {
    let note = note(stage, id).expect("a list");
    assert_eq!(note.version, 1);
    let list: Agreed = serde_json::from_value(note.json).expect("a list");
    let points = list.points().iter();
    let points = points.map(|point| (point.criterion().into(), point.state().clone()));
    points.collect()
}

/// The numbers and the texts that the agent was asked about.
fn asked(job: &StepJob) -> Value {
    job.data["criteria"].clone()
}

fn is_asked(job: &StepJob) -> bool {
    let shape = job.shape.as_ref().expect("a shape");
    let is_in = [
        job.data.get("criteria").is_some(),
        job.instructions.contains("- `checks`: "),
        job.instructions.contains("- `criteria`: "),
        // The form always takes them, but it says so if nobody asks for them.
        shape["properties"]
            .get("checks")
            .is_some_and(|checks| checks.get("description").is_none()),
    ];
    assert!(
        is_in.iter().all(|is| *is == is_in[0]),
        "only a part of it: {is_in:?}"
    );
    is_in[0]
}

/// The user is asked about the checks, and wants to go on without them.
async fn go_on_without(stage: &Stage, id: WorkId, expected: impl Fn(&Need) -> bool) {
    let hold = stage.until_held(id).await;
    assert!(
        matches!(&hold, Hold::Needs(need) if expected(need)),
        "{hold:?}"
    );
    stage.wish(id, Wish::Go).await;
}

/// The work goes on before that, so the question is another one than the last.
async fn go_on_after_unread(stage: &Stage, id: WorkId) {
    let unread = Some(Hold::Needs(Need::ChecksUnread));
    let is_there = |state: &WorkState| state.saved.work.hold == unread;
    stage.until(id, "unread", is_there).await;
    stage.wish(id, Wish::Go).await;
}

fn is_open(need: &Need) -> bool {
    matches!(need, Need::ChecksOpen(_))
}

pub(super) async fn until_built(stage: &Stage, id: WorkId) {
    let is_built = |state: &WorkState| state.saved.work.pushed.is_some();
    stage.until(id, "pushed", is_built).await;
}

#[tokio::test(start_paused = true)]
async fn the_plan_names_a_check_for_each_criterion() {
    let checks = json!([
        { "number": 2, "check": { "kind": "run", "what": "Payments", "path": null } },
        { "number": 1, "check": {
            "kind": "test", "what": "The form takes a Visa card", "path": "tests/pay.rs",
        } },
    ]);
    let turns = [Turn::plans_with(checks), Turn::builds("+form")];
    let (stage, team, id) = office(&[VISA, AMEX], turns).await;
    until_built(&stage, id).await;

    let jobs = team.jobs();
    assert_eq!(jobs.len(), 2);
    assert!(is_asked(&jobs[0]));
    let expected = json!([{ "number": 1, "text": VISA }, { "number": 2, "text": AMEX }]);
    assert_eq!(asked(&jobs[0]), expected);
    assert!(!is_asked(&jobs[1]));
    // The user can have told the agent to leave one out, and its answer needs that one too.
    let also = "also for a criterion that the user doesn't want";
    assert!(jobs[0].instructions.contains(also));
    let test = Way::test("The form takes a Visa card", Some("tests/pay.rs"));
    let run = Way::run("Payments");
    let settled = |way: Result<Way, _>| State::Settled(way.expect("a check"));
    assert_eq!(
        list(&stage, id),
        [(VISA.into(), settled(test)), (AMEX.into(), settled(run))]
    );
}

/// The text of a story comes from others, so it is only in the data.
#[tokio::test(start_paused = true)]
async fn a_criterion_is_never_an_instruction() {
    let checks = json!([look(1, "The form"), look(2, "The form")]);
    let (stage, team, id) = office(
        &[VISA, AMEX],
        [Turn::plans_with(checks), Turn::builds("+form")],
    )
    .await;
    until_built(&stage, id).await;

    for criterion in [VISA, AMEX] {
        assert!(!team.jobs()[0].instructions.contains(criterion));
    }
}

/// A plan is the most expensive answer before the build.
#[tokio::test(start_paused = true)]
async fn a_plan_that_leaves_one_out_keeps_the_others() {
    let turns = [
        Turn::plans_with(json!([look(1, "The form")])),
        Turn::builds("+form"),
    ];
    let (stage, team, id) = office(&[VISA, AMEX], turns).await;
    let hold = stage.until_held(id).await;

    let shown = hold.unsaid();
    let Hold::Needs(need @ Need::ChecksOpen(_)) = hold else {
        panic!("a question")
    };
    assert_eq!(team.jobs().len(), 1);
    let words = need.to_string();
    assert!(words.contains("how to check 1 criterion."), "{words}");
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(shown[0].contains(AMEX), "{shown:?}");
    assert_eq!(stage.work(id).counts.failed, 0);

    stage.wish(id, Wish::Go).await;
    until_built(&stage, id).await;
    assert_eq!(
        list(&stage, id),
        [
            (VISA.into(), settled("The form")),
            (AMEX.into(), State::Without)
        ]
    );
    let build = &team.jobs()[1];
    assert_eq!(build.data["agreed"][0]["check"]["what"], "The form");
    assert_eq!(build.data["agreed"][1]["check"], json!(null));
}

#[tokio::test(start_paused = true)]
async fn a_plan_without_a_good_check_is_asked_for_once_more() {
    let whole = json!([look(1, "The form"), look(2, "The list")]);
    let turns = [
        Turn::plans_with(json!([look(1, " ")])),
        Turn::plans_with(whole),
        Turn::builds("+form"),
    ];
    let (stage, team, id) = office(&[VISA, AMEX], turns).await;
    let has_failed = |state: &WorkState| state.saved.work.counts.failed == 1;
    stage.until(id, "failed once", has_failed).await;
    assert_eq!(note(&stage, id), None);
    until_built(&stage, id).await;

    let jobs = team.jobs();
    assert_eq!(jobs.len(), 3);
    assert_eq!(asked(&jobs[1]), asked(&jobs[0]));
    assert!(is_asked(&jobs[1]));
    assert_eq!(
        list(&stage, id),
        [
            (VISA.into(), settled("The form")),
            (AMEX.into(), settled("The list"))
        ]
    );
}

/// The user would have to decide about all the others.
#[tokio::test(start_paused = true)]
async fn a_plan_that_lacks_most_checks_is_asked_for_once_more() {
    let one = || Turn::plans_with(json!([look(1, "The form")]));
    let (stage, team, id) = office(&[VISA, AMEX, YEN], [one(), one()]).await;
    let hold = stage.until_held(id).await;

    assert_eq!(team.jobs().len(), 2);
    assert_eq!(hold.unsaid().len(), 2, "{hold:?}");
    assert_eq!(
        list(&stage, id),
        [
            (VISA.into(), settled("The form")),
            (AMEX.into(), State::NotProposed),
            (YEN.into(), State::NotProposed),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_plan_that_leaves_out_what_the_user_has_said_is_asked_for_once_more() {
    let as_told = |what: &str| State::AsTold(Way::look(what).expect("a check"));
    let whole = json!([look(2, "The list"), look(3, "The yen")]);
    for (second, states) in [
        (whole, [as_told("The list"), as_told("The yen")]),
        (
            json!([look(2, "The list")]),
            [State::NotProposed, State::NotProposed],
        ),
    ] {
        let turns = [
            Turn::plans_with(json!([look(1, "The form")])),
            Turn::plans_with(json!([look(1, "The form")])),
            Turn::plans_with(json!([look(2, "The list")])),
            Turn::plans_with(second),
            Turn::builds("+form"),
        ];
        let (stage, team, id) = office(&[VISA, AMEX, YEN], turns).await;
        stage.until_held(id).await;
        let words = "Amex: look at the list. Yen: look at the yen";
        stage.wish(id, Wish::SendBack(words.into())).await;
        if states.contains(&State::NotProposed) {
            stage.until_held(id).await;
            assert_eq!(team.jobs().len(), 4);
        } else {
            until_built(&stage, id).await;
            assert_eq!(team.jobs().len(), 5);
        }

        let [amex, yen] = states;
        let expected = [
            (VISA.into(), settled("The form")),
            (AMEX.into(), amex),
            (YEN.into(), yen),
        ];
        assert_eq!(list(&stage, id), expected);
    }
}

/// An agent leaves it out otherwise, since it has nothing of its own to test.
#[tokio::test(start_paused = true)]
async fn both_agents_know_what_to_do_about_a_criterion_about_tests() {
    let checks = json!([look(1, "The form"), look(2, "The form")]);
    let turns = [Turn::plans_with(checks), Turn::builds("+form")];
    let (stage, team, id) = office(&[VISA, "Tests cover Visa"], turns).await;
    until_built(&stage, id).await;

    let about = "If a criterion is itself about tests";
    assert!(team.jobs()[0].instructions.contains(about));
    assert!(!team.jobs()[1].instructions.contains(about));
    assert!(team.judge_jobs()[0].instructions.contains(about));
}

/// A test of one screen says nothing about the others. Each objection costs a step, so there is
/// none if another check covers the place.
#[tokio::test(start_paused = true)]
async fn a_check_is_about_each_place_that_its_criterion_is_about() {
    let checks = json!([look(1, "The form"), look(2, "The list")]);
    let turns = [Turn::plans_with(checks), Turn::builds("+form")];
    let (stage, team, id) = office(&[VISA, AMEX], turns).await;
    until_built(&stage, id).await;

    let [plan, build] = [0, 1].map(|number| team.jobs()[number].instructions.clone());
    let judge = &team.judge_jobs()[0].instructions;
    let several = "If people can see in several places what the criterion asks for";
    assert!(plan.contains(several));
    assert!(!build.contains(several));
    assert!(judge.contains("a place that its criterion is about and that no other check covers"));
}

/// The plan itself is fine, and only the user can say more about the checks.
#[tokio::test(start_paused = true)]
async fn after_the_second_bad_answer_the_plan_counts_without_its_checks() {
    for bad in [json!([]), json!(null), json!([look(1, "a"), look(1, "b")])] {
        let turns = [
            Turn::plans_with(bad.clone()),
            Turn::plans_with(bad.clone()),
            Turn::builds("+form"),
        ];
        let (stage, team, id) = office(&[VISA, AMEX], turns).await;
        go_on_without(&stage, id, is_open).await;
        until_built(&stage, id).await;

        let jobs = team.jobs();
        assert_eq!(jobs.len(), 3);
        assert_eq!(jobs[2].data.get("agreed"), None);
        let plan = jobs[2].data["plan"].as_str().expect("a plan");
        assert!(plan.contains("Add a form"), "{plan}");
        assert_eq!(
            list(&stage, id),
            [(VISA.into(), State::Without), (AMEX.into(), State::Without)]
        );
    }
}

#[tokio::test(start_paused = true)]
async fn checks_without_a_path_cost_no_other_try() {
    let check =
        |number: u64| json!({ "number": number, "check": { "kind": "look", "what": "The form" } });
    let plan = Turn::plans_with(json!([check(1), check(2)])).with_checked_form();
    let (stage, team, id) = office(&[VISA, AMEX], [plan, Turn::builds("+form")]).await;
    until_built(&stage, id).await;

    assert_eq!(team.jobs().len(), 2);
    let states = [VISA, AMEX].map(|text| (text.into(), settled("The form")));
    assert_eq!(list(&stage, id), states);
}

/// The program of the agent refuses such an answer as a whole, with a plan that is fine.
#[tokio::test(start_paused = true)]
async fn checks_in_a_wrong_form_cost_one_more_try_at_most() {
    for bad in [json!("I look at it"), json!([{ "criterion": 1 }])] {
        let turn = || Turn::plans_with(bad.clone()).with_checked_form();
        let turns = [turn(), turn(), Turn::builds("+form")];
        let (stage, team, id) = office(&[VISA, AMEX], turns).await;
        go_on_without(&stage, id, is_open).await;
        until_built(&stage, id).await;

        let jobs = team.jobs();
        assert_eq!(jobs.len(), 3, "{bad}");
        assert!(is_asked(&jobs[0]) && is_asked(&jobs[1]));
        let states = [VISA, AMEX].map(|text| (text.into(), State::Without));
        assert_eq!(list(&stage, id), states, "{bad}");
    }
}

/// With very many criteria, an answer can be too long to come to its end.
#[tokio::test(start_paused = true)]
async fn a_third_try_is_only_about_the_plan() {
    let plans = Turn::plans().with_checked_form();
    let turns = [cut(), cut(), plans, Turn::builds("+form")];
    let (stage, team, id) = office(&[VISA, AMEX], turns).await;
    go_on_without(&stage, id, is_open).await;
    until_built(&stage, id).await;

    let jobs = team.jobs();
    assert_eq!(jobs.len(), 4);
    assert!(is_asked(&jobs[1]) && !is_asked(&jobs[2]));
    assert_eq!(
        list(&stage, id),
        [(VISA.into(), State::Without), (AMEX.into(), State::Without)]
    );
}

fn cut() -> Turn {
    Turn::ends(StepEnd::Failed {
        why: "The answer has no end".into(),
        again: true,
    })
}

/// An agent that has named them before does it again, in the same conversation.
#[tokio::test(start_paused = true)]
async fn a_third_try_keeps_the_checks_that_it_has() {
    let checks = json!([look(1, "The form"), look(2, "The list")]);
    let plan = Turn::plans_with(checks).with_checked_form();
    let turns = [cut(), cut(), plan, Turn::builds("+form")];
    let (stage, team, id) = office(&[VISA, AMEX], turns).await;
    until_built(&stage, id).await;

    assert!(!is_asked(&team.jobs()[2]));
    assert_eq!(
        list(&stage, id),
        [
            (VISA.into(), settled("The form")),
            (AMEX.into(), settled("The list"))
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_third_try_counts_without_checks_in_a_wrong_form() {
    for bad in [json!("I look at it"), json!([{ "number": 1 }]), json!(null)] {
        let plan = Turn::plans_with(bad.clone()).with_checked_form();
        let turns = [cut(), cut(), plan, Turn::builds("+form")];
        let (stage, team, id) = office(&[VISA, AMEX], turns).await;
        go_on_without(&stage, id, is_open).await;
        until_built(&stage, id).await;

        assert_eq!(team.jobs().len(), 4, "{bad}");
        let states = [VISA, AMEX].map(|text| (text.into(), State::Without));
        assert_eq!(list(&stage, id), states, "{bad}");
    }
}

/// Once the user has said that the story is ready, a change of it begins nothing anew. So the
/// number that the agent knows from before can be the one of another criterion by now.
#[tokio::test(start_paused = true)]
async fn a_third_try_gets_the_numbers_as_they_are_now() {
    let checks = json!([look(1, "The yen"), look(2, "The form")]);
    let plan = Turn::plans_with(checks).with_checked_form();
    let turns = [cut(), cut(), plan, Turn::builds("+form")];
    let (stage, team, id) = office(&[VISA, AMEX], turns).await;
    team.checks.lock().expect("checks").push_back(unclear());
    stage.until_held(id).await;
    let writer = team.clone();
    stage.world.truth().at_place = Some(Box::new(move |_| {
        // The second try has its job by then.
        if writer.jobs().len() == 1 {
            writer.change_story(|story| story.criteria = texts(&[YEN, VISA]));
        }
    }));
    stage.wish(id, Wish::Go).await;
    until_built(&stage, id).await;

    let jobs = team.jobs();
    let first = json!([{ "number": 1, "text": VISA }, { "number": 2, "text": AMEX }]);
    assert_eq!(asked(&jobs[1]), first);
    let third = json!([{ "number": 1, "text": YEN }, { "number": 2, "text": VISA }]);
    assert_eq!(jobs[2].data["numbered_criteria"], third);
    assert!(jobs[2].instructions.contains("- `numbered_criteria`: "));
    assert_eq!(
        list(&stage, id),
        [
            (YEN.into(), settled("The yen")),
            (VISA.into(), settled("The form"))
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_key_that_goes_through_several_criteria_reaches_no_third_try() {
    let (begin, end) = (key_edge("BEGIN"), key_edge("END"));
    let turns = [cut(), cut(), Turn::plans(), Turn::builds("+form")];
    let (stage, team, id) = office(&[&begin, "c2hvcA==", &end], turns).await;
    stage.until_held(id).await;

    let hidden = |number: u8| json!({ "number": number, "text": "(hidden)" });
    let third = &team.jobs()[2];
    assert_eq!(
        third.data["numbered_criteria"],
        json!([hidden(1), hidden(2), hidden(3)])
    );
}

/// Nobody has asked for them, so they are no reason to refuse the plan, and nothing comes of them.
#[tokio::test(start_paused = true)]
async fn checks_that_a_small_story_does_not_need_are_ignored() {
    let plan = Turn::plans_with(json!([look(1, "The form")])).with_checked_form();
    let (stage, team, id) = office(&[VISA], [plan, Turn::builds("+form")]).await;
    until_built(&stage, id).await;

    assert_eq!(team.jobs().len(), 2);
    assert_eq!(note(&stage, id), None);
}

#[tokio::test(start_paused = true)]
async fn a_question_gets_through_whatever_the_checks_are() {
    let turn = || {
        let mut turn = asks().with_checked_form();
        turn.answer.as_mut().expect("an answer")["checks"] = json!("none");
        turn
    };
    let (stage, team, id) = office(&[VISA, AMEX], [turn(), turn()]).await;

    let hold = stage.until_held(id).await;

    assert_eq!(hold, Hold::Needs(Need::GaveUp("Which cards?".into())));
    assert_eq!(team.jobs().len(), 2);
}

/// The user knows without a list when such a story is done.
#[tokio::test(start_paused = true)]
async fn a_story_with_one_criterion_or_none_needs_no_checks() {
    for criteria in [&[][..], &[VISA], &[VISA, VISA]] {
        let turns = [Turn::plans(), Turn::builds("+form")];
        let (stage, team, id) = office(criteria, turns).await;
        // Without criteria, the user has to say first that the story is ready.
        if criteria.is_empty() {
            stage.until_held(id).await;
            stage.wish(id, Wish::Go).await;
        }
        until_built(&stage, id).await;

        let jobs = team.jobs();
        assert_eq!(jobs.len(), 2);
        assert!(!is_asked(&jobs[0]), "{criteria:?}");
        assert_eq!(note(&stage, id), None);
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_that_can_not_plan_names_no_checks() {
    let (stage, team, id) = office(&[VISA, AMEX], [asks()]).await;
    stage.until_held(id).await;

    assert_eq!(team.jobs().len(), 1);
    assert_eq!(note(&stage, id), None);
}

/// Of two criteria, the user has decided about the first one.
fn decided() -> Agreed {
    let list = Agreed::of(&texts(&[VISA, AMEX]));
    let way = Way::look("What the user wants").expect("a check");
    list.decided(&CriterionId::of(VISA), way).expect("a list")
}

/// The first plan was only a question, and until its answer there is this note.
async fn answered(
    criteria: &[&str],
    kept: Note,
    turns: impl IntoIterator<Item = Turn>,
) -> (Stage, Arc<Team>, WorkId) {
    let turns = std::iter::once(asks()).chain(turns);
    let (stage, team, id) = office(&[VISA, AMEX], turns).await;
    stage.until_held(id).await;
    let is_unread = serde_json::from_value::<Agreed>(kept.json.clone()).is_err();
    let is_unread = is_unread || kept.version != 1;
    save(&stage, id, kept);
    team.change_story(|story| story.criteria = texts(criteria));
    stage.wish(id, Wish::SendBack("Only Visa".into())).await;
    if is_unread {
        go_on_after_unread(&stage, id).await;
    }
    until_built(&stage, id).await;
    (stage, team, id)
}

#[tokio::test(start_paused = true)]
async fn only_criteria_without_a_check_are_asked_about() {
    let turns = [
        Turn::plans_with(json!([look(1, "The yen"), look(3, "The list")])),
        Turn::builds("+form"),
    ];
    let story = [YEN, VISA, AMEX];
    let (stage, team, id) = answered(&story, note_of(&decided()), turns).await;

    let expected = json!([{ "number": 1, "text": YEN }, { "number": 3, "text": AMEX }]);
    assert_eq!(asked(&team.jobs()[1]), expected);
    assert_eq!(
        list(&stage, id),
        [
            (YEN.into(), settled("The yen")),
            (VISA.into(), by_user("What the user wants")),
            (AMEX.into(), settled("The list")),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn nobody_is_asked_if_each_criterion_has_its_check() {
    let way = Way::look("The list").expect("a check");
    let list = decided().decided(&CriterionId::of(AMEX), way);
    let kept = note_of(&list.expect("a list"));
    let turns = [Turn::plans(), Turn::builds("+form")];
    let (stage, team, id) = answered(&[VISA, AMEX], kept.clone(), turns).await;

    assert_eq!(team.jobs().len(), 3);
    assert!(!is_asked(&team.jobs()[1]));
    assert_eq!(note(&stage, id), Some(kept));
}

/// It can hold what the user has decided, and a newer version may still read it.
#[tokio::test(start_paused = true)]
async fn a_list_that_nobody_can_read_is_never_written_over() {
    let good = note_of(&decided());
    let newer = Note {
        version: 2,
        ..good.clone()
    };
    let odd = Note {
        json: json!([1]),
        ..good
    };
    for kept in [newer, odd] {
        let turns = [Turn::plans(), Turn::builds("+form")];
        let (stage, team, id) = answered(&[VISA, AMEX], kept.clone(), turns).await;

        assert_eq!(team.jobs().len(), 3);
        assert!(!is_asked(&team.jobs()[1]));
        assert_eq!(note(&stage, id), Some(kept));
    }
}

/// The next agent that gets a folder has its job by then, so this happens while it is at work.
pub(super) fn meanwhile(stage: &Stage, happens: impl FnOnce() + Send + 'static) {
    let mut happens = Some(happens);
    stage.world.truth().at_place = Some(Box::new(move |_| {
        if let Some(happens) = happens.take() {
            happens();
        }
    }));
}

fn save_meanwhile(stage: &Stage, id: WorkId, note: Note) {
    let store = stage.store.clone();
    meanwhile(stage, move || {
        let mut store = store.lock().expect("the store");
        store
            .save_notes(NoteKind::Proof, id, &[note])
            .expect("save");
    });
}

/// A work whose next agent is asked about both criteria, and has this note by its answer.
async fn changed_meanwhile(kept: Note, checks: Value) -> (Stage, Arc<Team>, WorkId) {
    let turns = [asks(), Turn::plans_with(checks), Turn::builds("+form")];
    let (stage, team, id) = office(&[VISA, AMEX], turns).await;
    stage.until_held(id).await;
    save_meanwhile(&stage, id, kept);
    stage.wish(id, Wish::SendBack("Only Visa".into())).await;
    (stage, team, id)
}

#[tokio::test(start_paused = true)]
async fn what_the_user_decides_while_the_agent_plans_stays() {
    let checks = json!([look(1, "The form"), look(2, "The list")]);
    let (stage, team, id) = changed_meanwhile(note_of(&decided()), checks).await;
    until_built(&stage, id).await;

    assert_eq!(asked(&team.jobs()[1]).as_array().map(Vec::len), Some(2));
    assert_eq!(
        list(&stage, id),
        [
            (VISA.into(), by_user("What the user wants")),
            (AMEX.into(), settled("The list")),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_list_that_nobody_can_read_by_the_answer_stays_too() {
    let newer = Note {
        version: 2,
        ..note_of(&decided())
    };
    let checks = json!([look(1, "The form"), look(2, "The list")]);
    let (stage, team, id) = changed_meanwhile(newer.clone(), checks).await;
    go_on_after_unread(&stage, id).await;
    until_built(&stage, id).await;

    assert_eq!(asked(&team.jobs()[1]).as_array().map(Vec::len), Some(2));
    assert_eq!(note(&stage, id), Some(newer));
}

/// The number of an answer means the criterion that the agent got, wherever it is by now.
#[tokio::test(start_paused = true)]
async fn a_new_try_gets_the_criteria_as_they_are_now() {
    let turns = [
        asks(),
        Turn::plans_with(json!([])),
        Turn::plans_with(json!([look(1, "The yen"), look(2, "The form")])),
        Turn::builds("+form"),
    ];
    let (stage, team, id) = office(&[VISA, AMEX], turns).await;
    stage.until_held(id).await;
    let writer = team.clone();
    meanwhile(&stage, move || {
        writer.change_story(|story| story.criteria = texts(&[YEN, VISA]));
    });
    stage.wish(id, Wish::SendBack("Only Visa".into())).await;
    until_built(&stage, id).await;

    let first = json!([{ "number": 1, "text": VISA }, { "number": 2, "text": AMEX }]);
    let second = json!([{ "number": 1, "text": YEN }, { "number": 2, "text": VISA }]);
    let jobs = team.jobs();
    assert_eq!(asked(&jobs[1]), first);
    assert_eq!(asked(&jobs[2]), second);
    assert_eq!(
        list(&stage, id),
        [
            (YEN.into(), settled("The yen")),
            (VISA.into(), settled("The form"))
        ]
    );
}

/// Not to know the list is no reason to begin a new one.
#[tokio::test(start_paused = true)]
async fn no_agent_plans_while_the_list_can_not_be_looked_up() {
    let (stage, team, id) = office(&[VISA, AMEX], [asks()]).await;
    stage.until_held(id).await;
    save(&stage, id, note_of(&decided()));
    stage.damage("ALTER TABLE proofs RENAME TO away");
    stage.wish(id, Wish::SendBack("Only Visa".into())).await;

    let has_failed = |state: &WorkState| state.saved.work.counts.failed > 0;
    stage.until(id, "failed", has_failed).await;
    let hold = stage.until_held(id).await;

    let is_plan = |step: &Step| *step == Step::Plan;
    assert!(
        matches!(&hold, Hold::Needs(Need::StepFailed { step, .. }) if is_plan(step)),
        "{hold:?}"
    );
    assert_eq!(team.jobs().len(), 1);
    stage.damage("ALTER TABLE away RENAME TO proofs");
    assert_eq!(note(&stage, id), Some(note_of(&decided())));
}

/// Otherwise it would look later as if nobody had been asked. The plan has cost something, so it
/// waits with it.
#[tokio::test(start_paused = true)]
async fn a_plan_waits_until_the_list_can_be_looked_up() {
    let checks = json!([look(1, "The form"), look(2, "The list")]);
    let turns = [asks(), Turn::plans_with(checks), Turn::builds("+form")];
    let (stage, team, id) = office(&[VISA, AMEX], turns).await;
    stage.until_held(id).await;
    let path = stage.store.lock().expect("the store").path().to_path_buf();
    meanwhile(&stage, move || {
        let store = rusqlite::Connection::open(path).expect("open");
        let away = "ALTER TABLE proofs RENAME TO away";
        store.execute_batch(away).expect("damage");
    });
    stage.wish(id, Wish::SendBack("Only Visa".into())).await;
    let has_trouble = |state: &WorkState| state.trouble.is_some();
    stage.until(id, "in trouble", has_trouble).await;
    assert_eq!(stage.work(id).phase, Phase::Doing(Step::Plan));

    stage.damage("ALTER TABLE away RENAME TO proofs");
    until_built(&stage, id).await;

    assert_eq!(team.jobs().len(), 3);
    assert_eq!(list(&stage, id)[1], (AMEX.into(), settled("The list")));
}

#[tokio::test(start_paused = true)]
async fn a_story_is_built_without_checks_if_the_user_wants_none() {
    let team = Team::new([Turn::plans(), Turn::builds("+form")]);
    team.change_story(|story| story.criteria = texts(&[VISA, AMEX]));
    let plan = with_message("PAY-1 Pay by card");
    let stage = Stage::with_team(plan, settings(), Some(team.clone()));
    stage.start().await;
    let mut new = new_work(1);
    new.beside.skips_checks = true;
    let id = stage.works.add(new).await.expect("add");
    until_built(&stage, id).await;

    let jobs = team.jobs();
    assert_eq!(jobs.len(), 2);
    assert!(!is_asked(&jobs[0]));
    assert!(jobs[1].data.get("agreed").is_none());
    assert_eq!(team.judge_jobs().len(), 0);
    assert_eq!(note(&stage, id), None);
}
