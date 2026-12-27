//! `:ready` for a selection or a sprint: the user knows the number of checks before the
//! first one, and one command ends them all.

use serde_json::json;

use super::check::{answer, checker, done, failed};
use super::*;
use crate::domain::{ChecksUnderWay, MOST_CHECKS, Readiness, StoryKey};
use crate::engine::core::tests::noted::run_sql;
use crate::ports::PortError;

const CHECKS: Uuid = Uuid::from_u128(19);
/// Only an AI can tell about these.
const FIRST: &str = "PAY-155";
const SECOND: &str = "PAY-160";
const THIRD: &str = "PAY-161";
/// It has no criteria, so it costs nothing.
const BARE: &str = "PAY-157";

fn keys(names: &[&str]) -> Vec<StoryKey> {
    names.iter().map(|name| StoryKey((*name).into())).collect()
}

fn many(names: &[&str]) -> AiRequest {
    AiRequest::CheckMany {
        id: CHECKS,
        stories: keys(names),
        agreed: None,
    }
}

fn agreed(names: &[&str]) -> AiRequest {
    AiRequest::CheckMany {
        id: CHECKS,
        stories: keys(names),
        agreed: Some(target(Program::Claude)),
    }
}

fn asked(answer: StoryAnswer) -> (String, Vec<StoryKey>) {
    match answer {
        StoryAnswer::NeedsChecks {
            question,
            target: whom,
            stories,
        } => {
            assert_eq!(*whom, target(Program::Claude));
            (question, stories)
        }
        other => panic!("a question, not {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn the_question_names_the_number_of_checks_and_nothing_starts_before_it() {
    let a = checker().await;

    let (question, stories) = asked(a.ask(many(&[FIRST, BARE, SECOND, FIRST])).await);

    assert_eq!(
        question,
        "Check 2 stories with Claude Code?\n\
         That starts 2 checks, one after the other. Each one takes 3 minutes at most and counts \
         towards your usage. If an answer can't be used, the AI is asked once more. cruisectl \
         can't see how much of your usage is left.\n\
         :ready stop ends them all.\n\
         1 more needs no check: 1 unclear."
    );
    assert_eq!(stories, keys(&[FIRST, SECOND]));
    assert!(a.ai.runs().is_empty());
    assert_eq!(a.w.t.now().checks, None);
}

#[tokio::test(start_paused = true)]
async fn the_first_time_the_question_also_says_where_the_texts_go() {
    let a = author_with("").await;

    let (question, stories) = asked(a.ask(many(&[FIRST])).await);

    assert!(
        question.starts_with("May Claude Code check whether stories of PAY are ready?"),
        "{question}"
    );
    assert!(question.contains("They go to: Anthropic"), "{question}");
    assert!(question.contains("That starts 1 check."), "{question}");
    assert_eq!(stories, keys(&[FIRST]));

    a.ai.say(Ok(answer("ready", "", &[])));
    let text = done(a.ask(agreed(&[FIRST])).await);
    assert_eq!(text, "1 story is checked: 1 ready.");
}

#[tokio::test(start_paused = true)]
async fn after_a_yes_each_story_is_checked_once() {
    let a = checker().await;
    a.ai.say(Ok(answer("ready", "", &[])));
    a.ai.say(Ok(answer("unclear", "Who pays?", &["Who pays?"])));

    let text = done(a.ask(agreed(&[FIRST, SECOND])).await);

    assert_eq!(text, "2 stories are checked: 1 ready, 1 unclear.");
    assert_eq!(a.w.t.story(FIRST).readiness, Readiness::Ready);
    assert!(a.w.t.story(SECOND).mark.is_some());
    assert_eq!(a.w.t.now().checks, None);

    let text = done(a.ask(many(&[FIRST, SECOND])).await);
    assert_eq!(
        text,
        "None of these stories needs a check: 1 ready, 1 unclear."
    );
    assert_eq!(a.ai.runs().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn every_window_sees_how_far_they_are_and_can_end_them_all() {
    let a = checker().await;
    a.ai.say(Ok(answer("ready", "", &[])));
    a.ai.take(60);
    let checking = a.start(agreed(&[FIRST, SECOND, THIRD])).await;
    let how_far = |done| Some(ChecksUnderWay { done, all: 3 });
    assert_eq!(a.w.t.now().checks, how_far(0));
    wait_ms(61_000).await;
    assert_eq!(a.w.t.now().checks, how_far(1));

    assert_eq!(done(a.ask(AiRequest::StopChecks).await), "");

    assert_eq!(
        done(checking.await.expect("no panic")),
        "You stopped the checks. 1 of 3 stories is checked: 1 ready."
    );
    assert_eq!(a.w.t.now().checks, None);
    assert_eq!(a.ai.runs().len(), 2, "the third one never began");
    assert_eq!(a.w.t.story(FIRST).readiness, Readiness::Ready);
    assert_eq!(a.w.t.story(SECOND).mark, None);
}

#[tokio::test(start_paused = true)]
async fn the_same_command_also_ends_a_single_check() {
    let a = checker().await;
    a.ai.take(60);
    let one = AiRequest::Check {
        id: Uuid::from_u128(9),
        story: StoryKey(FIRST.into()),
        agreed: None,
    };
    let checking = a.start(one).await;

    done(a.ask(AiRequest::StopChecks).await);

    assert_eq!(
        failed(checking.await.expect("no panic")),
        "You stopped the AI."
    );
    let text = done(a.ask(AiRequest::StopChecks).await);
    assert_eq!(text, "No story is being checked.");
}

#[tokio::test(start_paused = true)]
async fn an_ai_that_looks_for_stories_goes_on() {
    let a = author().await;
    a.ai.take(60);
    let looking = a
        .start(AiRequest::Suggest {
            id: Uuid::from_u128(8),
            epic: None,
            agreed: Some(target(Program::Claude)),
        })
        .await;

    let text = done(a.ask(AiRequest::StopChecks).await);

    assert_eq!(text, "No story is being checked.");
    assert!(!looking.is_finished());
}

#[tokio::test(start_paused = true)]
async fn only_one_list_of_stories_is_checked_at_a_time() {
    let a = checker().await;
    a.ai.take(60);
    a.ai.say(Ok(answer("ready", "", &[])));
    let checking = a.start(agreed(&[FIRST])).await;

    for second in [many(&[SECOND]), agreed(&[SECOND])] {
        let why = failed(a.ask(second).await);
        assert_eq!(
            why,
            "Several stories are being checked already. :ready stop ends that."
        );
    }

    done(checking.await.expect("no panic"));
    assert_eq!(a.ai.runs().len(), 1);
}

/// Without a login or at the end of the usage, every other check would fail too.
#[tokio::test(start_paused = true)]
async fn an_ai_that_does_not_work_ends_the_rest() {
    let a = checker().await;
    a.ai.say(Ok(answer("ready", "", &[])));
    a.ai.say(Err(AiError::Failed {
        program: Program::Claude,
        code: Some(1),
    }));

    let why = failed(a.ask(agreed(&[FIRST, SECOND, THIRD])).await);

    assert!(
        why.starts_with(
            "Only 1 of 3 stories is checked: 1 ready. The rest isn't: Claude Code stopped with an \
             error"
        ),
        "{why}"
    );
    assert!(
        why.ends_with("The same command again goes on with the rest."),
        "{why}"
    );
    assert_eq!(a.ai.runs().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn one_useless_answer_ends_nothing_but_two_in_a_row_do() {
    let useless = || Err(AiError::Unusable(Program::Claude));
    let a = checker().await;
    a.ai.say(useless());
    a.ai.say(Ok(answer("ready", "", &[])));

    let why = failed(a.ask(agreed(&[FIRST, SECOND])).await);

    assert_eq!(
        why,
        "1 of 2 stories is checked: 1 ready. PAY-155 isn't: Claude Code gave no usable answer. \
         Try again."
    );

    let a = checker().await;
    a.ai.say(useless());
    a.ai.say(useless());
    let why = failed(a.ask(agreed(&[FIRST, SECOND, THIRD])).await);
    assert!(why.starts_with("None of 3 stories is checked: "), "{why}");
    assert_eq!(a.ai.runs().len(), 2);
}

/// A useless answer costs as much as a good one.
#[tokio::test(start_paused = true)]
async fn a_good_answer_in_between_starts_the_count_again() {
    let a = checker().await;
    a.ai.say(Err(AiError::Unusable(Program::Claude)));
    a.ai.say(Ok(answer("ready", "", &[])));
    a.ai.say(Err(AiError::Unusable(Program::Claude)));

    let why = failed(a.ask(agreed(&[FIRST, SECOND, THIRD])).await);

    assert!(
        why.starts_with("1 of 3 stories is checked: 1 ready."),
        "{why}"
    );
    assert!(why.contains("2 aren't, such as PAY-155: "), "{why}");
    assert_eq!(a.ai.runs().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn a_story_that_can_not_be_read_is_named_and_not_paid_for() {
    let a = checker().await;

    let (question, stories) = asked(a.ask(many(&["PAY-9999", FIRST])).await);

    assert_eq!(stories, keys(&[FIRST]));
    let last = question.lines().last().expect("a line");
    assert!(
        last.starts_with("PAY-9999 can't be checked: "),
        "{question}"
    );
    let why = failed(a.ask(many(&["PAY-9999"])).await);
    assert!(why.starts_with("PAY-9999 can't be checked: "), "{why}");
}

/// Otherwise the user would wait for each of them.
#[tokio::test(start_paused = true)]
async fn without_jira_nothing_is_asked() {
    let a = checker().await;
    a.w.t.fake.on_story(failing(PortError::Offline));

    let why = failed(a.ask(many(&[FIRST, SECOND, BARE])).await);

    assert_eq!(why, PortError::Offline.to_string());
    assert!(a.ai.runs().is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_ai_that_is_forbidden_meanwhile_gets_no_more() {
    let a = checker().await;
    a.ai.take(60);
    a.ai.say(Ok(answer("ready", "", &[])));
    let checking = a.start(agreed(&[FIRST, SECOND])).await;

    let file = a.w.t.dir.path().join("settings.toml");
    std::fs::write(file, "[ai]\nprograms = [\"copilot\"]").expect("write");

    let why = failed(checking.await.expect("no panic"));
    assert!(why.starts_with("Only 1 of 2 stories is checked"), "{why}");
    assert_eq!(a.ai.runs().len(), 1);
}

/// The yes was about this program at this address.
#[tokio::test(start_paused = true)]
async fn a_yes_to_one_ai_sends_nothing_to_another() {
    let a = author_with("[ai]\nprograms = [\"copilot\", \"claude\"]").await;
    let mut whom = target(Program::Claude);
    whom.services = vec!["https://ai.example.com".into()];
    let request = AiRequest::CheckMany {
        id: CHECKS,
        stories: keys(&[FIRST, SECOND]),
        agreed: Some(whom),
    };

    let why = failed(a.ask(request).await);

    assert!(why.contains("Your settings have changed"), "{why}");
    assert!(a.ai.runs().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_whole_backlog_is_too_much() {
    let a = checker().await;
    let names: Vec<String> = (0..=MOST_CHECKS).map(|n| format!("PAY-{n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();

    for request in [many(&names), agreed(&names)] {
        let why = failed(a.ask(request).await);
        assert_eq!(
            why,
            "These are 51 stories, and at most 50 can be checked at once. Select fewer with v."
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_story_that_changes_during_its_check_counts_as_changed() {
    let a = checker().await;
    a.ai.take(60);
    a.ai.say(Ok(answer("ready", "", &[])));
    let checking = a.start(agreed(&[FIRST])).await;

    a.change(FIRST).await;

    let text = done(checking.await.expect("no panic"));
    assert_eq!(
        text,
        "1 story is checked: 1 changed during the check. The same command again checks what has changed."
    );
}

#[tokio::test(start_paused = true)]
async fn reading_the_stories_can_be_stopped_too() {
    let a = checker().await;
    a.w.t.fake.on_story(after(30));
    let reading = a.begin(many(&[FIRST, SECOND]));
    wait_ms(10).await;

    done(a.ask(AiRequest::StopChecks).await);

    assert_eq!(
        done(reading.await.expect("no panic")),
        "You stopped it, so nothing was checked."
    );
    // It leaves nothing behind that would refuse the next list.
    a.w.t.fake.on_story(after(0));
    asked(a.ask(many(&[FIRST])).await);
}

/// They could hold the answer to what is unclear.
#[tokio::test(start_paused = true)]
async fn without_its_comments_a_story_is_named_and_the_others_go_on() {
    let a = checker().await;
    a.w.t.fake.hide_comments();

    let why = failed(a.ask(many(&[FIRST, SECOND])).await);

    assert!(
        why.starts_with("2 can't be checked, such as PAY-155: "),
        "{why}"
    );
}

/// Somebody else may write a story in between.
#[tokio::test(start_paused = true)]
async fn another_ai_gets_its_turn_between_two_checks() {
    let a = checker().await;
    a.agree_to_both();
    a.ai.take(60);
    a.ai.say(Ok(answer("ready", "", &[])));
    let checking = a.start(agreed(&[FIRST, SECOND])).await;
    let writing = a.begin(write(NOTE));

    wait_ms(61_000).await;

    let order: Vec<bool> =
        a.ai.runs()
            .iter()
            .map(|(_, data)| data["note"].is_null())
            .collect();
    assert_eq!(order, [true, false], "{:?}", a.ai.runs());
    writing.await.expect("no panic");
    checking.await.expect("no panic");
}

impl Author {
    fn agree_to_both(&self) {
        let whom = target(Program::Claude);
        let consents = json!([
            {"account": null, "target": whom},
            {"account": null, "target": whom, "purpose": "Check"},
        ]);
        let file = self.w.t.dir.path().join("consents.json");
        std::fs::write(file, consents.to_string()).expect("write");
    }
}

/// Only tries of the AI cost something, and only they tell whether it works.
#[tokio::test(start_paused = true)]
async fn what_costs_nothing_does_not_count_as_a_try() {
    let useless = || Err(AiError::Unusable(Program::Claude));
    let a = checker().await;
    a.ai.say(useless());
    a.ai.say(useless());
    let list = [FIRST, BARE, "PAY-9999", SECOND, THIRD];
    failed(a.ask(agreed(&list)).await);
    assert_eq!(a.ai.runs().len(), 2, "the last one never began");

    let a = checker().await;
    a.ai.say(Ok(answer("ready", "", &[])));
    let why = failed(a.ask(agreed(&["PAY-9998", "PAY-9999", FIRST])).await);
    assert!(
        why.starts_with("1 of 3 stories is checked: 1 ready."),
        "{why}"
    );
}

/// The next story can still get a useful one.
#[tokio::test(start_paused = true)]
async fn whatever_is_wrong_with_one_answer_the_next_story_gets_its_try() {
    let odd = |readiness| answer(readiness, "", &[]);
    let wrong = [
        Err(AiError::TooSlow(Program::Claude)),
        Err(AiError::TooLarge(Program::Claude)),
        Ok(Answer::Checked(json!("ready"))),
        Ok(odd("perhaps")),
        Ok(Answer::Raw("It is ready.".into())),
    ];
    for answered in wrong {
        let a = checker().await;
        let shown = format!("{answered:?}");
        a.ai.say(answered);
        a.ai.say(Ok(answer("ready", "", &[])));

        let why = failed(a.ask(agreed(&[FIRST, SECOND])).await);

        assert!(
            why.starts_with("1 of 2 stories is checked: 1 ready."),
            "{shown}: {why}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn an_odd_answer_from_jira_is_about_one_story() {
    let a = checker().await;
    let odd = PortError::Other("Jira's answer couldn't be read.".into());
    a.w.t.fake.on_story(failing(odd));

    let why = failed(a.ask(many(&[FIRST, SECOND])).await);

    assert!(why.starts_with("2 can't be checked"), "{why}");
}

const FULL_DISK: &str = "\
    CREATE TRIGGER no_new BEFORE INSERT ON ready BEGIN SELECT RAISE(ABORT, 'full'); END; \
    CREATE TRIGGER no_other BEFORE UPDATE ON ready BEGIN SELECT RAISE(ABORT, 'full'); END;";

/// Otherwise each of them would be paid for again.
#[tokio::test(start_paused = true)]
async fn an_answer_that_can_not_be_saved_ends_the_rest() {
    let a = checker().await;
    a.ai.say(Ok(answer("ready", "", &[])));
    run_sql(&a.w.t, FULL_DISK);

    let why = failed(a.ask(agreed(&[FIRST, SECOND, THIRD])).await);

    assert_eq!(
        why,
        "Only 1 of 3 stories is checked: 1 ready. The rest isn't: The answers can't be saved, so \
         each check would have to be paid for again. Is the disk full? The same command again \
         goes on with the rest. Some of this couldn't be saved, so it's lost when the engine ends."
    );
    assert_eq!(a.ai.runs().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn nobody_is_asked_to_pay_for_answers_that_can_not_be_saved() {
    let a = checker().await;
    run_sql(&a.w.t, FULL_DISK);

    let why = failed(a.ask(many(&[BARE, FIRST])).await);

    assert!(why.starts_with("Nothing was checked. "), "{why}");
}

/// The user has paid for it too.
#[tokio::test(start_paused = true)]
async fn an_end_names_what_failed_before_it() {
    let useless = || Err(AiError::Unusable(Program::Claude));
    let before = "PAY-155 failed before: Claude Code gave no usable answer.";
    let a = checker().await;
    a.ai.say(useless());
    a.ai.say(Ok(answer("ready", "", &[])));
    a.ai.say(Err(AiError::Failed {
        program: Program::Claude,
        code: Some(1),
    }));
    let why = failed(a.ask(agreed(&[FIRST, SECOND, THIRD])).await);
    assert!(why.starts_with("Only 1 of 3 stories is checked"), "{why}");
    assert!(why.contains(before), "{why}");

    let a = checker().await;
    a.ai.say(useless());
    a.ai.take(60);
    let checking = a.start(agreed(&[FIRST, SECOND, THIRD])).await;
    wait_ms(61_000).await;
    done(a.ask(AiRequest::StopChecks).await);
    let why = failed(checking.await.expect("no panic"));
    assert!(why.starts_with("You stopped the checks."), "{why}");
    assert!(why.contains(before), "{why}");
}

#[tokio::test(start_paused = true)]
async fn an_engine_that_ends_does_not_blame_the_user() {
    let a = checker().await;
    a.ai.say(Ok(answer("ready", "", &[])));
    a.ai.take(60);
    let checking = a.start(agreed(&[FIRST, SECOND])).await;
    wait_ms(61_000).await;
    a.w.t.engine.give_up_waiting();
    assert_eq!(
        failed(checking.await.expect("no panic")),
        "cruisectl ended during the checks. 1 of 2 stories is checked: 1 ready. The same command \
         again goes on with the rest."
    );

    let a = checker().await;
    a.w.t.fake.on_story(after(30));
    let reading = a.begin(many(&[FIRST, SECOND]));
    wait_ms(10).await;
    a.w.t.engine.give_up_waiting();
    let why = failed(reading.await.expect("no panic"));
    assert_eq!(why, "cruisectl ended, so nothing was checked.");

    let a = checker().await;
    a.ai.take(60);
    let one = AiRequest::Check {
        id: Uuid::from_u128(9),
        story: StoryKey(FIRST.into()),
        agreed: None,
    };
    let checking = a.start(one).await;
    a.w.t.engine.give_up_waiting();
    let why = failed(checking.await.expect("no panic"));
    assert_eq!(why, "cruisectl ended while the AI was at work.");
}
