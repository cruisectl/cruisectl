//! What the user and the team see of a trial of the app.

use std::path::Path;

use serde_json::json;

use super::super::evidence::tests::png;
use super::review_tests::{finds_nothing, notes, rejects};
use super::try_tests::{all_works, now, office, shows, shows_in, tries, with_app};
use super::*;
use crate::domain::pr_text::AppTrial;
use crate::domain::trial::TrialOutcome;
use crate::domain::work::{AskedPoint, Dispute, FindingNow, SeenTrial, Unsettled};

const LINE: &str = "running app";

fn gives_up() -> Turn {
    Turn::ends(StepEnd::GaveUp("No".into()))
}

async fn page(stage: &Stage, id: WorkId) -> WorkPage {
    stage.works.page(id).await.expect("a page")
}

async fn seen(stage: &Stage, id: WorkId) -> SeenTrial {
    let page = page(stage, id).await;
    assert_eq!(page.unread, Vec::<String>::new());
    page.trial.expect("a trial")
}

/// What the pull request says about the app.
fn told(stage: &Stage) -> String {
    let part = stage.world.truth().prs[0].part.clone().expect("our part");
    let line = part.lines().find(|line| line.contains(LINE));
    line.unwrap_or_else(|| panic!("no line\n{part}")).to_owned()
}

#[tokio::test(start_paused = true)]
async fn the_page_shows_what_was_tried() {
    let (stage, id) = office(with_app(AppPlan::Starts), [finds_nothing(), all_works()]).await;
    stage.until_phase(id, Phase::Clean).await;

    let trial = seen(&stage, id).await;
    assert_eq!(trial.by.as_deref(), Some("Claude Code"));
    assert!(!trial.is_old && trial.at.is_some());
    assert_eq!(trial.checked, ["Paid with a card"]);
    let [criterion] = &trial.criteria[..] else {
        panic!("one criterion");
    };
    assert_eq!(criterion.outcome, TrialOutcome::Works);
    assert_eq!(criterion.says.as_deref(), Some("It took the card."));
    assert!(criterion.words.is_some());
    let about = trial.about.expect("how it was tried");
    assert!(about.has_started);
    assert_eq!(about.changed, Some(Vec::new()));
}

#[tokio::test(start_paused = true)]
async fn a_work_without_a_trial_shows_none() {
    let (stage, id) = super::review_tests::office([finds_nothing()]).await;
    stage.until_phase(id, Phase::Clean).await;
    let page = page(&stage, id).await;
    assert_eq!(page.trial, None);
    assert_eq!(page.unread, Vec::<String>::new());
}

#[tokio::test(start_paused = true)]
async fn an_old_trial_says_so() {
    let turns = [
        finds_nothing(),
        shows("The total is wrong.", "12"),
        Turn::fixes("+total"),
        finds_nothing(),
        now("gone"),
    ];
    let (stage, id) = office(with_app(AppPlan::Starts), turns).await;
    stage.until_step(id, Step::Fix).await;
    let first = seen(&stage, id).await;
    assert!(!first.is_old);
    assert_eq!(first.findings[0].state, FindingNow::Open);
    assert_eq!(first.findings[0].steps, ["Open /pay", "Press Pay twice"]);
    assert_eq!(first.findings[0].output.as_deref(), Some("12"));

    let pushed = stage.work(id).pushed;
    let has_new = |state: &WorkState| state.saved.work.pushed != pushed;
    stage.until(id, "another commit", has_new).await;
    let old = seen(&stage, id).await;
    assert!(old.is_old);
    assert_eq!(old.commit, first.commit);
    assert_eq!(old.findings[0].state, FindingNow::SaidFixed);

    stage.until_phase(id, Phase::Clean).await;
    let last = seen(&stage, id).await;
    assert!(!last.is_old);
    assert_eq!((last.findings.len(), last.gone), (0, 1));
}

