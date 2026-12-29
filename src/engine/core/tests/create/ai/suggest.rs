//! `:ai` without a note: an AI suggests, and only the user creates.

use serde_json::{Value, json};

use super::*;
use crate::domain::{AiIdea, AiNote, StoryKey};

const LOOK: Uuid = Uuid::from_u128(9);

fn idea(title: &str) -> Value {
    json!({
        "title": title, "benefit": "Shops get paid.", "gap": "PAY-999 has no invoice.",
        "nearest": "PAY-998", "questions": ["Which countries?"],
    })
}

fn says(a: &Author, titles: &[&str]) {
    let ideas: Vec<_> = titles.iter().map(|title| idea(title)).collect();
    a.ai.say(Ok(Answer::Checked(json!({ "ideas": ideas }))));
}

fn look(epic: Option<&str>) -> AiRequest {
    AiRequest::Suggest {
        id: LOOK,
        epic: epic.map(|key| StoryKey(key.into())),
        agreed: None,
    }
}

fn ideas(answer: StoryAnswer) -> Vec<AiIdea> {
    match answer {
        StoryAnswer::Ideas(ideas) => ideas.ideas,
        other => panic!("ideas, not {other:?}"),
    }
}

/// The last story of the demo becomes the epic of the first two.
fn an_epic(a: &Author) -> StoryKey {
    let mut state = a.w.t.engine.lock();
    let stories = &mut state.board.stories;
    let epic = stories.last().expect("a story").key.clone();
    for story in stories.iter_mut().take(2) {
        story.epic = Some(epic.clone());
    }
    epic
}

#[tokio::test(start_paused = true)]
async fn without_a_note_it_suggests() {
    let a = author().await;
    says(&a, &["Pay by invoice"]);

    let ideas = ideas(a.ask(look(None)).await);

    assert_eq!(ideas[0].title, "Pay by invoice");
    // Keys that the AI made up are gone.
    assert_eq!(
        (&*ideas[0].gap, &ideas[0].nearest),
        ("has no invoice.", &None)
    );
    assert_eq!(ideas[0].similar, None);
    assert_eq!(a.w.count("create"), 0);
    assert!(a.w.on_disk().is_empty() && a.w.stages().is_empty());
    let data = &a.ai.runs()[0].1;
    let count = |name: &str| data[name].as_array().map(Vec::len);
    assert_eq!(count("others"), Some(a.w.t.now().stories.len()));
    assert_eq!((count("examples"), &data["epic"]), (Some(2), &Value::Null));
    // Nobody's name goes out.
    let people = a.w.t.now();
    let mut people = people.stories.iter().filter_map(|x| x.assignee.as_ref());
    assert!(people.all(|person| !data["others"].to_string().contains(&person.name)));
}

#[tokio::test(start_paused = true)]
async fn in_an_epic_it_gets_the_stories_of_that_one() {
    let a = author().await;
    let epic = an_epic(&a);
    says(&a, &["Pay by invoice"]);

    ideas(a.ask(look(Some(&epic.0))).await);

    let data = &a.ai.runs()[0].1;
    let now = a.w.t.engine.lock().board.clone();
    let inside = now
        .stories
        .iter()
        .filter(|x| x.epic.as_ref() == Some(&epic));
    let keys: Vec<_> = inside.map(|story| story.key.0.clone()).collect();
    let sent = data["stories"].as_array().expect("a list").iter();
    let sent: Vec<_> = sent.map(|x| x["key"].as_str().expect("a key")).collect();
    assert_eq!(sent, keys);
    assert!(data["epic"].is_object());
}

/// The lists of a board leave epics out.
#[tokio::test(start_paused = true)]
async fn the_title_and_the_text_of_the_epic_come_from_jira() {
    let a = author().await;
    let epic = an_epic(&a);
    let title = a.w.t.story(&epic.0).title;
    let is_epic = |story: &crate::domain::Story| story.key == epic;
    a.w.t.engine.lock().board.stories.retain(|x| !is_epic(x));
    says(&a, &["Pay by invoice"]);

    ideas(a.ask(look(Some(&epic.0))).await);

    let data = &a.ai.runs()[0].1;
    assert_eq!(data["epic"]["title"], title);
    assert_ne!(data["epic"]["description"], "");
}

