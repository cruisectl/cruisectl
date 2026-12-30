//! `:ready` for a selection or a sprint: the user knows the number of checks before the
//! first one, and one command ends them all.

use serde_json::json;

use super::check::{answer, checker, done, failed};
use super::*;
use crate::domain::{
    Actor, BoardId, ChecksUnderWay, JiraAccount, MOST_CHECKS, ManyStories, Readiness, StoryKey,
    StoryRequest,
};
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
    count(ManyStories::Selected(keys(names)))
}

fn count(of: ManyStories) -> AiRequest {
    AiRequest::CountChecks { id: CHECKS, of }
}

fn agreed(names: &[&str]) -> AiRequest {
    AiRequest::CheckMany {
        id: CHECKS,
        stories: keys(names),
        agreed: target(Program::Claude),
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
    assert!(a.w.t.now().is_at_work);

    assert_eq!(done(a.ask(AiRequest::StopChecks).await), "");

    assert_eq!(
        done(checking.await.expect("no panic")),
        "You stopped the checks. 1 of 3 stories is checked: 1 ready."
    );
    assert_eq!(a.w.t.now().checks, None);
    assert!(!a.w.t.now().is_at_work);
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
            "Only 1 of 3 stories is checked: 1 ready. The same command again goes on with the \
             rest. The checks ended: Claude Code stopped with an error"
        ),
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
    assert!(why.starts_with("None of 3 stories is checked. "), "{why}");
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
        agreed: whom,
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
    a.w.t.engine.sync().await;
    assert_eq!(a.w.t.now().checks, None, "nothing is checked yet");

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
        "Only 1 of 3 stories is checked: 1 ready. The same command again goes on with the rest. \
         Some of this couldn't be saved, so it's lost when the engine ends. The checks ended: The \
         answers can't be saved, so each check would have to be paid for again. Is the disk full?"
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

const SPRINT: u64 = 42;
const NEXT: u64 = 43;

/// In this order, with a story that somebody has started at the top.
fn plan_next_sprint(a: &Author, names: &[&str]) {
    let mut state = a.w.t.engine.lock();
    for story in &mut state.board.stories {
        let rank = names.iter().position(|name| story.key.0 == *name);
        let is_begun = story.key.0 == "PAY-142";
        story.sprint = (rank.is_some() || is_begun).then_some(NEXT);
        story.rank = rank.map_or(0, |rank| u32::try_from(rank).expect("few") + 1);
    }
}

#[tokio::test(start_paused = true)]
async fn a_sprint_is_checked_in_its_order_without_what_has_begun() {
    let a = checker().await;
    plan_next_sprint(&a, &[THIRD, FIRST, SECOND]);

    let (question, stories) = asked(a.ask(count(ManyStories::Sprint(NEXT))).await);

    assert_eq!(stories, keys(&[THIRD, FIRST, SECOND]));
    let start =
        "Sprint 43 has 3 stories that nobody has started.\nCheck 3 stories with Claude Code?";
    assert!(question.starts_with(start), "{question}");
}

/// The check of their story sees them.
#[tokio::test(start_paused = true)]
async fn a_sprint_is_checked_without_its_sub_tasks() {
    let a = checker().await;
    plan_next_sprint(&a, &[FIRST, SECOND]);
    for story in &mut a.w.t.engine.lock().board.stories {
        if story.key.0 == SECOND {
            story.sub_task_of = Some(StoryKey(FIRST.into()));
        }
    }

    let (question, stories) = asked(a.ask(count(ManyStories::Sprint(NEXT))).await);

    assert_eq!(stories, keys(&[FIRST]));
    let start = "Sprint 43 has 1 story that nobody has started.";
    assert!(question.starts_with(start), "{question}");
}

#[tokio::test(start_paused = true)]
async fn selected_stories_that_have_begun_are_left_out_and_named() {
    let a = checker().await;

    let (question, stories) = asked(a.ask(many(&[FIRST, "PAY-142"])).await);

    assert_eq!(stories, keys(&[FIRST]));
    assert!(
        question.starts_with(
            "1 of the 2 selected stories has started already, so only the others count here.\n"
        ),
        "{question}"
    );
    let text = done(a.ask(many(&["PAY-142", "PAY-151"])).await);
    assert_eq!(
        text,
        "All selected stories have started already, so there is nothing to check."
    );
}

/// Without them, every story looks as if nobody had started it.
#[tokio::test(start_paused = true)]
async fn without_the_columns_nothing_is_read_or_asked() {
    let a = checker().await;
    a.w.t.engine.lock().board.columns.clear();

    for of in [
        ManyStories::Sprint(SPRINT),
        ManyStories::Selected(keys(&[FIRST])),
    ] {
        let why = failed(a.ask(count(of)).await);
        assert!(
            why.starts_with("The columns of your board couldn't be read"),
            "{why}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_sprint_that_was_not_read_in_full_is_not_called_empty_or_complete() {
    let a = checker().await;
    a.w.t.fake.on_fetch(fake::missing(&[Some(NEXT)]));
    a.w.t.engine.sync().await;
    let (question, _) = asked(a.ask(count(ManyStories::Sprint(NEXT))).await);
    let line = "Sprint 43 couldn't be read, so there may be more.";
    assert_eq!(question.lines().nth(1), Some(line), "{question}");
    // Another one was read.
    let (question, _) = asked(a.ask(count(ManyStories::Sprint(SPRINT))).await);
    assert!(!question.contains("there may be more"), "{question}");

    plan_next_sprint(&a, &[BARE]);
    let text = done(a.ask(count(ManyStories::Sprint(NEXT))).await);
    assert_eq!(
        text,
        "Sprint 43 has 1 story that nobody has started. Sprint 43 couldn't be read, so there may \
         be more. This story needs no check: 1 unclear."
    );
    plan_next_sprint(&a, &[]);
    let why = failed(a.ask(count(ManyStories::Sprint(NEXT))).await);
    assert!(
        why.starts_with("Sprint 43 couldn't be read, so cruisectl can't tell what is left"),
        "{why}"
    );
    let text = done(a.ask(count(ManyStories::Sprint(SPRINT))).await);
    assert_eq!(
        text,
        "Nothing is left to check in Sprint 42: no story waits for its start."
    );
    let why = failed(a.ask(count(ManyStories::Sprint(7))).await);
    assert!(
        why.starts_with("Your board doesn't have this sprint"),
        "{why}"
    );
}

/// The user agreed to check stories that nobody had started.
#[tokio::test(start_paused = true)]
async fn a_story_that_somebody_starts_before_its_check_costs_nothing() {
    let a = checker().await;
    a.ai.take(60);
    a.ai.say(Ok(answer("ready", "", &[])));
    let checking = a.start(agreed(&[FIRST, SECOND])).await;
    let from = a.w.t.story(SECOND).status.name;
    a.w.t.moved_elsewhere(SECOND, &from, "In Progress").await;
    a.w.t.engine.sync().await;

    assert_eq!(
        done(checking.await.expect("no panic")),
        "1 of 2 stories is checked: 1 ready. 1 has started meanwhile, so it needs no check."
    );
    assert_eq!(a.ai.runs().len(), 1);
}

/// The user has agreed to exactly these.
#[tokio::test(start_paused = true)]
async fn a_story_that_the_board_does_not_have_any_more_is_still_checked() {
    let a = checker().await;
    a.ai.say(Ok(answer("ready", "", &[])));
    a.w.t.engine.lock().board.stories.clear();
    done(a.ask(agreed(&[FIRST])).await);

    let a = checker().await;
    a.ai.say(Ok(answer("ready", "", &[])));
    a.w.t.engine.lock().board.columns.clear();
    done(a.ask(agreed(&[FIRST])).await);
}

/// Nobody could tell where the command ends if something followed it.
#[tokio::test(start_paused = true)]
async fn a_command_to_type_is_the_last_thing_that_the_user_reads() {
    let error = AiError::Failed {
        program: Program::Claude,
        code: Some(1),
    };
    let last = error.to_string();
    let a = checker().await;
    a.ai.say(Err(AiError::Unusable(Program::Claude)));
    a.ai.say(Ok(answer("ready", "", &[])));
    a.ai.say(Err(error));

    let list = [FIRST, "PAY-142", SECOND, THIRD];
    let why = failed(a.ask(agreed(&list)).await);

    assert!(why.contains("PAY-155 failed before"), "{why}");
    assert!(why.contains("1 has started meanwhile"), "{why}");
    assert!(why.ends_with(&last), "{why}");
}

/// The same sprint and the same keys can be others there.
#[tokio::test(start_paused = true)]
async fn after_a_change_of_the_account_nothing_is_said_about_the_new_board() {
    let a = checker().await;
    plan_next_sprint(&a, &[]);
    let other = Some(JiraAccount {
        site: "other.example".into(),
        email: "alex@example.com".into(),
        board: BoardId::Jira(1),
    });

    for request in [
        count(ManyStories::Sprint(NEXT)),
        many(&["PAY-142"]),
        agreed(&["PAY-142"]),
    ] {
        let request = StoryRequest::Ai(request);
        let why = failed(a.w.t.engine.new_story(other.clone(), request).await);
        assert!(why.contains("the account changed"), "{why}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_batch_check_logs_each_checked_story_and_skips_known_ones() {
    let a = checker().await;

    let (_, stories) = asked(a.ask(many(&[FIRST, BARE, SECOND])).await);
    assert_eq!(stories, keys(&[FIRST, SECOND]));

    let lines = |a: &Author| {
        a.w.t
            .now()
            .log
            .iter()
            .map(|entry| {
                (
                    entry.actor.clone(),
                    entry.what.clone(),
                    entry.target.clone(),
                    entry.result.clone(),
                )
            })
            .collect::<Vec<_>>()
    };
    // Only the story decided by rules is logged before the user confirms the AI checks.
    assert_eq!(
        lines(&a),
        vec![(
            Actor::Me,
            "check a story".into(),
            Some(BARE.into()),
            "unclear".into(),
        )]
    );

    a.ai.say(Ok(answer("ready", "", &[])));
    a.ai.say(Ok(answer("too big", "Split into two.", &[])));
    done(a.ask(agreed(&[FIRST, SECOND])).await);

    assert_eq!(
        lines(&a),
        vec![
            (
                Actor::Me,
                "check a story with Claude Code".into(),
                Some(SECOND.into()),
                "too big".into(),
            ),
            (
                Actor::Me,
                "check a story with Claude Code".into(),
                Some(FIRST.into()),
                "ready".into(),
            ),
            (
                Actor::Me,
                "check a story".into(),
                Some(BARE.into()),
                "unclear".into(),
            ),
        ]
    );

    // Repeating the batch on already-known AI checks adds no new log lines.
    done(a.ask(many(&[FIRST, SECOND])).await);
    assert_eq!(lines(&a).len(), 3);
}
