//! Texts for the slides of a demo: only by a program that may read all of these stories.

use std::time::Duration;

use serde_json::json;

use super::consent::consent;
use super::hints::{elsewhere, failed, here, runs_at};
use super::*;
use crate::ai::MOST_SLIDES;
use crate::domain::samples::account_on_github;
use crate::domain::slides::{SlideText, SlidesByAi};
use crate::domain::{AiTarget, Block, Span, SpanKind, StoryDetails, StoryKey};
use crate::store::SavedWork;

const RUN: Uuid = Uuid::from_u128(17);
const LOCAL: &str = "\"opencode: ollama/qwen3:8b\"";
const CODEX: &str = "\"codex\"";
const BOTH: &str = "\"claude\", \"opencode: ollama/qwen3:8b\"";
const BETTER: &str = "Shops see each payment.";

fn key(name: &str) -> StoryKey {
    StoryKey(name.into())
}

fn asking(stories: &[&str]) -> AiRequest {
    AiRequest::Slides {
        id: RUN,
        goal: Some("Exports customers can rely on".into()),
        stories: stories.iter().map(|name| key(name)).collect(),
        agreed: None,
    }
}

pub(super) fn both() -> AiRequest {
    asking(&["PAY-142", "PAY-130"])
}

/// The same question, after the user said yes to this program.
fn after_yes(target: AiTarget) -> AiRequest {
    let mut request = both();
    if let AiRequest::Slides { agreed, .. } = &mut request {
        *agreed = Some(target);
    }
    request
}

pub(super) fn said(numbers: &[u64]) -> Answer {
    let slide =
        |number| json!({"number": number, "better": BETTER, "for_whom": "Shops", "show": ["Pay"]});
    let slides: Vec<_> = numbers.iter().map(slide).collect();
    Answer::Checked(json!({ "slides": slides }))
}

/// The settings with these entries for repos: the name on GitHub or a project, and its agents.
fn settings(repos: &[(&str, &str)]) -> String {
    let repo = |(name, agents): &(&str, &str)| {
        let name = if name.contains('/') {
            format!("github = \"{name}\"")
        } else {
            format!("jira_projects = [\"{name}\"]")
        };
        format!("[[repos]]\npath = \"/nowhere\"\n{name}\nagents = [{agents}]\n")
    };
    let repos: String = repos.iter().map(repo).collect();
    format!("[ai]\nprograms = [{BOTH}]\n{repos}")
}

async fn writer_with(settings: &str) -> Author {
    let a = author_with(settings).await;
    a.agree_to("Slides");
    a.ai.say(Ok(said(&[1, 2])));
    a
}

#[track_caller]
fn written(answer: StoryAnswer) -> SlidesByAi {
    match answer {
        StoryAnswer::Slides(written) => written,
        other => panic!("slides, not {other:?}"),
    }
}

/// From now on this key is another one in Jira.
fn moves(a: &Author, old: &str, now: &str) {
    *a.w.t.fake.new_key.lock().expect("lock") = Some((key(old), key(now)));
}

#[tokio::test(start_paused = true)]
async fn an_allowed_program_writes_the_slides() {
    let a = writer_with("").await;

    let written = written(a.ask(both()).await);

    let of = |name| SlideText {
        key: key(name),
        better: BETTER.into(),
        for_whom: "Shops".into(),
        show: "Pay".into(),
    };
    let expected = SlidesByAi {
        by: "Claude Code".into(),
        texts: vec![of("PAY-142"), of("PAY-130")],
        left_out: Vec::new(),
    };
    assert_eq!(written, expected);
    let log = &a.w.t.now().log[0];
    assert_eq!(log.what, "write slides with Claude Code");
    assert_eq!((&log.target, &*log.result), (&None, "ok"));
}