#[tokio::test(start_paused = true)]
async fn a_rejected_finding_says_who_rejects_it() {
    let turns = [
        finds_nothing(),
        shows("The total is wrong.", "12"),
        rejects("Nobody pays twice"),
        now("still_there"),
    ];
    let (stage, id) = office(with_app(AppPlan::Starts), turns).await;
    stage.until_held(id).await;
    let trial = seen(&stage, id).await;
    let is_agreed = false;
    assert_eq!(trial.findings[0].state, FindingNow::Rejected { is_agreed });
}

/// The app can write anything, and an agent repeats it.
#[tokio::test(start_paused = true)]
async fn steps_and_output_are_safe_to_show() {
    let odd = "a\u{1b}[31mb\u{202e}c";
    let mut turn = shows(odd, odd);
    let answer = turn.answer.as_mut().expect("an answer");
    answer["findings"][0]["steps"] = json!([odd]);
    answer["criteria"][0]["words"] = odd.into();
    answer["checked"] = json!([odd]);
    let turns = [finds_nothing(), turn, gives_up()];
    let (stage, id) = office(with_app(AppPlan::Starts), turns).await;
    stage.until_held(id).await;

    let trial = seen(&stage, id).await;
    let finding = &trial.findings[0];
    let texts = [&finding.words, &finding.steps[0], &trial.checked[0]];
    let others = [&finding.output, &trial.criteria[0].says];
    let others = others.map(|text| text.as_ref().expect("a text"));
    for text in texts.into_iter().chain(others) {
        assert!(!text.contains(['\u{1b}', '\u{202e}']), "{text:?}");
        assert!(text.contains('b') && text.contains('c'), "{text:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_trial_that_nobody_can_read_is_named() {
    let (stage, id) = office(with_app(AppPlan::Starts), [finds_nothing(), all_works()]).await;
    stage.until_phase(id, Phase::Clean).await;
    stage.damage("UPDATE findings SET json = json_set(json, '$.json.criteria', 1)");

    let page = page(&stage, id).await;
    assert_eq!(page.trial, None);
    let lost = "What the last trial of the app has shown can't be read any more.";
    assert_eq!(page.unread, [lost]);
}

/// Two agents that don't agree about what the app has shown, so that the user is asked.
async fn disputed() -> (Stage, WorkId) {
    let turns = [
        finds_nothing(),
        shows("It is paid twice.", "2 payments"),
        rejects("Nobody pays twice"),
        now("still_there"),
    ];
    let (stage, id) = office(with_app(AppPlan::Starts), turns).await;
    stage.until_held(id).await;
    (stage, id)
}

/// The review can still be read, so nobody may blame it.
#[tokio::test(start_paused = true)]
async fn a_lost_trial_beside_a_question_is_no_lost_review() {
    let (stage, id) = disputed().await;
    stage.damage("UPDATE findings SET json = 'x' WHERE id = 'trial'");

    let page = page(&stage, id).await;

    let lost = "What the last trial of the app has shown can't be read any more.";
    assert_eq!(page.unread, [lost]);
    assert!(!page.review.expect("a review").has_lost_parts);
}

#[tokio::test(start_paused = true)]
async fn a_lost_answer_about_a_trial_is_named() {
    let (stage, id) = disputed().await;
    let (point, _) = question(&stage, id).await;
    let Open::Finding(finding) = point.point else {
        panic!("a finding");
    };
    let mut notes = notes(&stage, id);
    notes.push(Note {
        id: finding.0,
        version: 9,
        json: json!({}),
    });
    let kept = {
        let mut store = stage.store.lock().expect("the store");
        store.save_notes(NoteKind::Finding, id, &notes)
    };
    kept.expect("save the notes");

    let page = page(&stage, id).await;

    let lost = "Some of what was said about the last trial of the app can't be read any more.";
    assert_eq!(page.unread, [lost]);
    assert!(page.trial.is_some());
}

/// Our own look isn't there, so nobody may take the trial for a whole one.
#[tokio::test(start_paused = true)]
async fn how_it_was_tried_can_be_unknown() {
    let (stage, id) = office(with_app(AppPlan::Starts), [finds_nothing(), all_works()]).await;
    stage.until_phase(id, Phase::Clean).await;
    stage.damage("UPDATE findings SET json = json_set(json, '$.json.seen', '?')");
    assert_eq!(seen(&stage, id).await.about, None);
}

#[tokio::test(start_paused = true)]
async fn a_picture_is_found_by_its_name() {
    let turns = [finds_nothing(), shows_in("total.png", png()), gives_up()];
    let (stage, id) = office(with_app(AppPlan::Starts), turns).await;
    stage.until_held(id).await;
    let trial = seen(&stage, id).await;
    let name = trial.findings[0].picture.clone().expect("a picture");

    let path = stage.works.picture(id, &name).await.expect("a path");
    assert!(Path::new(&path).is_absolute());
    assert_eq!(std::fs::read(&path).expect("a picture"), png());
    let gone = "This picture can't be opened.";
    for odd in ["total.png", "../total.png"] {
        assert_eq!(stage.works.picture(id, odd).await, Err(gone.into()));
    }
    let other = WorkId(Uuid::from_u128(99));
    let no_work = "This work isn't there any more.";
    let found = stage.works.picture(other, &name).await;
    assert_eq!(found, Err(no_work.into()));
}

/// Another version or a broken disk can have left it there.
#[tokio::test(start_paused = true)]
async fn saved_words_are_safe_to_show_too() {
    let (stage, id) = office(with_app(AppPlan::Starts), [finds_nothing(), all_works()]).await;
    stage.until_phase(id, Phase::Clean).await;
    stage.damage(
        "UPDATE findings SET json = json_set(json, '$.json.checked[0]', 'a' || char(27) || 'b', \
         '$.json.seen.changed', json_array('c' || char(27) || 'd.rs'), \
         '$.json.seen.more_changed', 4) \
         WHERE json_type(json, '$.json.seen') = 'object'",
    );
    let trial = seen(&stage, id).await;
    assert!(!trial.checked[0].contains('\u{1b}'), "{:?}", trial.checked);
    let about = trial.about.expect("how it was tried");
    assert_eq!(about.more_changed, 4);
    let changed = about.changed.expect("the files");
    assert_eq!(changed.len(), 1);
    assert!(!changed[0].contains('\u{1b}'), "{changed:?}");
}

/// The description is written anew after the trial, so it never says less than what was tried.
#[tokio::test(start_paused = true)]
async fn the_pull_request_says_what_was_tried() {
    let (stage, id) = office(with_app(AppPlan::Starts), [finds_nothing(), all_works()]).await;
    stage.until_step(id, Step::Review).await;
    assert_eq!(told(&stage), "* No agent has tried the running app yet.");
    stage.until_phase(id, Phase::Clean).await;
    let line = told(&stage);
    assert!(
        line.starts_with("* Another agent tried the running app"),
        "{line}"
    );
    assert!(line.ends_with(": 1 criterion works."), "{line}");
}

#[tokio::test(start_paused = true)]
async fn the_pull_request_says_that_there_is_no_command() {
    let (stage, id) = super::review_tests::office([finds_nothing()]).await;
    stage.until_phase(id, Phase::Clean).await;
    let nobody = "* Nobody tried the running app, because cruisectl knows no command to start it.";
    assert_eq!(told(&stage), nobody);
}

/// The words of the agent can quote the story, and everybody can read some pull requests.
#[tokio::test(start_paused = true)]
async fn the_pull_request_has_no_words_of_a_trial() {
    let mut low = shows("A crooked button", "Secret plan");
    let answer = low.answer.as_mut().expect("an answer");
    // Nobody has to repair it, so the work gets clean with it.
    answer["findings"][0]["weight"] = "low".into();
    answer["findings"][0]["criterion"] = json!(null);
    answer["criteria"][0]["outcome"] = "works".into();
    let (stage, id) = office(with_app(AppPlan::Starts), [finds_nothing(), low]).await;
    stage.until_phase(id, Phase::Clean).await;
    let line = told(&stage);
    assert!(line.contains("1 criterion works."), "{line}");
    assert!(line.contains("It found 1 point: 1 open."), "{line}");
    let part = stage.world.truth().prs[0].part.clone().expect("our part");
    for word in ["crooked", "Secret plan", "Open /pay", "It took the card"] {
        assert!(!part.contains(word), "{part}");
    }
    assert!(!part.contains("nothing that is left to do"), "{part}");
}

#[tokio::test(start_paused = true)]
async fn an_app_that_does_not_start_is_told_as_such() {
    let turns = [finds_nothing(), gives_up()];
    let (stage, id) = office(with_app(AppPlan::Ends), turns).await;
    stage.until_held(id).await;
    let trial = seen(&stage, id).await;
    assert!(trial.is_all_untried());
    assert!(!trial.about.expect("how it was tried").has_started);
    assert_eq!(trial.findings.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn criteria_that_nobody_could_try_are_told() {
    let turns = [finds_nothing(), tries("not_tried", &json!([]), &json!([]))];
    let (stage, id) = office(with_app(AppPlan::Starts), turns).await;
    stage.until_phase(id, Phase::Clean).await;
    assert!(seen(&stage, id).await.is_all_untried());
    let line = told(&stage);
    assert!(
        line.contains("could try none of the acceptance criteria"),
        "{line}"
    );
}

/// Each of these is another commit or a damaged row, so a guess would be easy and wrong.
#[tokio::test(start_paused = true)]
async fn the_pull_request_never_guesses_about_a_trial() {
    let (stage, id) = office(with_app(AppPlan::Starts), [finds_nothing(), all_works()]).await;
    stage.until_phase(id, Phase::Clean).await;
    let saved = stage.state(id).saved;
    let head = saved.work.tried.clone().expect("the commit");
    let other = Sha("0".repeat(40));
    let words = stage.words();
    let tried = words.trial_for_text(&saved, &head).await;
    assert!(matches!(tried, AppTrial::Tried(_)), "{tried:?}");
    let before = words.trial_for_text(&saved, &other).await;
    assert_eq!(before, AppTrial::NotYet, "the trial is of another commit");

    stage.damage("UPDATE findings SET json = json_set(json, '$.json.criteria', 1)");
    for head in [&head, &other] {
        let broken = words.trial_for_text(&saved, head).await;
        assert_eq!(broken, AppTrial::Unknown);
    }
    stage.damage("DELETE FROM findings");
    let lost = words.trial_for_text(&saved, &head).await;
    assert_eq!(lost, AppTrial::Unknown, "it was tried");
    stage.damage("DROP TABLE findings");
    let unread = words.trial_for_text(&saved, &other).await;
    assert_eq!(unread, AppTrial::Unknown);
}

#[tokio::test(start_paused = true)]
async fn the_pull_request_counts_all_that_limits_a_trial() {
    let (stage, id) = office(with_app(AppPlan::Starts), [finds_nothing(), all_works()]).await;
    stage.until_phase(id, Phase::Clean).await;
    let saved = stage.state(id).saved;
    let head = saved.work.tried.clone().expect("the commit");
    let set = |what: &str| {
        stage.damage(&format!(
            "UPDATE findings SET json = json_set(json, {what}) \
             WHERE json_type(json, '$.json.seen') = 'object'"
        ));
    };
    set("'$.json.left_out.high', 1, '$.json.left_out.low', 2, \
         '$.json.seen.has_browser', json('false'), '$.json.seen.changed', json_array('a', 'b'), \
         '$.json.seen.more_changed', 3");
    let tried = stage.words().trial_for_text(&saved, &head).await;
    let AppTrial::Tried(count) = tried else {
        panic!("{tried:?}");
    };
    assert!(count.had_no_browser);
    assert_eq!(count.changed, Some(5));
    // The work doesn't know them, so nobody can have repaired them.
    assert_eq!((count.findings.found, count.findings.open), (3, 3));

    set("'$.json.seen.has_browser', json('true'), '$.json.seen.changed', json('null')");
    let tried = stage.words().trial_for_text(&saved, &head).await;
    let AppTrial::Tried(count) = tried else {
        panic!("{tried:?}");
    };
    assert_eq!((count.had_no_browser, count.changed), (false, None));

    set("'$.json.seen.has_started', json('false')");
    let not_started = stage.words().trial_for_text(&saved, &head).await;
    assert_eq!(not_started, AppTrial::NotStarted(count.findings));
}

/// The question about the only point on which two agents don't agree.
async fn question(stage: &Stage, id: WorkId) -> (AskedPoint, Dispute) {
    let asked = page(stage, id).await.to_settle.expect("a question");
    let Unsettled::Disputed(mut dispute) = asked.what else {
        panic!("another question");
    };
    assert_eq!(dispute.points.len(), 1);
    (dispute.points.remove(0), dispute)
}

/// Who has to say whether it is a fault wants to see it.
#[tokio::test(start_paused = true)]
async fn a_question_about_the_app_says_how_to_see_it() {
    let turns = [
        finds_nothing(),
        shows("It is paid twice.", "2 payments"),
        rejects("Nobody pays twice"),
        now("still_there"),
    ];
    let (stage, id) = office(with_app(AppPlan::Starts), turns).await;
    stage.until_held(id).await;

    let (point, dispute) = question(&stage, id).await;
    assert_eq!(
        point.finding.expect("a finding").words.as_str(),
        "It is paid twice."
    );
    let trial = point.trial.expect("how it was seen");
    assert_eq!(trial.by.as_deref(), Some("claude"));
    assert_eq!(trial.steps, ["Open /pay", "Press Pay twice"]);
    assert_eq!(trial.output.as_deref(), Some("2 payments"));
    assert_eq!(trial.checked, ["Paid with a card"]);
    assert!(trial.about.is_some_and(|about| about.has_started));
    assert!(!trial.has_picture);
    // The review has seen other things.
    assert_ne!(dispute.checked, trial.checked);
}

/// What was saved can be damaged, so nobody trusts that it was cleaned before.
#[tokio::test(start_paused = true)]
async fn a_question_about_the_app_is_safe_to_show() {
    let turns = [
        finds_nothing(),
        shows("It is paid twice.", "2 payments"),
        rejects("Nobody pays twice"),
        now("still_there"),
    ];
    let (stage, id) = office(with_app(AppPlan::Starts), turns).await;
    stage.until_held(id).await;
    let odd = "'b' || char(27) || '[31mc'";
    stage.damage(&format!(
        "UPDATE findings SET json = json_set(json, '$.json.by', {odd}, '$.json.checked[0]', {odd}, \
         '$.json.findings[0].steps[0]', {odd}, '$.json.findings[0].output', {odd}, \
         '$.json.findings[0].picture', 'total.png', '$.json.seen.changed', json_array({odd})) \
         WHERE json_type(json, '$.json.seen') = 'object'"
    ));

    let trial = question(&stage, id).await.0.trial.expect("how it was seen");
    let texts = [&trial.steps[0], &trial.checked[0]];
    let others = [&trial.output, &trial.by].map(|text| text.as_ref().expect("a text"));
    assert!(trial.has_picture);
    let changed = trial.about.and_then(|about| about.changed);
    let changed = changed.expect("the files");
    for text in texts.into_iter().chain(others).chain(&changed) {
        assert!(!text.contains('\u{1b}'), "{text:?}");
        assert!(text.contains('b') && text.contains('c'), "{text:?}");
    }
}
