//! What people read in the pull request about the review of a second agent.

use serde_json::json;

use super::draft_tests::{says as says_about, with_message};
use super::proof_tests::{log, with_test};
use super::review_tests::{finding, finds_nothing, finds_one, office_in, rejects, review, says};
use super::*;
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

### Acceptance criteria

The acceptance criterion has no proof at this commit.

* `Visa works`: no proof. The commit doesn't have the test `pays` in `src/pay.rs`.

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
        let proof = "* Criterion 1: no proof. The commit doesn't have the test that the reviewing \
            agent names.\n";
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
    let proof =
        "* Criterion 1: no proof. The commit doesn't have the test that the reviewing agent";
    assert!(part.contains(proof), "{part}");
}

/// What the description would say now about this work.
async fn text_for(stage: &Stage, saved: &SavedWork) -> String {
    let steps = stage.steps(saved.work.id).into_iter();
    let mut steps = steps.filter_map(|line| match line.part {
        StepPart::Began(record) if record.step == Step::Describe => Some(record),
        _ => None,
    });
    let mut record = steps.next_back().expect("a description");
    record.before.head.clone_from(&saved.work.pushed);
    match stage.words().deed(saved, &record).await {
        Ok(LoopDeed::Describe { part, .. }) => part,
        _ => panic!("no text"),
    }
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

    let whose = "these are the criteria that the reviewing agent had.";
    assert!(part.contains(whose), "{part}");
    assert!(part.contains("* Criterion 1: no proof."), "{part}");
    assert!(began.elapsed() < Duration::from_secs(60));
}