#[tokio::test(start_paused = true)]
async fn the_ai_gets_what_the_stories_say_now() {
    let a = writer_with("").await;

    written(a.ask(both()).await);

    let [sent] = &a.sent()[..] else {
        panic!("one question")
    };
    assert_eq!(sent["goal"], "Exports customers can rely on");
    let story = a.w.t.fake.world.jira.details(&key("PAY-142"), None).await;
    let story = story.expect("a story");
    assert_eq!(sent["stories"][0]["title"], *story.title);
    let text = sent["stories"][0]["text"].as_str().expect("a text");
    for criterion in &story.criteria {
        assert!(text.contains(criterion.as_str()), "{criterion} in {text}");
    }
    // Neither its comments nor who built it.
    let all = sent.to_string();
    for comment in &story.comments {
        let words = crate::domain::plain(&comment.text);
        assert!(!all.contains(words.trim()), "{all}");
    }
    let names: Vec<_> = sent["stories"][0]
        .as_object()
        .expect("a story")
        .keys()
        .collect();
    assert_eq!(names, ["number", "text", "title"]);
}

#[tokio::test(start_paused = true)]
async fn nothing_is_sent_before_the_yes() {
    let a = author_with("").await;

    let (question, agreed) = consent(a.ask(both()).await);

    let begins = "May Claude Code write the slides of your demos?";
    assert!(question.starts_with(begins), "{question}");
    for part in [
        "its description",
        "no comments",
        "from Jira",
        "counts towards",
    ] {
        assert!(question.contains(part), "{part} in {question}");
    }
    assert!(a.sent().is_empty());

    a.ai.say(Ok(said(&[1])));
    let written_now = written(a.ask(after_yes(agreed)).await);
    assert_eq!(written_now.left_out, [key("PAY-130")]);
    // From now on it counts.
    a.ai.say(Ok(said(&[1])));
    written(a.ask(both()).await);
}