#[tokio::test(start_paused = true)]
async fn an_existing_story_is_marked_as_similar() {
    let a = author().await;
    let known = a.w.t.now().stories[0].clone();
    says(&a, &[&known.title.to_uppercase(), "Pay by invoice"]);

    let ideas = ideas(a.ask(look(None)).await);

    let similar = format!("{} {}", known.key, known.title);
    assert_eq!(ideas[0].similar, Some(similar));
    assert_eq!(ideas[1].similar, None);
}

#[tokio::test(start_paused = true)]
async fn suggestions_create_only_what_was_picked() {
    let a = author().await;
    says(&a, &["Pay by invoice", "Refund in parts", "Show the fee"]);
    let ideas = ideas(a.ask(look(None)).await);
    let epic = an_epic(&a);
    a.ai.say(Ok(story("Refund in parts", AI_TEXT)));

    let request = AiRequest::Write {
        notes: vec![AiNote {
            id: Uuid::new_v4(),
            text: ideas[1].title.clone(),
            epic: Some(epic.clone()),
        }],
        is_other_way: false,
        agreed: None,
    };
    let result = ended(a.ask(request).await);

    assert_eq!(keys(&result.made), ["PAY-201"]);
    assert_eq!(a.w.count("create"), 1);
    let story = a.w.t.story("PAY-201");
    assert_eq!((&*story.title, story.epic), ("Refund in parts", Some(epic)));
}

