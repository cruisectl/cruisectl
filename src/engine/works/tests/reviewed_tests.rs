//! What people read in the pull request about the review of a second agent.

use serde_json::json;

use super::draft_tests::{says as says_about, with_message};
use super::proof_tests::{log, with_test};
use super::review_tests::{finding, finds_nothing, finds_one, office_in, rejects, review, says};
use super::*;
use crate::domain::proof::CriterionId;
use crate::secrets::Secret;

/// Our part of the pull request once the work is clean after these turns.
async fn told(is_public: bool, turns: impl IntoIterator<Item = Turn>) -> String {
    let (stage, id) = reviewed(is_public, turns).await;
    part_of(&stage, id).await
}

async fn reviewed(is_public: bool, turns: impl IntoIterator<Item = Turn>) -> (Stage, WorkId) {
    let message = if is_public {
        "Change by an agent"
    } else {
        "PAY-1 Pay by card"
    };
    let plan = Plan {
        is_public,
        message: Some(message.into()),
        ..Plan::default()
    };
    let (stage, id) = office_in(plan, turns).await;
    let team = stage.team.as_ref().expect("a team");
    team.hidden.add(vec![Secret::new("Hunter22")]);
    (stage, id)
}

async fn part_of(stage: &Stage, id: WorkId) -> String {
    stage.until_phase(id, Phase::Clean).await;
    stage.world.truth().prs[0].part.clone().expect("our part")
}

fn small(words: &str) -> Turn {
    review("met", &json!([finding(words, "low")]), &json!([]))
}

#[tokio::test(start_paused = true)]
async fn people_read_what_the_reviewer_has_found() {
    let part = told(false, [small("It forgets yen")]).await;

    let expected = "\
* Another agent has reviewed it and found 1 point: 1 open.
* Nobody tried the running app, because cruisectl knows no command to start it.

### Acceptance criteria

The acceptance criterion has no proof at this commit.

* `Visa works`: no proof. cruisectl can't find the test `pays` in `src/pay.rs` at this commit.

### What the reviewing agent says

Its points that nobody has fixed:

* `It forgets yen` (`src/pay.rs`, line 2). Open.

It has checked:

* `The form`
";
    assert!(part.contains(expected), "{part}");
}

#[tokio::test(start_paused = true)]
async fn people_read_who_has_rejected_a_point() {
    let turns = [finds_one(), rejects("Nobody pays in yen"), says("gone")];
    let part = told(false, turns).await;

    let found = "found 1 point: 1 rejected by the agent that wrote the change, and the reviewer \
        agrees.";
    assert!(part.contains(found), "{part}");
    let line = "Rejected by the agent that wrote the change, and the reviewer agrees: \
        `Nobody pays in yen`";
    assert!(part.contains(line), "{part}");
}

