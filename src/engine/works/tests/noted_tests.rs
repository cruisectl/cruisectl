//! Notes of the user on lines, which go to the agent together.

use serde_json::json;

use super::fix_tests::*;
use super::review_tests::*;
use super::*;
use crate::domain::Sha;
use crate::domain::samples::{noted, sha};
use crate::secrets::Secret;

const WHY_NOT: &str = "The name is used elsewhere.";

/// The answer to the first note.
fn says_of_note(adds: &'static str, how: &str, reason: &str) -> Turn {
    let answers = json!([{ "number": 1, "how": how, "reason": reason }]);
    Turn {
        adds,
        ..Turn::answers(json!({ "cannot": null, "answers": answers }))
    }
}

fn note(number: u128, body: &str) -> Noted {
    let mut note = noted();
    note.note.id = uuid::Uuid::from_u128(number);
    note.note.body = body.into();
    note
}

/// A clean work that gets these notes, and what the agents do then.
async fn with_notes(turns: Vec<Turn>, notes: Vec<Noted>) -> (Stage, WorkId) {
    let turns = [finds_nothing()].into_iter().chain(turns);
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;
    let text = String::new();
    stage.wish(id, Wish::SendNotes { text, notes }).await;
    (stage, id)
}

fn decides(point: Open, is_wanted: bool) -> Wish {
    Wish::Decide { point, is_wanted }
}

async fn seen(stage: &Stage, id: WorkId) -> Vec<(String, NoteEnd)> {
    let page = stage.works.page(id).await.expect("a page");
    assert_eq!(page.earlier_notes, 0);
    let notes = page.notes.into_iter().map(|note| (note.text, note.end));
    notes.collect()
}