/// Another yes was about other texts.
#[tokio::test(start_paused = true)]
async fn a_yes_for_the_report_is_none_for_the_slides() {
    let a = author().await;
    a.agree_to("Report");
    consent(a.ask(both()).await);
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_program_that_isnt_allowed_gets_no_story() {
    let a = writer_with(&settings(&[("PAY", CODEX)])).await;

    let why = failed(a.ask(both()).await);

    let begins = "No AI program may read all of these stories, because of PAY, so";
    assert!(why.starts_with(begins), "{why}");
    assert!(a.sent().is_empty());
    let a = writer_with("[ai]\nprograms = []\n").await;
    let why = failed(a.ask(both()).await);
    assert!(
        why.starts_with("Your settings turn off all AI programs"),
        "{why}"
    );
}

/// Also if the board was never read, and if only the second story is of that project.
#[tokio::test(start_paused = true)]
async fn a_limit_to_this_computer_holds_for_each_story() {
    let a = writer_with(&settings(&[("OPS", LOCAL)])).await;
    a.w.t.engine.change(|state| state.board.stories.clear());
    *a.w.t.fake.issue.lock().expect("lock") = Some((key("OPS-1"), key("PAY-130")));
    runs_at(&a, elsewhere());

    let why = failed(a.ask(asking(&["PAY-142", "OPS-1"])).await);

    assert!(
        why.contains("only models on this computer for OPS"),
        "{why}"
    );
    assert!(a.sent().is_empty());
    // One that runs here may.
    runs_at(&a, here());
    let (question, asked) = consent(a.ask(asking(&["PAY-142", "OPS-1"])).await);
    assert_eq!(asked.program, "opencode");
    assert!(!question.contains("counts towards"), "{question}");
    // The other story has no such limit.
    let a = writer_with(&settings(&[("OPS", LOCAL)])).await;
    written(a.ask(asking(&["PAY-142"])).await);
}

/// The slides know the key from the day when they were read.
#[tokio::test(start_paused = true)]
async fn the_limit_of_the_new_project_holds_after_a_move() {
    let a = writer_with(&settings(&[("OPS", LOCAL)])).await;
    moves(&a, "PAY-142", "OPS-1");
    *a.w.t.fake.issue.lock().expect("lock") = Some((key("OPS-1"), key("PAY-130")));
    runs_at(&a, elsewhere());

    let why = failed(a.ask(asking(&["PAY-142"])).await);

    assert!(
        why.contains("only models on this computer for OPS"),
        "{why}"
    );
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_story_that_the_goal_names_counts_too() {
    for (limited, goal) in [("OPS", "Finish OPS-1"), ("shop/ops", "Finish shop/ops#4")] {
        let a = writer_with(&settings(&[(limited, LOCAL)])).await;
        runs_at(&a, elsewhere());
        let request = AiRequest::Slides {
            id: RUN,
            goal: Some(goal.into()),
            stories: vec![key("PAY-142")],
            agreed: None,
        };

        let why = failed(a.ask(request).await);

        let expected = format!("only models on this computer for {limited}");
        assert!(why.contains(&expected), "{why}");
        assert!(a.sent().is_empty());
    }
}

/// In a repo, people leave its name and that of its owner out.
#[tokio::test(start_paused = true)]
async fn a_number_alone_means_an_issue_of_the_repo_of_the_story() {
    for (goal, reworded) in [
        (Some("Finish #4"), None),
        (Some("Finish web#4"), None),
        (None, Some("As in #4")),
        (None, Some("As in web#4")),
    ] {
        let a = writer_with(&settings(&[])).await;
        a.hands_over("shop/web#4", |saved| {
            saved.beside.only_here = true;
            saved.work.pr = None;
        });
        *a.w.t.fake.issue.lock().expect("lock") = Some((key("shop/web#1"), key("PAY-142")));
        if reworded == Some("As in #4") {
            *a.w.t.fake.reworded.lock().expect("lock") = |story| story.title = "As in #4".into();
        } else if reworded.is_some() {
            *a.w.t.fake.reworded.lock().expect("lock") = |story| story.title = "As in web#4".into();
        }
        runs_at(&a, elsewhere());
        let request = AiRequest::Slides {
            id: RUN,
            goal: goal.map(String::from),
            stories: vec![key("shop/web#1")],
            agreed: None,
        };

        let why = failed(a.ask(request).await);

        assert!(why.contains("When you handed over shop/web#4"), "{why}");
        assert!(a.sent().is_empty());
    }
}

/// It is known only once the story was read.
#[tokio::test(start_paused = true)]
async fn a_story_that_another_one_names_counts_too() {
    for limited in ["OPS", "shop/ops"] {
        let a = writer_with(&settings(&[(limited, LOCAL)])).await;
        *a.w.t.fake.reworded.lock().expect("lock") = match limited {
            "OPS" => |story| story.title = "Pay, see OPS-1".into(),
            _ => |story| story.title = "Pay, see shop/ops#4".into(),
        };
        runs_at(&a, elsewhere());

        let why = failed(a.ask(both()).await);

        assert!(
            why.contains("only models on this computer"),
            "{limited}: {why}"
        );
        assert!(a.sent().is_empty());
    }
}

fn says(text: &str) -> Vec<Block> {
    vec![Block::Paragraph(vec![Span {
        text: text.into(),
        ..Span::default()
    }])]
}

/// Wherever it stands, and however many others stand before it.
#[tokio::test(start_paused = true)]
async fn an_issue_counts_in_each_part_of_a_story() {
    let names: [fn(&mut StoryDetails); 5] = [
        |story| story.title = "See https://acme.ghe.com/shop/ops/issues/4".into(),
        |story| story.description = says("As in shop/ops#4"),
        |story| {
            story.description = vec![Block::Paragraph(vec![Span {
                text: "there".into(),
                link: Some("https://acme.ghe.com/shop/ops/issues/4".into()),
                ..Span::default()
            }])];
        },
        |story| story.criteria = vec!["Works as in shop/ops#4".into()],
        |story| {
            // The AI gets only the first 6,000 characters of it.
            let many: String = (1..=600).map(|n| format!("shop/web#{n} ")).collect();
            assert!(many.len() > 6000);
            story.description = says(&format!("{many}shop/ops#4"));
        },
    ];
    for (at, name) in names.into_iter().enumerate() {
        let a = writer_with(&settings(&[("shop/ops", LOCAL)])).await;
        *a.w.t.fake.reworded.lock().expect("lock") = name;
        runs_at(&a, elsewhere());

        let why = failed(a.ask(both()).await);

        assert!(why.contains("only models on this computer"), "{at}: {why}");
        assert!(a.sent().is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn nobody_who_is_mentioned_has_a_name() {
    let a = writer_with("").await;
    *a.w.t.fake.reworded.lock().expect("lock") = |story| {
        story.description = vec![Block::Paragraph(vec![Span {
            text: "@Robin Example".into(),
            kind: SpanKind::Mention,
            ..Span::default()
        }])];
    };

    written(a.ask(both()).await);

    let sent = a.sent()[0].to_string();
    assert!(sent.contains("[somebody]"), "{sent}");
    assert!(!sent.contains("Robin"), "{sent}");
}

/// The user would say yes to a program that can't get these stories.
#[tokio::test(start_paused = true)]
async fn the_question_is_about_a_program_that_may_read_what_the_stories_name() {
    let a = author_with(&settings(&[("OPS", LOCAL)])).await;
    *a.w.t.fake.reworded.lock().expect("lock") = |story| story.title = "Pay, see OPS-1".into();
    runs_at(&a, here());

    let (question, agreed) = consent(a.ask(both()).await);

    assert!(
        question.contains("May OpenCode write the slides"),
        "{question}"
    );
    a.ai.say(Ok(said(&[1, 2])));
    assert_eq!(written(a.ask(after_yes(agreed)).await).by, "OpenCode");
    // And the next time it needs no question.
    a.ai.say(Ok(said(&[1, 2])));
    assert_eq!(written(a.ask(both()).await).by, "OpenCode");
}

/// Somebody names the other story between the question and the yes.
#[tokio::test(start_paused = true)]
async fn a_yes_for_a_program_that_may_not_read_them_any_more_leads_to_a_new_question() {
    let a = author_with(&settings(&[("OPS", LOCAL)])).await;
    runs_at(&a, here());
    let (question, agreed) = consent(a.ask(both()).await);
    assert!(question.contains("May Claude Code write"), "{question}");
    *a.w.t.fake.reworded.lock().expect("lock") = |story| story.title = "Pay, see OPS-1".into();

    let (question, _) = consent(a.ask(after_yes(agreed)).await);

    assert!(
        question.contains("May OpenCode write the slides"),
        "{question}"
    );
    assert!(a.sent().is_empty());
}

/// Some teams have a field of their own for them.
#[tokio::test(start_paused = true)]
async fn criteria_go_along_once_wherever_they_stand() {
    let a = writer_with("").await;
    *a.w.t.fake.reworded.lock().expect("lock") = |story| {
        story.criteria = vec!["A mail says it".into()];
    };
    written(a.ask(both()).await);
    let sent = &a.sent()[0]["stories"][0]["text"];
    let text = sent.as_str().expect("a text");
    assert_eq!(text.matches("- A mail says it").count(), 1, "{text}");

    let a = writer_with("").await;
    *a.w.t.fake.reworded.lock().expect("lock") = |story| {
        story.description = vec![Block::Item {
            depth: 0,
            marker: "-".into(),
            spans: vec![Span {
                text: "A mail says it".into(),
                ..Span::default()
            }],
        }];
        story.criteria = vec!["A mail says it".into()];
    };
    written(a.ask(both()).await);
    let sent = a.sent()[0]["stories"][0]["text"].to_string();
    assert_eq!(sent.matches("A mail says it").count(), 1, "{sent}");
}

fn promised(saved: &mut SavedWork) {
    saved.beside.only_here = true;
    saved.work.pr = None;
}

#[tokio::test(start_paused = true)]
async fn a_promise_from_handing_over_holds_for_slides_too() {
    for (handed, moved) in [("PAY-130", None), ("OLD-1", Some("PAY-130"))] {
        let a = writer_with(&settings(&[])).await;
        runs_at(&a, elsewhere());
        a.hands_over(handed, promised);
        if let Some(now) = moved {
            moves(&a, handed, now);
        }

        let why = failed(a.ask(both()).await);

        let says = format!("When you handed over {handed}");
        assert!(why.contains(&says), "{why}");
        assert!(a.sent().is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn a_promise_for_a_story_that_another_one_names_holds_too() {
    let a = writer_with(&settings(&[])).await;
    runs_at(&a, elsewhere());
    a.hands_over("OPS-1", promised);
    *a.w.t.fake.reworded.lock().expect("lock") = |story| story.title = "Pay, see OPS-1".into();

    let why = failed(a.ask(both()).await);

    assert!(why.contains("When you handed over OPS-1"), "{why}");
    assert!(a.sent().is_empty());
}

/// The slides know the same old key, so nobody has to be asked first.
#[tokio::test(start_paused = true)]
async fn a_promise_is_kept_before_the_question() {
    let a = author_with(&settings(&[])).await;
    runs_at(&a, elsewhere());
    a.hands_over("PAY-130", promised);
    moves(&a, "PAY-130", "OPS-1");
    *a.w.t.fake.issue.lock().expect("lock") = Some((key("OPS-1"), key("PAY-142")));

    let why = failed(a.ask(both()).await);

    assert!(why.contains("When you handed over PAY-130"), "{why}");
}

/// Without its text, the AI could only guess.
#[tokio::test(start_paused = true)]
async fn nothing_is_sent_if_a_story_can_not_be_read() {
    let a = writer_with("").await;

    let why = failed(a.ask(asking(&["PAY-142", "PAY-9999"])).await);

    let begins = "PAY-9999 couldn't be read, so nothing was sent to an AI:";
    assert!(why.starts_with(begins), "{why}");
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn no_slide_or_too_many_cost_nothing() {
    let a = writer_with("").await;
    let names: Vec<_> = (0..=MOST_SLIDES).map(|n| format!("PAY-{n}")).collect();
    let names: Vec<_> = names.iter().map(String::as_str).collect();

    let nothing = failed(a.ask(asking(&[])).await);
    let too_many = failed(a.ask(asking(&names)).await);

    assert!(nothing.starts_with("There is no slide"), "{nothing}");
    let begins = "There are 21 slides, and an AI gets 20 stories at most.";
    assert!(too_many.starts_with(begins), "{too_many}");
    assert!(a.sent().is_empty());
}

/// The numbers would be those of other stories.
#[tokio::test(start_paused = true)]
async fn a_story_counts_only_once() {
    let a = writer_with("").await;
    let written = written(a.ask(asking(&["PAY-142", "PAY-142", "PAY-130"])).await);
    let keys: Vec<_> = written.texts.iter().map(|text| &*text.key.0).collect();
    assert_eq!(keys, ["PAY-142", "PAY-130"]);
}

#[tokio::test(start_paused = true)]
async fn more_stories_than_are_read_at_once_keep_their_order() {
    let a = author_with("").await;
    a.agree_to("Slides");
    a.ai.say(Ok(said(&[1, 7])));
    let names = [
        "PAY-142", "PAY-130", "PAY-129", "PAY-133", "PAY-139", "PAY-148", "PAY-151",
    ];

    let written = written(a.ask(asking(&names)).await);

    let sent = &a.sent()[0]["stories"];
    for (at, name) in names.iter().enumerate() {
        let story =
            a.w.t
                .fake
                .world
                .jira
                .details(&key(name), None)
                .await
                .expect("a story");
        assert_eq!(sent[at]["title"], *story.title, "{name}");
    }
    let keys: Vec<_> = written.texts.iter().map(|text| &*text.key.0).collect();
    assert_eq!(keys, ["PAY-142", "PAY-151"]);
}

/// The numbers would be those of other stories.
#[tokio::test(start_paused = true)]
async fn a_slow_answer_of_jira_mixes_up_no_stories() {
    let a = writer_with("").await;
    let first = a.w.t.fake.world.jira.details(&key("PAY-142"), None).await;
    let slow = (key("PAY-142"), Duration::from_secs(1));
    *a.w.t.fake.slow.lock().expect("lock") = Some(slow);

    written(a.ask(both()).await);

    let title = first.expect("a story").title;
    assert_eq!(a.sent()[0]["stories"][0]["title"], *title);
}

/// Each story costs a request to Jira.
#[tokio::test(start_paused = true)]
async fn without_a_wait_each_story_is_read_only_once() {
    let a = writer_with("").await;
    let asked = || a.w.t.fake.details_of.lock().expect("lock").len();
    let before = asked();

    written(a.ask(both()).await);

    assert_eq!(asked() - before, 2);
}

/// Two at once would be too much for a model on this computer. What waited is read anew.
#[tokio::test(start_paused = true)]
async fn one_ai_writes_at_a_time() {
    let a = writer_with("").await;
    a.ai.say(Ok(said(&[1])));
    a.ai.take(30);
    let first = a.start(both()).await;
    let mut other = both();
    if let AiRequest::Slides { id, stories, .. } = &mut other {
        *id = Uuid::from_u128(18);
        stories.truncate(1);
    }
    let second = a.begin(other);
    wait_ms(10_000).await;
    assert_eq!(a.sent().len(), 1);
    *a.w.t.fake.reworded.lock().expect("lock") = |story| story.title = "Pay later".into();

    written(first.await.expect("an answer"));
    written(second.await.expect("an answer"));

    assert_eq!(a.sent()[1]["stories"][0]["title"], "Pay later");
}

#[tokio::test(start_paused = true)]
async fn the_user_can_stop_the_writing() {
    let a = writer_with("").await;
    a.ai.take(30);
    let task = a.start(both()).await;

    let stop = a.ask(AiRequest::Stop { id: RUN }).await;

    assert_eq!(stop, StoryAnswer::Done(String::new()));
    let why = failed(task.await.expect("an answer"));
    assert_eq!(why, "You stopped the AI.");
    assert_eq!(a.w.t.now().log[0].result, "stopped");
}

#[tokio::test(start_paused = true)]
async fn an_answer_of_no_use_says_so() {
    let a = author_with("").await;
    a.agree_to("Slides");
    a.ai.say(Ok(said(&[9])));
    let why = failed(a.ask(both()).await);
    assert!(
        why.starts_with("The AI wrote nothing that these stories"),
        "{why}"
    );
    assert_eq!(a.w.t.now().log[0].result, "the AI said nothing of use");

    a.ai.say(Ok(Answer::Checked(json!({"text": BETTER}))));
    let why = failed(a.ask(both()).await);
    assert!(why.starts_with("The AI's answer had no slides"), "{why}");
}

/// While the program says who gets the texts, somebody else can log in.
#[tokio::test(start_paused = true)]
async fn no_story_is_sent_after_another_login() {
    let a = writer_with("").await;
    a.ai.check_for(5);
    let task = a.begin(both());
    wait_ms(2000).await;
    assert!(a.sent().is_empty());
    a.w.t.engine.lock().whose.account = Some(account_on_github());

    failed(task.await.expect("an answer"));

    assert!(a.sent().is_empty());
}