/// The reviewer compares the change with the story, so it quotes that all the time.
#[tokio::test(start_paused = true)]
async fn a_public_repo_gets_no_words_of_a_review() {
    for words in [
        "The criterion \"Visa works\" isn't met",
        "The story PAY-1 says that V&#105;sa works",
        "It should take the cards that the story names",
    ] {
        let part = told(true, [small(words)]).await;
        let proof = "* Criterion 1: no proof. cruisectl can't find the test that the reviewing \
            agent names at this commit.\n";
        assert!(part.contains(proof), "{part}");
        assert!(part.contains("* `src/pay.rs`, line 2. Open.\n"), "{part}");
        assert!(
            part.contains("what the agents say about this stays"),
            "{part}"
        );
        for word in ["isa", "says that", "should take", "The form"] {
            assert!(!part.contains(word), "{word} is in:\n{part}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_public_repo_gets_no_reason_for_a_rejection() {
    let turns = [
        finds_one(),
        rejects("The story only says Visa works"),
        says("gone"),
    ];
    let part = told(true, turns).await;

    let line = "Rejected by the agent that wrote the change, and the reviewer agrees.\n";
    assert!(part.contains(line), "{part}");
    assert!(!part.contains("Visa"), "{part}");
}

/// What the first agent says is no reason to hide the places of the second one.
#[tokio::test(start_paused = true)]
async fn in_public_the_places_stay_without_the_words_of_the_writer() {
    for (title, summary) in [
        ("Pay by card", "It logs Hunt~~er~~22"),
        // Only together with our own words before it, this is the title.
        ("Check cards", "Cards are taken"),
    ] {
        let said = json!({ "title": "", "summary": summary, "sections": [] });
        let turns = [Turn::plans(), says_about(&said), small("It forgets yen")];
        let plan = Plan {
            is_public: true,
            ..with_message("Change by an agent")
        };
        let team = Team::new(turns);
        team.hidden.add(vec![Secret::new("Hunter22")]);
        team.change_story(|story| story.title = title.into());
        let stage = Stage::with_team(plan, settings(), Some(team));
        stage.start().await;
        let id = stage.works.add(new_work(1)).await.expect("add");

        let part = part_of(&stage, id).await;

        assert!(!part.contains("Hunt") && !part.contains("taken"), "{part}");
        assert!(part.contains("cruisectl left its words out"), "{part}");
        assert!(part.contains("* `src/pay.rs`, line 2. Open.\n"), "{part}");
    }
}

#[tokio::test(start_paused = true)]
async fn words_that_still_show_something_private_are_left_out() {
    let part = told(false, [small("It logs Hunt~~er~~22")]).await;

    assert!(!part.contains("Hunt"), "{part}");
    assert!(part.contains("found 1 point: 1 open."), "{part}");
    assert!(part.contains("cruisectl left their words out"), "{part}");
    let proof = "* Criterion 1: no proof. cruisectl can't find the test that the reviewing agent";
    assert!(part.contains(proof), "{part}");
}

/// What the description would say now about this work.
async fn text_for(stage: &Stage, saved: &SavedWork) -> String {
    match written_for(stage, saved).await {
        Ok(Written {
            deed: LoopDeed::Describe { part, .. },
            ..
        }) => part,
        _ => panic!("no text"),
    }
}

async fn written_for(stage: &Stage, saved: &SavedWork) -> Result<Written, Failure> {
    let steps = stage.steps(saved.work.id).into_iter();
    let mut steps = steps.filter_map(|line| match line.part {
        StepPart::Began(record) if record.step == Step::Describe => Some(record),
        _ => None,
    });
    let mut record = steps.next_back().expect("a description");
    record.before.head.clone_from(&saved.work.pushed);
    stage.words().deed(saved, &record).await
}

/// Nobody may take a review that can't be read for one that found nothing, or for none.
#[tokio::test(start_paused = true)]
async fn a_review_that_is_not_whole_is_not_known() {
    let unknown = "cruisectl doesn't know whether another agent has reviewed it.";
    let (stage, id) = reviewed(false, [finds_nothing()]).await;
    let part = part_of(&stage, id).await;
    assert!(part.contains("found nothing to change"), "{part}");

    let mut without = stage.saved(id);
    without.work.rejected.push(Rejection {
        point: Open::Finding(FindingId("lost".into())),
        reason: "It is fine".into(),
    });
    let part = text_for(&stage, &without).await;
    assert!(part.contains(unknown), "{part}");

    {
        let mut store = stage.store.lock().expect("the store");
        let mut notes = store.notes(NoteKind::Finding, id).expect("load").items;
        notes.push(Note {
            id: "f1".into(),
            version: 99,
            json: json!("?"),
        });
        store
            .save_notes(NoteKind::Finding, id, &notes)
            .expect("save");
    }
    let part = text_for(&stage, &stage.saved(id)).await;
    assert!(part.contains(unknown), "{part}");
}

#[tokio::test(start_paused = true)]
async fn a_review_of_an_older_commit_says_nothing_about_this_one() {
    let (stage, id) = reviewed(false, [finds_nothing()]).await;
    stage.until_phase(id, Phase::Clean).await;
    let mut saved = stage.saved(id);
    saved.work.pushed = Some(Sha("newer".into()));

    let part = text_for(&stage, &saved).await;

    assert!(
        part.contains("No other agent has reviewed it yet."),
        "{part}"
    );
    assert!(!part.contains("The form"), "{part}");
}

/// No answer of the reviewer is about it.
#[tokio::test(start_paused = true)]
async fn a_criterion_that_changed_after_the_review_has_no_proof() {
    let (stage, id) = shown(false).await;
    let part = part_of(&stage, id).await;
    assert!(part.contains(&format!("* `Visa works`: {HERE}")), "{part}");
    let team = stage.team.as_ref().expect("a team");
    team.change_story(|story| story.criteria = vec!["Yen work".into(), "Visa works".into()]);

    stage.until_step(id, Step::Describe).await;
    let part = part_of(&stage, id).await;

    let expected = format!(
        "\n1 of 2 acceptance criteria have a proof at this commit. The reviewing agent named what \
         shows them, and cruisectl looked whether that is there and passed.\n\n* `Yen work`: no \
         proof. It is new or has changed, and the reviewing agent hasn't seen it like this.\n\
         * `Visa works`: {HERE}"
    );
    assert!(part.contains(&expected), "{part}");
}

const WHOSE: &str = "these are the criteria that the reviewing agent had.";

const HERE: &str = "the test `pays` in `src/pay.rs`, line 3, passed on the computer of the person \
    who started the agent.\n";

/// The commit has the test that the reviewer names, and our own run has seen it.
async fn shown(is_public: bool) -> (Stage, WorkId) {
    let message = if is_public {
        "Change by an agent"
    } else {
        "PAY-1 Pay by card"
    };
    let plan = Plan {
        is_public,
        message: Some(message.into()),
        ..with_test()
    };
    office_in(plan, [finds_nothing()]).await
}

/// Colleagues without cruisectl have to be able to follow it.
#[tokio::test(start_paused = true)]
async fn people_read_what_shows_a_criterion() {
    for (is_public, name) in [(false, "`Visa works`"), (true, "Criterion 1")] {
        let (stage, id) = shown(is_public).await;
        let part = part_of(&stage, id).await;
        assert!(part.contains(&format!("* {name}: {HERE}")), "{part}");
        assert!(part.contains("nothing that is left to do"), "{part}");
        assert_eq!(part.contains("Visa"), !is_public, "{part}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_criterion_without_a_proof_is_left_to_do() {
    let part = told(false, [finds_nothing()]).await;
    assert!(part.contains("* `Visa works`: no proof."), "{part}");
    assert!(!part.contains("nothing that is left to do"), "{part}");
}

/// With no command for the tests, only the log of a job of CI can name them.
async fn only_in_ci() -> (Stage, WorkId) {
    let plan = Plan {
        has_no_tests: true,
        message: Some("PAY-1 Pay by card".into()),
        logs: BTreeMap::from([(1, log(&["test pays ... ok"]))]),
        ..with_test()
    };
    office_in(plan, [finds_nothing()]).await
}

const IN_CI: &str = "* `Visa works`: the test `pays` in `src/pay.rs`, line 3, passed in the CI job \
    `build`.\n";

#[tokio::test(start_paused = true)]
async fn the_text_names_the_job_that_has_seen_a_test() {
    let (stage, id) = only_in_ci().await;
    let part = part_of(&stage, id).await;
    assert!(part.contains(IN_CI), "{part}");
}

/// Just after the end of a job, GitHub often has none yet, and nobody writes the text again.
#[tokio::test(start_paused = true)]
async fn the_text_waits_for_a_log_that_comes_in_a_moment() {
    let (stage, id) = only_in_ci().await;
    part_of(&stage, id).await;
    let refused = || PortError::Refused("GitHub doesn't show it.".into());
    // The first look at each of the two jobs.
    stage.world.truth().plan.bad_logs = vec![refused(), refused()];

    let part = text_for(&stage, &stage.saved(id)).await;

    assert!(part.contains(IN_CI), "{part}");
}

#[tokio::test(start_paused = true)]
async fn a_log_that_nobody_can_read_is_told_in_the_text() {
    let (stage, id) = only_in_ci().await;
    part_of(&stage, id).await;
    stage.world.truth().plan.logs.clear();
    let began = Instant::now();

    let part = text_for(&stage, &stage.saved(id)).await;

    let unread = "* `Visa works`: no proof. cruisectl couldn't find out about the test `pays` in \
        `src/pay.rs`.\n";
    assert!(part.contains(unread), "{part}");
    assert!(began.elapsed() < Duration::from_secs(30));
}

/// Somebody else can push while the text is written.
#[tokio::test(start_paused = true)]
async fn checks_of_a_newer_commit_say_nothing_about_this_one() {
    let (stage, id) = only_in_ci().await;
    let part = part_of(&stage, id).await;
    assert!(part.contains(IN_CI), "{part}");
    for commit in stage.world.truth().remote.values_mut() {
        commit.sha = Sha("of a colleague".into());
    }

    let part = text_for(&stage, &stage.saved(id)).await;

    assert!(!part.contains(IN_CI), "{part}");
    assert!(part.contains("couldn't find out about the test"), "{part}");
}

/// The disk can be slow, or Git busy.
#[tokio::test(start_paused = true)]
async fn the_text_waits_for_a_slow_disk() {
    let plan = Plan {
        tests_take: Some(Duration::from_secs(40)),
        message: Some("PAY-1 Pay by card".into()),
        ..with_test()
    };
    let (stage, id) = office_in(plan, [finds_nothing()]).await;
    let part = part_of(&stage, id).await;
    assert!(part.contains(&format!("* `Visa works`: {HERE}")), "{part}");
}

#[tokio::test(start_paused = true)]
async fn the_text_does_not_wait_long_for_the_story() {
    let (stage, id) = reviewed(false, [finds_nothing()]).await;
    stage.until_phase(id, Phase::Clean).await;
    let team = stage.team.as_ref().expect("a team");
    team.is_silent.store(true, Ordering::Relaxed);
    let began = Instant::now();

    let part = text_for(&stage, &stage.saved(id)).await;

    assert!(part.contains(WHOSE), "{part}");
    assert!(part.contains("* Criterion 1: no proof."), "{part}");
    assert!(began.elapsed() < Duration::from_secs(60));
}

/// Whoever reads that nothing is left takes the change as it is.
#[tokio::test(start_paused = true)]
async fn nothing_is_called_done_while_nobody_can_read_the_story() {
    let (stage, id) = shown(false).await;
    stage.until_phase(id, Phase::Clean).await;
    let team = stage.team.as_ref().expect("a team");
    team.is_silent.store(true, Ordering::Relaxed);

    let part = text_for(&stage, &stage.saved(id)).await;

    assert!(part.contains(&format!("* Criterion 1: {HERE}")), "{part}");
    assert!(!part.contains("nothing that is left to do"), "{part}");
}

/// As long as the board tells of no change, these are the ones of now.
#[tokio::test(start_paused = true)]
async fn criteria_that_were_read_before_count_while_jira_is_silent() {
    let (stage, id) = shown(false).await;
    stage.until_phase(id, Phase::Clean).await;
    let team = stage.team.as_ref().expect("a team");
    team.is_silent.store(true, Ordering::Relaxed);
    *team.known.lock().expect("criteria") = Some(vec!["Visa works".into()]);

    let part = text_for(&stage, &stage.saved(id)).await;

    assert!(part.contains(&format!("* `Visa works`: {HERE}")), "{part}");
    assert!(part.contains("nothing that is left to do"), "{part}");
}

#[tokio::test(start_paused = true)]
async fn a_text_without_the_story_is_written_anew_once_jira_answers() {
    let (stage, id) = shown(false).await;
    part_of(&stage, id).await;
    let team = stage.team.as_ref().expect("a team");
    team.is_silent.store(true, Ordering::Relaxed);
    *team.known.lock().expect("criteria") = Some(vec!["Yen work".into()]);
    stage.until_step(id, Step::Describe).await;
    // Something changed again, and nobody can read what.
    *team.known.lock().expect("criteria") = None;
    let part = part_of(&stage, id).await;
    assert!(part.contains(WHOSE), "{part}");
    assert_eq!(stage.work(id).described_criteria, None);

    team.change_story(|story| story.criteria = vec!["Yen work".into()]);
    team.is_silent.store(false, Ordering::Relaxed);
    stage.until_step(id, Step::Describe).await;
    let part = part_of(&stage, id).await;

    assert!(part.contains("* `Yen work`: no proof."), "{part}");
    let now = Some(vec![CriterionId::of("Yen work")]);
    assert_eq!(stage.work(id).described_criteria, now);
}

/// Each new text looks like news to those who read it.
#[tokio::test(start_paused = true)]
async fn a_text_that_is_still_right_is_not_written_again() {
    let hour = Duration::from_secs(60 * 60);
    let (stage, id) = shown(false).await;
    let count = || {
        let steps = stage.steps(id).into_iter();
        let is_text = |part: &StepPart| matches!(part, StepPart::Began(record) if record.step == Step::Describe);
        steps.filter(|line| is_text(&line.part)).count()
    };
    part_of(&stage, id).await;
    sleep(hour).await;
    let before = count();
    let team = stage.team.as_ref().expect("a team");
    team.change_story(|story| story.criteria = vec!["Yen work".into()]);

    sleep(3 * hour).await;

    assert_eq!(count(), before + 1);
}

/// Without a review it names none of them, so it would be written again for ever.
#[tokio::test(start_paused = true)]
async fn a_text_without_a_review_is_right_for_the_criteria_of_now() {
    let (stage, id) = shown(false).await;
    part_of(&stage, id).await;
    let mut saved = stage.saved(id);
    saved.work.pushed = Some(Sha("newer".into()));

    let written = written_for(&stage, &saved).await.expect("a text");

    let now = vec![CriterionId::of("Visa works")];
    assert_eq!(written.criteria, Some(now));
}

/// Everybody can find it by this name.
#[tokio::test(start_paused = true)]
async fn in_public_a_test_keeps_its_name_also_if_the_story_has_the_same() {
    let plan = Plan {
        is_public: true,
        message: Some("Change by an agent".into()),
        ..with_test()
    };
    let team = Team::new([Turn::plans(), Turn::builds("+form"), finds_nothing()]);
    team.change_story(|story| story.title = "Src pay".into());
    let stage = Stage::with_team(plan, settings(), Some(team));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");

    let part = part_of(&stage, id).await;

    assert!(part.contains(&format!("* Criterion 1: {HERE}")), "{part}");
}

/// The name is there without the words of the agents too, so they tell nothing by it.
#[tokio::test(start_paused = true)]
async fn in_public_harmless_words_stay_beside_a_name_like_the_story() {
    let plan = Plan {
        is_public: true,
        message: Some("Change by an agent".into()),
        ..with_test()
    };
    let summary = "It adds `<b>` and 5 \\* 3";
    let said = json!({ "title": "", "summary": summary, "sections": [] });
    let team = Team::new([Turn::plans(), says_about(&said), finds_nothing()]);
    team.change_story(|story| story.title = "Src pay".into());
    let stage = Stage::with_team(plan, settings(), Some(team));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");

    let part = part_of(&stage, id).await;

    assert!(part.contains("It adds `<b>`"), "{part}");
    assert!(part.contains("the test `pays` in `src/pay.rs`"), "{part}");
}

/// Our text isn't there any more then, so it would be tried again and again.
#[tokio::test(start_paused = true)]
async fn a_text_that_somebody_has_changed_is_tried_only_once_after_new_criteria() {
    let hour = Duration::from_secs(60 * 60);
    let (stage, id) = shown(false).await;
    part_of(&stage, id).await;
    let words = Some("words of somebody".to_string());
    {
        let mut truth = stage.world.truth();
        truth.plan.has_editors = true;
        truth.prs[0].part.clone_from(&words);
    }
    let count = || {
        let steps = stage.steps(id).into_iter();
        let is_text = |part: &StepPart| matches!(part, StepPart::Began(record) if record.step == Step::Describe);
        steps.filter(|line| is_text(&line.part)).count()
    };
    let before = count();
    let team = stage.team.as_ref().expect("a team");
    team.change_story(|story| story.criteria = vec!["Yen work".into()]);

    sleep(3 * hour).await;

    assert_eq!(count(), before + 1);
    assert_eq!(stage.world.truth().prs[0].part, words);
}

/// A text that takes long, since GitHub doesn't show the logs yet.
async fn waiting_text() -> (Stage, WorkId, String) {
    let (stage, id) = only_in_ci().await;
    let before = part_of(&stage, id).await;
    let refused = || PortError::Refused("GitHub doesn't show it.".into());
    stage.world.truth().plan.bad_logs = (0..5).map(|_| refused()).collect();
    let team = stage.team.as_ref().expect("a team");
    team.change_story(|story| story.criteria = vec!["Visa works".into(), "Yen work".into()]);
    stage.until_step(id, Step::Describe).await;
    sleep(Duration::from_secs(4)).await;
    (stage, id, before)
}

#[tokio::test(start_paused = true)]
async fn a_text_that_people_read_by_now_stays_as_it_is() {
    let (stage, id, before) = waiting_text().await;
    stage.world.truth().plan.is_sent = true;

    sleep(Duration::from_secs(600)).await;

    let part = stage.world.truth().prs[0].part.clone();
    assert_eq!(part.as_ref(), Some(&before));

    // It isn't ready after all.
    stage.world.truth().plan.is_sent = false;
    assert_eq!(stage.work(id).described, None);
}

#[tokio::test(start_paused = true)]
async fn a_text_that_came_too_late_is_not_sent() {
    let push = |truth: &mut Truth| {
        for commit in truth.remote.values_mut() {
            commit.sha = Sha("of a colleague".into());
        }
    };
    let close = |truth: &mut Truth| truth.prs[0].state = State::Closed(Timestamp::UNIX_EPOCH);
    for change in [push as fn(&mut Truth), close] {
        let (stage, id, before) = waiting_text().await;
        change(&mut stage.world.truth());

        sleep(Duration::from_secs(60)).await;

        let part = stage.world.truth().prs[0].part.clone();
        assert_eq!(part.as_ref(), Some(&before));
        // Otherwise a later text would look for this one, and take an edit of somebody for it.
        assert!(is_kept_as_unsent(&stage, id));
    }
}

fn is_kept_as_unsent(stage: &Stage, id: WorkId) -> bool {
    let store = stage.store.lock().expect("the store");
    let notes = store.notes(NoteKind::Proof, id).expect("load").items;
    let mut notes = notes.iter();
    let kept = notes.find(|note| note.id == "pr-text").expect("our text");
    kept.json["draft"]["is_unsent"] == true
}

/// The last look before it is sent got no answer, so it surely never went out.
#[tokio::test(start_paused = true)]
async fn a_text_whose_last_look_got_no_answer_is_sent_later() {
    let (stage, id, _) = waiting_text().await;
    stage.world.truth().plan.bad_read = Some(PortError::NoAnswer("GitHub is slow.".into()));

    while !is_kept_as_unsent(&stage, id) {
        sleep(SHORT / 10).await;
        let part = stage.world.truth().prs[0].part.clone().expect("our part");
        assert!(!part.contains("Yen work"), "nobody knew that it never left");
    }

    sleep(Duration::from_secs(10 * 60)).await;
    let part = stage.world.truth().prs[0].part.clone().expect("our part");
    assert!(part.contains("* `Yen work`: "), "{part}");
}

#[tokio::test(start_paused = true)]
async fn a_text_that_waits_holds_up_no_end() {
    let (stage, id) = shown(false).await;
    part_of(&stage, id).await;
    stage.world.truth().plan.tests_take = Some(Duration::from_secs(3600));
    let team = stage.team.as_ref().expect("a team");
    team.change_story(|story| story.criteria = vec!["Visa works".into(), "Yen work".into()]);
    stage.until_step(id, Step::Describe).await;
    let began = Instant::now();

    stage.works.close().await;

    assert!(began.elapsed() < Duration::from_secs(5));
}

#[tokio::test(start_paused = true)]
async fn the_text_does_not_wait_long_for_a_commit_that_nobody_can_read() {
    let (stage, id) = shown(false).await;
    part_of(&stage, id).await;
    stage.world.truth().plan.has_no_commits = true;
    let began = Instant::now();

    let part = text_for(&stage, &stage.saved(id)).await;

    assert!(part.contains("couldn't find out about the test"), "{part}");
    assert!(began.elapsed() < Duration::from_secs(30));
}

#[tokio::test(start_paused = true)]
async fn no_text_takes_longer_than_two_minutes() {
    let (stage, id) = shown(false).await;
    part_of(&stage, id).await;
    stage.world.truth().plan.tests_take = Some(Duration::from_secs(3600));
    let team = stage.team.as_ref().expect("a team");
    // This time counts too.
    *team.story_takes.lock().expect("a time") = Duration::from_secs(29);
    let began = Instant::now();

    let part = text_for(&stage, &stage.saved(id)).await;

    assert!(part.contains("couldn't find out about the test"), "{part}");
    assert!(began.elapsed() < Duration::from_secs(124));
}

/// Nobody writes it again later, so it would say for good that nobody knows.
#[tokio::test(start_paused = true)]
async fn there_is_no_text_while_github_does_not_show_the_checks() {
    let (stage, id) = shown(false).await;
    part_of(&stage, id).await;
    stage.world.truth().plan.bad_read = Some(PortError::Offline);

    let failure = written_for(&stage, &stage.saved(id)).await;

    let failure = failure.err().expect("no text");
    assert!(failure.again, "{failure:?}");
}