fn asks(points: &Work) -> Vec<Open> {
    match &points.hold {
        Some(Hold::Needs(Need::NotesRefused(open))) => open.clone(),
        other => panic!("{other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn the_page_says_what_became_of_each_note() {
    let answers = json!([
        { "number": 1, "how": "fixed", "reason": "Named \u{1b}[1mit." },
        { "number": 2, "how": "rejected", "reason": WHY_NOT },
    ]);
    let mixed = Turn {
        adds: "+name",
        ..Turn::answers(json!({ "cannot": null, "answers": answers }))
    };
    let notes = vec![
        note(1, "Rename it."),
        note(2, "Why?"),
        note(3, "And\u{1b}[1m this?"),
    ];
    let (stage, id) = with_notes(vec![mixed, finds_nothing()], notes).await;
    stage.until_step(id, Step::Fix).await;
    let open = |text: &str| (text.to_owned(), NoteEnd::Open);
    let all = [open("Rename it."), open("Why?"), open("And[1m this?")];
    assert_eq!(seen(&stage, id).await, all);

    stage.until_held(id).await;
    let work = stage.work(id);
    assert_eq!(asks(&work).len(), 2);
    let commit = work.pushed.clone().expect("a commit").short();
    let changed = NoteEnd::Changed {
        words: Some("Named [1mit.".into()),
        commit: Some(commit),
    };
    let expected = [
        ("Rename it.".into(), changed.clone()),
        ("Why?".into(), NoteEnd::Refused(Some(WHY_NOT.into()))),
        ("And[1m this?".into(), NoteEnd::Refused(None)),
    ];
    assert_eq!(seen(&stage, id).await, expected);
    let page = stage.works.page(id).await.expect("a page");
    assert_eq!(
        page.notes[0].place,
        "src/card.rs:1-3 (the code may have changed)"
    );
    let asked = page.to_settle.expect("a question");
    assert_eq!(asked.since, work.since);
    let Unsettled::Notes(asked) = asked.what else {
        panic!("another question");
    };
    let reasons: Vec<_> = asked.iter().map(|one| one.reason.as_deref()).collect();
    assert_eq!(reasons, [Some(WHY_NOT), None]);

    for (point, note) in asks(&work).into_iter().zip(1..) {
        assert_eq!(stage.works.wish(id, decides(point, false)).await, Ok(()));
        let ends = seen(&stage, id).await;
        assert!(matches!(ends[note].1, NoteEnd::Left(_)), "{ends:?}");
    }
    stage.until_phase(id, Phase::Clean).await;
    let ends = seen(&stage, id).await;
    assert_eq!(ends[0].1, changed);
    assert_eq!(ends[1].1, NoteEnd::Left(Some(WHY_NOT.into())));
    assert_eq!(ends[2].1, NoteEnd::Left(None));
}

#[tokio::test(start_paused = true)]
async fn a_note_that_the_user_still_wants_is_done_in_the_next_round() {
    let turns = vec![
        says_of_note("", "rejected", WHY_NOT),
        says_of_note("+name", "fixed", "Named it."),
        finds_nothing(),
    ];
    let (stage, id) = with_notes(turns, vec![note(1, "Rename it.")]).await;
    stage.until_held(id).await;
    let point = asks(&stage.work(id)).remove(0);
    assert_eq!(
        stage.works.wish(id, decides(point.clone(), true)).await,
        Ok(())
    );
    assert_eq!(seen(&stage, id).await[0].1, NoteEnd::Open);
    // It isn't asked any more.
    assert!(stage.works.wish(id, decides(point, true)).await.is_err());

    stage.until_phase(id, Phase::Clean).await;
    let told = jobs(&stage).into_iter().map(|job| job.data);
    let told = told.filter_map(|data| data.get("line_comments").cloned());
    let wants: Vec<_> = told
        .map(|notes| notes[0].get("user_wants").cloned())
        .collect();
    assert_eq!(wants, [None, Some(true.into())]);
    let ends = seen(&stage, id).await;
    let commit = stage.work(id).pushed.map(|commit| commit.short());
    let words = Some("Named it.".into());
    assert_eq!(
        ends,
        [("Rename it.".into(), NoteEnd::Changed { words, commit })]
    );
}

fn note_on_files(number: u128, body: &str) -> Noted {
    Noted {
        commit: Some(Sha::of_files("9f8e")),
        ..note(number, body)
    }
}

/// The user pauses the work in this step, before anything is on GitHub, and gives it these notes.
async fn with_notes_in(step: Step, turns: Vec<Turn>, notes: Vec<Noted>) -> (Stage, WorkId) {
    let (stage, id) = office(turns).await;
    stage.until_step(id, step).await;
    stage.wish(id, Wish::Pause).await;
    stage.until(id, "quiet", |state| !state.is_busy).await;
    assert_eq!(stage.work(id).pr, None);
    let text = String::new();
    assert_eq!(stage.works.send_notes(id, text, notes).await, Ok(()));
    (stage, id)
}

async fn with_notes_on_files(turns: Vec<Turn>, notes: Vec<Noted>) -> (Stage, WorkId) {
    with_notes_in(Step::Test, turns, notes).await
}

/// This is when the user reads along: the agent is still at its first build.
#[tokio::test(start_paused = true)]
async fn a_build_that_was_paused_goes_on_with_the_notes() {
    let turns = vec![
        Turn::builds("+form"),
        says_of_note("+name", "fixed", "Named it."),
        finds_nothing(),
    ];
    let notes = vec![note_on_files(1, "Rename it.")];
    let (stage, id) = with_notes_in(Step::Build, turns, notes).await;
    stage.until_step(id, Step::Push).await;
    let told = jobs(&stage);
    let last = told.last().expect("a job");
    assert_eq!(last.data["line_comments"][0]["text"], "Rename it.");
    assert!(matches!(
        &seen(&stage, id).await[0].1,
        NoteEnd::Changed { .. }
    ));
}

/// The agent that has just built hears them, before anything is on GitHub.
#[tokio::test(start_paused = true)]
async fn notes_on_the_files_are_built_before_the_first_push() {
    let answers = json!([
        { "number": 1, "how": "fixed", "reason": "Named it." },
        { "number": 2, "how": "rejected", "reason": WHY_NOT },
    ]);
    let builds = Turn {
        adds: "+name",
        ..Turn::answers(json!({ "cannot": null, "answers": answers }))
    };
    let notes = vec![note_on_files(1, "Rename it."), note_on_files(2, "Why?")];
    let (stage, id) = with_notes_on_files(vec![builds, finds_nothing()], notes).await;
    stage.until_held(id).await;

    let told = jobs(&stage);
    assert_eq!(told[1].data.get("line_comments"), None);
    assert!(!told[1].instructions.contains("line_comments"));
    let job = &told[2];
    assert_eq!(job.conversation.id, told[1].conversation.id);
    assert_eq!(job.data["line_comments"][0]["text"], "Rename it.");
    assert_eq!(job.data["line_comments"][0].get("commit"), None);
    assert!(job.instructions.contains("Each of the `line_comments`"));
    let shape = job.shape.as_ref().expect("a form");
    assert!(shape["properties"]["answers"].is_object());
    assert!(!job.instructions.contains("Rename it"));

    // Nobody but the user reads them.
    let ends = seen(&stage, id).await;
    assert!(
        matches!(&ends[0].1, NoteEnd::Changed { words: Some(words), .. } if words == "Named it.")
    );
    assert_eq!(ends[1].1, NoteEnd::Refused(Some(WHY_NOT.into())));
    assert_eq!(asks(&stage.work(id)).len(), 1);
}

/// Whenever it comes, the first push has it.
#[tokio::test(start_paused = true)]
async fn a_note_goes_into_the_first_push_whatever_step_was_paused() {
    for step in [Step::Build, Step::Test, Step::Commit, Step::Inspect] {
        let turns = vec![says_of_note("+name", "fixed", "Named it."), finds_nothing()];
        let notes = vec![note_on_files(1, "Rename it.")];
        let turns = match step {
            // Its first build comes again, or has ended already.
            Step::Build => [vec![Turn::builds("+form")], turns].concat(),
            _ => turns,
        };
        let (stage, id) = with_notes_in(step, turns, notes).await;
        let is_out = |stage: &Stage| {
            let deeds = stage.world.truth().deeds.clone();
            deeds.iter().any(|deed| deed.starts_with("push"))
        };
        assert!(!is_out(&stage), "{step:?}");
        stage.until_phase(id, Phase::Doing(Step::Open)).await;
        assert!(is_out(&stage), "{step:?}");
        let ends = seen(&stage, id).await;
        assert!(
            matches!(&ends[0].1, NoteEnd::Changed { .. }),
            "{step:?}: {ends:?}"
        );
    }
}

/// Such as a token that the user has copied from the files into their note.
#[tokio::test(start_paused = true)]
async fn a_build_hears_no_login_from_a_note() {
    let (stage, id) = office([Turn::builds("+name"), finds_nothing()]).await;
    let team = stage.team.as_ref().expect("a team");
    team.hidden.add(vec![Secret::new(TOKEN)]);
    stage.until_step(id, Step::Test).await;
    stage.wish(id, Wish::Pause).await;
    stage.until(id, "quiet", |state| !state.is_busy).await;
    let mut note = note_on_files(1, &format!("Not {TOKEN} here."));
    note.note.code = format!("pay({TOKEN});");
    let sent = stage.works.send_notes(id, String::new(), vec![note]).await;
    assert_eq!(sent, Ok(()));
    stage.until_step(id, Step::Build).await;
    stage.until(id, "told", |_| jobs(&stage).len() > 2).await;
    let told = jobs(&stage).pop().expect("a job");
    let note = &told.data["line_comments"][0];
    assert_eq!(note["text"], "Not *** here.");
    assert!(!format!("{:?}{}", told.data, told.instructions).contains(TOKEN));
}

/// Without a word about a note, nobody knows whether it was done.
#[tokio::test(start_paused = true)]
async fn an_answer_that_leaves_the_notes_out_counts_for_nothing() {
    let turns = vec![
        Turn::builds("+name"),
        says_of_note("+more", "fixed", "Named it."),
        finds_nothing(),
    ];
    let notes = vec![note_on_files(1, "Rename it.")];
    let (stage, id) = with_notes_on_files(turns, notes).await;
    stage.until_phase(id, Phase::Clean).await;
    let ends = seen(&stage, id).await;
    assert!(
        matches!(&ends[0].1, NoteEnd::Changed { words: Some(words), .. } if words == "Named it.")
    );
    assert_eq!(jobs(&stage).len(), 5);
}

/// Only an agent that came to a good end has done something with them.
#[tokio::test(start_paused = true)]
async fn notes_on_the_files_outlive_a_build_that_fails() {
    let fails = Turn::ends(StepEnd::Failed {
        why: "The agent has crashed".into(),
        again: false,
    });
    let turns = vec![
        fails,
        says_of_note("+name", "fixed", "Named it."),
        finds_nothing(),
    ];
    let notes = vec![note_on_files(1, "Rename it.")];
    let (stage, id) = with_notes_on_files(turns, notes).await;
    let hold = stage.until_held(id).await;
    assert!(matches!(hold, Hold::Needs(Need::StepFailed { .. })));
    assert_eq!(
        seen(&stage, id).await,
        [("Rename it.".into(), NoteEnd::Open)]
    );

    stage.wish(id, Wish::Go).await;
    stage.until_phase(id, Phase::Clean).await;
    let told = jobs(&stage);
    for job in &told[2..4] {
        assert_eq!(job.data["line_comments"][0]["text"], "Rename it.");
    }
    assert!(matches!(
        &seen(&stage, id).await[0].1,
        NoteEnd::Changed { .. }
    ));
}

/// The agent says that it did something, but the files are the same.
#[tokio::test(start_paused = true)]
async fn a_note_without_a_change_is_never_called_done() {
    let turns = vec![
        says_of_note("", "fixed", "Named it."),
        says_of_note("", "fixed", "Named it."),
        Turn::builds("+other"),
        finds_nothing(),
    ];
    let (stage, id) = with_notes(turns, vec![note(1, "Rename it.")]).await;
    goes_on_without(&stage, id).await;
}

/// The reviewer would look for it and tell others.
#[tokio::test(start_paused = true)]
async fn no_reviewer_hears_of_a_note_or_its_answer() {
    for reason in ["Named it.", ""] {
        let turns = vec![says_of_note("+name", "fixed", reason), finds_nothing()];
        let (stage, id) = with_notes(turns, vec![note(1, "Rename it.")]).await;
        stage.until_step(id, Step::Fix).await;
        stage.until_phase(id, Phase::Clean).await;
        let review = jobs(&stage).pop().expect("a review");
        let told = format!("{:?}{}", review.data, review.instructions);
        for part in ["Rename it", "Named it", "line_comments"] {
            assert!(!told.contains(part), "{part} in {told}");
        }
        let saved = notes(&stage, id).into_iter().map(|note| note.json);
        let saved = serde_json::Value::from_iter(saved).to_string();
        assert!(!saved.contains("Rename it"), "{saved}");
    }
}

#[tokio::test(start_paused = true)]
async fn notes_reach_the_agent_as_data_beside_the_text() {
    let turns = [
        finds_nothing(),
        says_of_note("+name", "fixed", "Named it."),
        finds_nothing(),
    ];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;
    let mut note = noted();
    note.note.body = format!("Rename it, not {TOKEN}.\u{1b}[31m");
    let wish = Wish::SendNotes {
        text: "Also for Visa".into(),
        notes: vec![note],
    };
    stage.wish(id, wish).await;
    stage.until_step(id, Step::Fix).await;
    stage.until_phase(id, Phase::Clean).await;

    let fix = fix(&stage);
    let expected = json!([{
        "number": 1,
        "text": format!("Rename it, not {TOKEN}.[31m"),
        "file": "src/card.rs",
        "from_line": 1,
        "line": 3,
        "code": "pay();",
        "commit": sha().0,
        "may_not_fit": true,
    }]);
    assert_eq!(fix.data["line_comments"], expected);
    let explains = fix.instructions.matches("- `line_comments`: ");
    assert_eq!(explains.count(), 1, "{}", fix.instructions);
    assert_eq!(fix.data["orders"], json!(["Also for Visa"]));
    assert!(!fix.instructions.contains("Rename it"));
    // It was carried out and pushed, and nobody gets it again.
    let work = stage.work(id);
    assert_eq!((work.open, work.carried_out), (vec![], vec![]));
    // Nothing of it is on GitHub.
    let truth = format!("{:?}", stage.world.truth().remote);
    assert!(!truth.contains("Rename it"), "{truth}");
}

/// The connection breaks after the agent has added these lines.
fn breaks_off(adds: &'static str) -> Turn {
    let why = "the connection broke".into();
    Turn {
        adds,
        ..Turn::ends(StepEnd::Failed { why, again: true })
    }
}

/// The user goes on without the only note, and later the agent changes something else.
async fn goes_on_without(stage: &Stage, id: WorkId) {
    stage.until_held(id).await;
    let hold = stage.work(id).hold;
    assert!(
        matches!(hold, Some(Hold::Needs(Need::NoProgress { .. }))),
        "{hold:?}"
    );
    assert_eq!(seen(stage, id).await[0].1, NoteEnd::Open);
    stage.wish(id, Wish::Go).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(seen(stage, id).await[0].1, NoteEnd::Dropped);
    let order = Wish::SendBack("Something else".into());
    stage.wish(id, order).await;
    stage.until_step(id, Step::Fix).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(seen(stage, id).await[0].1, NoteEnd::Dropped);
}

#[tokio::test(start_paused = true)]
async fn a_try_that_broke_off_without_a_change_makes_no_claim_true() {
    let turns = vec![
        breaks_off(""),
        says_of_note("", "fixed", "Named it."),
        says_of_note("", "fixed", "Named it."),
        Turn::builds("+other"),
        finds_nothing(),
    ];
    let (stage, id) = with_notes(turns, vec![note(1, "Rename it.")]).await;
    goes_on_without(&stage, id).await;
}

/// The second agent only finishes what the first one had begun.
#[tokio::test(start_paused = true)]
async fn what_a_try_that_broke_off_has_changed_counts() {
    let turns = vec![
        breaks_off("+name"),
        says_of_note("", "fixed", "It is there."),
        finds_nothing(),
    ];
    let (stage, id) = with_notes(turns, vec![note(1, "Rename it.")]).await;
    stage.until_step(id, Step::Fix).await;
    stage.until_phase(id, Phase::Clean).await;
    let commit = stage.work(id).pushed.map(|commit| commit.short());
    let words = Some("It is there.".into());
    assert_eq!(
        seen(&stage, id).await[0].1,
        NoteEnd::Changed { words, commit }
    );
}

/// The tests are red with the change, and the repair brings the old files back.
#[tokio::test(start_paused = true)]
async fn a_change_that_was_taken_back_is_no_change() {
    let takes_back = Turn {
        removes: "+conflict",
        ..Turn::builds("")
    };
    let turns = vec![
        says_of_note("+conflict", "fixed", "Named it."),
        takes_back,
        Turn::builds("+other"),
        finds_nothing(),
    ];
    let (stage, id) = with_notes(turns, vec![note(1, "Rename it.")]).await;
    goes_on_without(&stage, id).await;
}

/// Nobody can decide about it any more, but what the agent said is still true.
#[tokio::test(start_paused = true)]
async fn a_work_that_is_over_asks_nothing_about_its_notes() {
    let turns = vec![says_of_note("", "rejected", WHY_NOT)];
    let (stage, id) = with_notes(turns, vec![note(1, "Rename it.")]).await;
    stage.until_held(id).await;
    stage.wish(id, Wish::Drop).await;
    let left = NoteEnd::Left(Some(WHY_NOT.into()));
    assert_eq!(seen(&stage, id).await[0].1, left);
}