#[tokio::test(start_paused = true)]
async fn a_rejected_title_never_comes_back() {
    let a = author().await;
    let title = "Pay by invoice".to_string();
    let reject = AiRequest::Reject {
        title: title.clone(),
    };
    assert_eq!(a.ask(reject.clone()).await, done(""));

    let a = a.restarted().await;
    says(&a, &["Pay by an invoice", "Refund in parts"]);
    let ideas = ideas(a.ask(look(None)).await);

    assert_eq!(a.ai.runs()[0].1["rejected"], json!(["Pay by invoice"]));
    let titles: Vec<_> = ideas.iter().map(|idea| &*idea.title).collect();
    assert_eq!(titles, ["Refund in parts"]);

    assert_eq!(a.ask(AiRequest::Restore { title }).await, done(""));
    says(&a, &["Pay by an invoice"]);
    assert_eq!(super::suggest::ideas(a.ask(look(None)).await).len(), 1);
    // The last word counts, also if both come at once.
    let title = "Pay by invoice".to_string();
    let (first, second) = (a.begin(reject), a.begin(AiRequest::Restore { title }));
    first.await.expect("no panic");
    second.await.expect("no panic");
    says(&a, &["Pay by an invoice"]);
    assert_eq!(super::suggest::ideas(a.ask(look(None)).await).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn an_incomplete_comparison_is_told_and_stops_no_search() {
    let a = author().await;
    says(&a, &["Pay by invoice"]);
    let StoryAnswer::Ideas(found) = a.ask(look(None)).await else {
        panic!("ideas")
    };
    assert_eq!((found.remark, found.creates), (None, true));

    a.w.t
        .fake
        .on_fetch(super::super::super::fake::missing(&[None]));
    a.w.t.engine.sync().await;
    says(&a, &["Pay by invoice"]);
    let StoryAnswer::Ideas(found) = a.ask(look(None)).await else {
        panic!("ideas")
    };
    let remark = "The backlog couldn't be read, so one of these may exist already.";
    assert_eq!(found.remark.as_deref(), Some(remark));
}

#[tokio::test(start_paused = true)]
async fn the_box_knows_that_stories_stay_drafts() {
    let a = author_with(DRAFT_FIRST).await;
    a.agree();
    says(&a, &["Pay by invoice"]);
    let StoryAnswer::Ideas(found) = a.ask(look(None)).await else {
        panic!("ideas")
    };
    assert!(!found.creates);
}

#[tokio::test(start_paused = true)]
async fn an_epic_without_any_text_needs_a_note() {
    let a = author().await;
    let epic = an_epic(&a);
    a.w.t.fake.blank_details(true);

    let StoryAnswer::Failed(why) = a.ask(look(Some(&epic.0))).await else {
        panic!("a failure")
    };

    assert!(why.contains("Say in a few words what you need"), "{why}");
    assert!(a.ai.runs().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_search_can_be_stopped_while_the_program_is_checked() {
    let a = author().await;
    a.ai.check_for(10);
    let task = a.begin(look(None));
    wait_ms(1_000).await;

    assert_eq!(a.ask(AiRequest::Stop { id: LOOK }).await, done(""));
    wait_ms(100).await;

    assert!(task.is_finished(), "it waits for the check");
    let stopped = StoryAnswer::Failed("You stopped the AI.".into());
    assert_eq!(task.await.expect("no panic"), stopped);
    wait_ms(60_000).await;
    assert!(a.ai.runs().is_empty());
}

#[tokio::test(start_paused = true)]
async fn nothing_found_is_an_answer_and_a_bad_one_is_an_error() {
    let a = author().await;
    says(&a, &[]);
    let nothing = "The AI found nothing useful that is missing here.";
    assert_eq!(a.ask(look(None)).await, done(nothing));

    a.ai.say(Ok(Answer::Raw("Hm.".into())));
    let answer = a.ask(look(None)).await;
    assert!(matches!(answer, StoryAnswer::Failed(_)), "{answer:?}");
}

#[tokio::test(start_paused = true)]
async fn with_too_few_stories_it_asks_for_a_note() {
    let a = author().await;
    a.w.t.engine.lock().board.stories.truncate(4);

    let StoryAnswer::Failed(why) = a.ask(look(None)).await else {
        panic!("a failure")
    };

    assert!(why.contains("Say in a few words what you need"), "{why}");
    assert!(a.ai.runs().is_empty());
}

#[tokio::test(start_paused = true)]
async fn nothing_goes_out_before_a_yes() {
    let a = author_with("").await;
    let answer = a.ask(look(None)).await;
    assert!(matches!(answer, StoryAnswer::NeedsAiConsent { .. }));
    assert!(a.ai.runs().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_search_can_be_stopped() {
    let a = author().await;
    a.ai.take(60);
    let task = a.start(look(None)).await;
    assert!(a.w.t.now().is_at_work);
    assert_eq!(a.ask(AiRequest::Stop { id: LOOK }).await, done(""));
    let stopped = StoryAnswer::Failed("You stopped the AI.".into());
    assert_eq!(task.await.expect("no panic"), stopped);
    assert!(!a.w.t.now().is_at_work);

    let task = a.start(look(None)).await;
    a.w.t.engine.give_up_waiting();
    assert!(matches!(
        task.await.expect("no panic"),
        StoryAnswer::Failed(_)
    ));
}

/// A service that is busy gets no more questions, whoever has them.
#[tokio::test(start_paused = true)]
async fn when_jira_is_busy_nobody_asks_it_for_epics_and_forms() {
    let a = author().await;
    let epic = an_epic(&a);
    let until = jiff::Timestamp::now() + Duration::from_secs(600);
    let busy = PortError::Busy { until };
    a.w.t.fake.on_story(failing(busy.clone()));
    a.ask(look(Some(&epic.0))).await;
    // It would answer now.
    a.w.t.fake.on_story(fake::Reply::default());

    let result = ended(a.ask(write(NOTE)).await);

    assert!(result.text.contains(&busy.to_string()), "{}", result.text);
    assert_eq!((a.ai.runs().len(), a.w.count("create")), (0, 0));
}

const TWO_PROJECTS: &str = "[[repos]]\npath = \"/pay\"\njira_projects = [\"PAY\"]\n\
                            agents = [\"claude\"]\n\
                            [[repos]]\npath = \"/ops\"\njira_projects = [\"OPS\"]\n\
                            agents = [\"codex\"]\n";

#[tokio::test(start_paused = true)]
async fn it_gets_no_stories_of_a_project_that_does_not_allow_it() {
    let a = author_with(TWO_PROJECTS).await;
    a.agree();
    let (count, title) = {
        let mut state = a.w.t.engine.lock();
        let stories = &mut state.board.stories;
        stories[0].key = StoryKey("OPS-7".into());
        (stories.len(), stories[0].title.clone())
    };
    says(&a, &["Pay by invoice"]);

    ideas(a.ask(look(None)).await);

    let data = &a.ai.runs()[0].1;
    assert_eq!(data["others"].as_array().map(Vec::len), Some(count - 1));
    let text = data.to_string();
    assert!(!text.contains("OPS-7") && !text.contains(&title), "{text}");
}

#[tokio::test(start_paused = true)]
async fn too_few_stories_that_it_may_read_are_no_reason_to_guess() {
    let a = author_with(TWO_PROJECTS).await;
    a.agree();
    for story in a.w.t.engine.lock().board.stories.iter_mut().skip(4) {
        story.key = StoryKey(story.key.0.replace("PAY", "OPS"));
    }

    let answer = a.ask(look(None)).await;

    let StoryAnswer::Failed(why) = answer else {
        panic!("a failure, not {answer:?}")
    };
    assert!(why.contains("too few of these stories"), "{why}");
    assert!(a.ai.runs().is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_epic_of_a_project_that_does_not_allow_it_is_not_sent() {
    let of_new = "Your settings don't know NEW: name it in \"jira_projects\" of its repo.";
    let of_ops = "Look at \"agents\" of the repos of OPS.";
    for (epic, advice) in [("OPS-1", of_ops), ("NEW-1", of_new)] {
        let a = author_with(TWO_PROJECTS).await;
        a.agree();

        let answer = a.ask(look(Some(epic))).await;

        let StoryAnswer::Failed(why) = answer else {
            panic!("a failure, not {answer:?}")
        };
        let project = &epic[..3];
        assert!(why.contains(&format!("those of {project}")), "{why}");
        assert!(why.ends_with(advice), "{why}");
        assert!(a.ai.runs().is_empty());
    }
}

/// What holds for the new story holds for its epic too.
#[tokio::test(start_paused = true)]
async fn an_epic_of_the_same_project_has_no_other_limits() {
    let a = author_with(&TWO_PROJECTS.replace("PAY", "NEW")).await;
    a.agree();
    let epic = an_epic(&a);
    says(&a, &["Pay by invoice"]);

    assert_eq!(ideas(a.ask(look(Some(&epic.0))).await).len(), 1);
}

/// From now on, Jira answers `old` with this story of OPS, which has the text of PAY-142.
fn moves_to_ops(a: &Author, old: &StoryKey) {
    let new = StoryKey("OPS-9".into());
    let text = StoryKey("PAY-142".into());
    *a.w.t.fake.new_key.lock().expect("lock") = Some((old.clone(), new.clone()));
    *a.w.t.fake.issue.lock().expect("lock") = Some((new, text));
}

#[tokio::test(start_paused = true)]
async fn an_epic_that_moved_to_a_project_that_does_not_allow_it_is_not_sent() {
    let a = author_with(TWO_PROJECTS).await;
    a.agree();
    moves_to_ops(&a, &StoryKey("PAY-900".into()));

    let answer = a.ask(look(Some("PAY-900"))).await;

    let StoryAnswer::Failed(why) = answer else {
        panic!("a failure, not {answer:?}")
    };
    assert!(why.contains("those of OPS"), "{why}");
    assert!(a.ai.runs().is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_example_that_moved_to_a_project_that_does_not_allow_it_is_not_sent() {
    for (settings, is_sent) in [
        (TWO_PROJECTS.replace("codex", "claude"), true),
        (TWO_PROJECTS.into(), false),
    ] {
        let a = author_with(&settings).await;
        a.agree();
        let now = a.w.t.now();
        let first = now.stories.iter().find(|story| story.sub_task_of.is_none());
        moves_to_ops(&a, &first.expect("a story").key);
        let title = a.w.t.story("PAY-142").title;
        says(&a, &["Pay by invoice"]);

        ideas(a.ask(look(None)).await);

        let examples = a.ai.runs()[0].1["examples"].to_string();
        assert_eq!(examples.contains(&title), is_sent, "{examples}");
    }
}

/// It waits until another request has its answer, and that can take minutes.
#[tokio::test(start_paused = true)]
async fn an_epic_that_is_forbidden_while_it_waits_is_not_sent() {
    let a = author_with(&TWO_PROJECTS.replace("codex", "claude")).await;
    a.agree();
    let key = |name: &str| StoryKey(name.into());
    *a.w.t.fake.issue.lock().expect("lock") = Some((key("OPS-9"), key("PAY-142")));
    a.ai.take(60);
    let other = a.start(write(NOTE)).await;
    let before = a.ai.runs().len();
    let waits = a.begin(look(Some("OPS-9")));
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    let file = a.w.t.dir.path().join("settings.toml");
    std::fs::write(file, TWO_PROJECTS).expect("write");
    other.await.expect("no panic");

    let answer = waits.await.expect("no panic");

    let StoryAnswer::Failed(why) = answer else {
        panic!("a failure, not {answer:?}")
    };
    assert!(why.contains("those of OPS"), "{why}");
    assert_eq!(a.ai.runs().len(), before);
}
