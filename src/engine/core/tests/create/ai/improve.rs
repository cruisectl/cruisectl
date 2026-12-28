//! `:improve`: an AI rewrites a story, and Jira gets nothing of it before the user has
//! seen it.

use serde_json::json;

use super::consent::consent;
use super::*;
use crate::domain::{AiTarget, Base, EditStage, OpenStory, StoryKey, TEXT, TITLE};
use crate::engine::core::tests::edit::lost;
use crate::engine::core::tests::edit::support::{keep, send};
use crate::story_draft::EditedText;

const RUN: Uuid = Uuid::from_u128(9);
/// It has a picture in its description.
const KEY: &str = "PAY-142";
const PICTURE: &str = "{{image 1: \"retry-flow.png\"}}";
const NEW_TITLE: &str = "Retry webhooks that failed";
const LINE: &str = "- [ ] Bargain hunters wait a minute at most";

fn improve(note: Option<&str>) -> AiRequest {
    AiRequest::Improve {
        id: RUN,
        story: StoryKey(KEY.into()),
        note: note.map(String::from),
        agreed: None,
    }
}

fn answer(title: &str, text: &str) -> Answer {
    Answer::Checked(json!({
        "title": title, "text": text, "questions": [], "questions_title": "Open questions",
    }))
}

/// The user has agreed that Claude rewrites stories.
async fn editor() -> Author {
    let a = author_with("").await;
    let consents = json!([
        {"account": null, "target": target(Program::Claude), "purpose": "Improve"}
    ]);
    let file = a.w.t.dir.path().join("consents.json");
    std::fs::write(file, consents.to_string()).expect("write");
    a
}

fn failed(answer: StoryAnswer) -> String {
    match answer {
        StoryAnswer::Failed(text) => text,
        other => panic!("a failure, not {other:?}"),
    }
}

fn improved(answer: StoryAnswer) -> (String, StoryPage) {
    match answer {
        StoryAnswer::Improved { question, page } => (question, *page),
        other => panic!("a change to look at, not {other:?}"),
    }
}

fn asks(answer: StoryAnswer) -> String {
    match answer {
        StoryAnswer::NeedsConfirmation(question) => question,
        other => panic!("a question, not {other:?}"),
    }
}

impl Author {
    async fn from(&self, client: Uuid, request: StoryRequest) -> StoryAnswer {
        let answer = self.w.t.engine.story(client, None, request).await;
        self.w.t.engine.saved().await;
        answer
    }

    async fn window(&self, request: StoryRequest) -> StoryAnswer {
        self.from(self.w.t.me, request).await
    }

    async fn improve(&self, note: Option<&str>) -> StoryAnswer {
        self.window(StoryRequest::Ai(improve(note))).await
    }

    /// The window goes on while the AI writes.
    async fn begin_to_improve(&self) -> JoinHandle<StoryAnswer> {
        let (engine, me) = (self.w.t.engine.clone(), self.w.t.me);
        let request = StoryRequest::Ai(improve(None));
        let task = tokio::spawn(async move { engine.story(me, None, request).await });
        while self.ai.runs().is_empty() {
            assert!(!task.is_finished(), "no AI has started");
            wait_ms(10).await;
        }
        task
    }

    async fn now(&self) -> OpenStory {
        let key = StoryKey(KEY.into());
        let story = self.w.t.fake.world.jira.open_story(&key).await;
        story.expect("a story")
    }

    async fn text(&self) -> String {
        self.now().await.input().text
    }

    /// The AI adds a line and has another title.
    async fn adds_a_line(&self) -> String {
        let text = format!("{}\n{LINE}\n", self.text().await);
        self.ai.say(Ok(answer(NEW_TITLE, &text)));
        text
    }

    fn stages(&self) -> Vec<EditStage> {
        self.w.t.now().edits.iter().map(|edit| edit.stage).collect()
    }

    async fn open(&self) -> StoryPage {
        let key = StoryKey(KEY.into());
        match self.window(StoryRequest::Edit { key }).await {
            StoryAnswer::Page(page) => *page,
            other => panic!("a page, not {other:?}"),
        }
    }
}

#[tokio::test(start_paused = true)]
async fn the_user_sees_the_change_before_jira_gets_it() {
    let a = editor().await;
    let before = a.now().await.input();
    let text = a.adds_a_line().await;

    let (question, page) = improved(a.improve(Some(" Say how fast. ")).await);

    let title = format!("┃ - {}\n┃ + {NEW_TITLE}", before.title);
    for part in [
        "Claude Code has rewritten PAY-142.",
        &title,
        &format!("┃ + {LINE}"),
        "Save this in Jira?",
    ] {
        assert!(question.contains(part), "{part} in {question}");
    }
    let title = question.find("“Title”");
    assert!(title < question.find("“Description”"), "{question}");
    assert_eq!(page.notes, [""; 0]);
    assert_eq!(a.now().await.input(), before);
    assert_eq!(a.w.count("edit"), 0);
    assert_eq!(a.stages(), [EditStage::Writing]);
    let data = &a.ai.runs()[0].1;
    assert_eq!(data["note"], "Say how fast.");
    assert_eq!(data["title"], json!(before.title));
    assert_eq!(data["text"], json!(before.text));
    assert_eq!(data["kind"], "Story");
    assert!(data["template"].as_str().is_some_and(|x| !x.is_empty()));

    let saved = a.window(send(&page, true)).await;

    assert_eq!(saved, StoryAnswer::Done("Saved PAY-142.".into()));
    let now = a.now().await.input();
    assert_eq!((now.title.as_str(), now.text), (NEW_TITLE, text));
    assert_eq!(a.stages(), []);
    let what = &a.w.t.now().log[0].what;
    assert!(what.starts_with("edit, written by Claude Code. "), "{what}");
}

#[tokio::test(start_paused = true)]
async fn a_change_that_a_window_has_not_shown_is_shown_first() {
    let a = editor().await;
    a.adds_a_line().await;
    let (question, page) = improved(a.improve(None).await);

    // Another window has shown nothing, whatever it says.
    let other = Uuid::new_v4();
    assert_eq!(asks(a.from(other, send(&page, true)).await), question);
    // A key for saving isn't a yes to the question.
    assert_eq!(asks(a.window(send(&page, false)).await), question);
    let a = a.restarted().await;
    let page = a.open().await;
    assert_eq!(page.input.title, NEW_TITLE);
    let note = "Claude Code wrote this change, and it isn't in Jira yet.";
    assert_eq!(page.notes, [note]);
    assert_eq!(asks(a.window(send(&page, true)).await), question);
    assert_eq!(a.w.count("edit"), 0);

    let saved = a.window(send(&page, true)).await;
    assert_eq!(saved, StoryAnswer::Done("Saved PAY-142.".into()));
}

#[tokio::test(start_paused = true)]
async fn after_another_word_the_change_is_shown_again() {
    let a = editor().await;
    a.adds_a_line().await;
    let (_, mut page) = improved(a.improve(None).await);
    page.input.title = "Mine".into();

    let question = asks(a.window(send(&page, true)).await);

    assert!(question.contains("┃ + Mine"), "{question}");
    assert_eq!(a.w.count("edit"), 0);
    a.window(send(&page, true)).await;
    assert_eq!(a.now().await.input().title, "Mine");
}

#[tokio::test(start_paused = true)]
async fn a_change_of_the_user_needs_no_question() {
    let a = editor().await;
    let mut page = a.open().await;
    page.input.title = "Mine".into();
    let saved = a.window(send(&page, false)).await;
    assert_eq!(saved, StoryAnswer::Done("Saved PAY-142.".into()));
}

/// Jira may delete a file that is in no text any more.
#[tokio::test(start_paused = true)]
async fn a_picture_that_the_ai_left_out_needs_another_yes() {
    let a = editor().await;
    let text = a.text().await;
    assert!(text.contains(PICTURE), "{text}");
    a.ai.say(Ok(answer("", &text.replace(PICTURE, ""))));
    failed(a.improve(None).await);
    a.ai.say(Ok(answer(NEW_TITLE, &text.replace(PICTURE, ""))));
    let (question, page) = improved(a.improve(None).await);
    assert!(question.contains(&format!("┃ - {PICTURE}")), "{question}");

    let question = asks(a.window(send(&page, true)).await);

    assert!(question.starts_with("This would be gone"), "{question}");
    a.window(send(&page, true)).await;
    assert_eq!(a.now().await.input().title, NEW_TITLE);
}

#[tokio::test(start_paused = true)]
async fn what_somebody_changed_meanwhile_is_asked_about() {
    let a = editor().await;
    a.ai.take(60);
    a.adds_a_line().await;
    let run = a.begin_to_improve().await;
    let story = a.now().await;
    let mut input = story.input();
    input.title = "Theirs".into();
    let (before, after) = story.changes(&input);
    let change = crate::domain::StoryChange {
        id: story.id,
        key: story.key,
        before,
        after,
        replaces: [].into(),
        drops: Vec::new(),
        exact: false,
        mark: None,
    };
    let sent = a.w.t.fake.world.jira.edit_story(&change).await;
    sent.expect("changed");

    let (_, page) = improved(run.await.expect("no panic"));
    let question = asks(a.window(send(&page, true)).await);

    assert!(question.contains("Theirs"), "{question}");
    assert_eq!(a.now().await.input().title, "Theirs");
}

#[tokio::test(start_paused = true)]
async fn a_yes_to_other_work_is_no_yes_to_this() {
    let a = author().await;

    let (question, asked) = consent(a.improve(None).await);

    for part in ["rewrite stories of PAY", "its description", "your note"] {
        assert!(question.contains(part), "{question}");
    }
    assert!(a.ai.runs().is_empty());
    a.adds_a_line().await;
    let yes = match improve(None) {
        AiRequest::Improve {
            id, story, note, ..
        } => AiRequest::Improve {
            id,
            story,
            note,
            agreed: Some(asked),
        },
        other => other,
    };
    improved(a.window(StoryRequest::Ai(yes)).await);
}

#[tokio::test(start_paused = true)]
async fn an_ai_that_is_not_allowed_gets_nothing() {
    let a = editor().await;
    let file = a.w.t.dir.path().join("settings.toml");
    std::fs::write(file, "[ai]\nprograms = []").expect("write");
    let why = failed(a.improve(None).await);
    assert!(why.contains("allow no AI program"), "{why}");
    assert!(a.ai.runs().is_empty());
}

#[tokio::test(start_paused = true)]
async fn what_can_not_be_improved_costs_nothing() {
    let a = editor().await;
    let long = "x".repeat(4_001);
    let why = failed(a.improve(Some(&long)).await);
    assert!(why.contains("too long"), "{why}");

    let mut page = a.open().await;
    page.input.title = "Mine".into();
    a.window(keep(&page)).await;
    let why = failed(a.improve(None).await);
    assert!(why.contains("isn't in Jira yet"), "{why}");
    assert_eq!(a.open().await.input.title, "Mine");
    assert!(a.ai.runs().is_empty());
}

fn with_text(story: &mut OpenStory, text: String) {
    story.base = Base::new(story.base.values().clone(), text);
}

#[tokio::test(start_paused = true)]
async fn a_text_that_does_not_fit_goes_to_no_ai() {
    let a = editor().await;
    a.w.t
        .fake
        .on_opened(|story| with_text(story, "x".repeat(20_001)));
    let why = failed(a.improve(Some("Shorter.")).await);
    assert!(why.contains("too long for this"), "{why}");
    a.w.t.fake.on_opened(|story| with_text(story, " \n".into()));
    let why = failed(a.improve(Some(" ")).await);
    assert!(why.contains("no description yet"), "{why}");
    assert!(a.ai.runs().is_empty());
    // The note says what the AI can't know.
    a.ai.say(Ok(answer(NEW_TITLE, LINE)));
    improved(a.improve(Some("Say how fast.")).await);
}

/// The first one can take minutes. By then, the story and the settings can be others.
#[tokio::test(start_paused = true)]
async fn whoever_waited_for_another_story_looks_again() {
    let a = editor().await;
    a.ai.take(60);
    a.adds_a_line().await;
    let first = a.begin_to_improve().await;
    let (engine, other) = (a.w.t.engine.clone(), Uuid::new_v4());
    let same = AiRequest::Improve {
        id: Uuid::from_u128(10),
        story: StoryKey(KEY.into()),
        note: None,
        agreed: None,
    };
    let same = StoryRequest::Ai(same);
    let same = tokio::spawn(async move { engine.story(other, None, same).await });
    let engine = a.w.t.engine.clone();
    let third = AiRequest::Improve {
        id: Uuid::from_u128(11),
        story: StoryKey("PAY-155".into()),
        note: None,
        agreed: None,
    };
    let third = StoryRequest::Ai(third);
    let third = tokio::spawn(async move { engine.story(other, None, third).await });
    wait_ms(10_000).await;
    let file = a.w.t.dir.path().join("settings.toml");
    std::fs::write(file, "[ai]\nprograms = []").expect("write");

    improved(first.await.expect("no panic"));

    let why = failed(same.await.expect("no panic"));
    assert!(why.contains("isn't in Jira yet"), "{why}");
    let why = failed(third.await.expect("no panic"));
    assert!(why.contains("allow no AI program"), "{why}");
    assert_eq!(a.ai.runs().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn what_the_user_has_to_know_stands_above_the_change() {
    let a = editor().await;
    a.w.t.fake.fail_forms(true);
    let folder = drafts(&a.w.t.dir).edits().folder().to_path_buf();
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.parent().expect("a parent")).expect("a folder");
    std::fs::write(&folder, "no folder").expect("written");
    a.adds_a_line().await;

    let (question, page) = improved(a.improve(None).await);

    let [unsaved, template] = &page.notes[..] else {
        panic!("two notes, not {:?}", page.notes);
    };
    assert!(unsaved.contains("Could not save"), "{unsaved}");
    assert!(template.contains("template couldn't be read"), "{template}");
    assert!(question.starts_with(&format!("{unsaved}\n{template}\n")));
}

#[tokio::test(start_paused = true)]
async fn a_locked_description_goes_to_no_ai() {
    let a = editor().await;
    a.w.t.fake.on_opened(|story| {
        story.locked.insert(TEXT.into(), "Only admins can.".into());
    });
    let why = failed(a.improve(None).await);
    assert!(why.contains("Only admins can."), "{why}");
    assert!(a.ai.runs().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_locked_title_stays() {
    let a = editor().await;
    a.w.t.fake.on_opened(|story| {
        story.locked.insert(TITLE.into(), "Only admins can.".into());
    });
    let before = a.now().await.input().title;
    a.adds_a_line().await;
    let (question, page) = improved(a.improve(None).await);
    assert_eq!(page.input.title, before);
    assert!(!question.contains(NEW_TITLE), "{question}");
}

#[tokio::test(start_paused = true)]
async fn a_story_that_is_good_already_stays() {
    let a = editor().await;
    let before = a.now().await.input();
    a.ai.say(Ok(answer(&before.title, before.text.trim())));

    let answer = a.improve(None).await;

    let text = "Claude Code would change nothing in PAY-142.";
    assert_eq!(answer, StoryAnswer::Done(text.into()));
    assert_eq!(a.stages(), []);
}

#[tokio::test(start_paused = true)]
async fn an_answer_without_a_form_changes_nothing() {
    let a = editor().await;
    a.ai.say(Ok(Answer::Raw("Sure, here it is!".into())));
    let why = failed(a.improve(None).await);
    assert!(why.contains("didn't answer as asked"), "{why}");
    a.ai.say(Err(AiError::TooSlow(Program::Claude)));
    failed(a.improve(None).await);
    assert_eq!(a.stages(), []);
    let log = &a.w.t.now().log[0];
    assert_eq!(log.what, "rewrite a story with Claude Code");
    assert_eq!(log.target.as_deref(), Some(KEY));
    assert_eq!(log.result, "the AI wrote nothing");
}

#[tokio::test(start_paused = true)]
async fn a_stopped_ai_leaves_no_change() {
    let a = editor().await;
    a.ai.take(60);
    a.adds_a_line().await;
    let run = a.begin_to_improve().await;
    assert!(a.w.t.now().is_at_work);

    a.window(StoryRequest::Ai(AiRequest::Stop { id: RUN }))
        .await;

    assert_eq!(failed(run.await.expect("no panic")), "You stopped the AI.");
    assert!(!a.w.t.now().is_at_work);
    assert_eq!(a.stages(), []);
    assert_eq!(a.w.t.now().log[0].result, "stopped");
}

#[tokio::test(start_paused = true)]
async fn ending_all_checks_ends_no_other_work_of_an_ai() {
    let a = editor().await;
    a.ai.take(60);
    a.adds_a_line().await;
    let run = a.begin_to_improve().await;

    a.window(StoryRequest::Ai(AiRequest::StopChecks)).await;

    improved(run.await.expect("no panic"));
}

#[tokio::test(start_paused = true)]
async fn a_change_that_the_user_begins_meanwhile_stays_too() {
    let a = editor().await;
    a.ai.take(60);
    a.adds_a_line().await;
    let run = a.begin_to_improve().await;
    let mut mine = a.open().await;
    mine.input.title = "Mine".into();
    a.window(keep(&mine)).await;

    let (question, page) = improved(run.await.expect("no panic"));

    assert!(question.contains("You have begun a change"), "{question}");
    a.window(send(&page, true)).await;
    assert_eq!(a.now().await.input().title, NEW_TITLE);
    assert_eq!(a.open().await.input.title, "Mine");
}

#[tokio::test(start_paused = true)]
async fn the_log_has_no_word_of_the_story_or_the_note() {
    let a = editor().await;
    a.adds_a_line().await;
    improved(a.improve(Some("Customers want bargains.")).await);
    let log = &a.w.t.now().log[0];
    assert_eq!(log.result, "ok, not in Jira yet");
    let text = format!("{log:?}").to_lowercase();
    for word in ["bargain", "webhook", "customers"] {
        assert!(!text.contains(word), "{text}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_log_names_the_ai_after_a_lost_answer_too() {
    for is_taken in [0, 1] {
        let a = editor().await;
        a.adds_a_line().await;
        let (_, page) = improved(a.improve(None).await);
        a.w.t.fake.on_edit(lost(is_taken));
        a.window(send(&page, true)).await;
        a.window(send(&page, true)).await;
        let log = a.w.t.now().log.clone();
        let edits: Vec<_> = log
            .iter()
            .filter(|one| one.what.starts_with("edit"))
            .collect();
        assert!(!edits.is_empty());
        for one in edits {
            assert!(
                one.what.starts_with("edit, written by Claude Code."),
                "{}",
                one.what
            );
        }
    }
}

/// Jira has the change of the AI, and the next one comes from the user alone.
#[tokio::test(start_paused = true)]
async fn a_text_that_was_left_in_an_editor_is_the_users() {
    const MINE: &str = "All my own words\n";
    let a = editor().await;
    a.adds_a_line().await;
    improved(a.improve(None).await);
    let page = a.open().await;
    let about = EditedText {
        draft: page.id,
        account: None,
        edits: page.edit.as_ref().map(|edit| edit.key.clone()),
        field: None,
        noticed: None,
        input: page.input.clone(),
    };
    let store = drafts(&a.w.t.dir);
    let file = store.editing().lend(&about, "old").expect("a file");
    std::fs::write(file.path(), MINE).expect("written");
    drop(file);
    let page = a.open().await;
    assert!(page.found.is_some());
    asks(a.window(send(&page, false)).await);
    let saved = a.window(send(&page, true)).await;
    assert!(
        matches!(saved, StoryAnswer::Done(_) | StoryAnswer::Replaced(_)),
        "{saved:?}"
    );

    let mut page = a.open().await;
    page.input.text += MINE;
    let saved = a.window(send(&page, false)).await;

    assert!(matches!(saved, StoryAnswer::Done(_)), "{saved:?}");
    let log = a.w.t.now().log.clone();
    let own = log
        .iter()
        .filter(|one| one.what.starts_with("edit. Description"))
        .count();
    assert_eq!(own, 1, "{log:?}");
}

fn agreeing_to(note: Option<&str>, asked: AiTarget) -> StoryRequest {
    let AiRequest::Improve { id, story, .. } = improve(None) else {
        unreachable!("it improves");
    };
    StoryRequest::Ai(AiRequest::Improve {
        id,
        story,
        note: note.map(String::from),
        agreed: Some(asked),
    })
}

fn secret() -> String {
    format!("ghp_{}", "a1B2".repeat(10))
}

fn with_title(story: &mut OpenStory, start: &str) {
    let mut values = story.base.values().clone();
    values.insert(TITLE.into(), json!(format!("{start} {}", secret())));
    story.base = Base::new(values, story.input().text);
}

/// What the AI gets comes back into the story, so nothing may be hidden in silence.
#[tokio::test(start_paused = true)]
async fn a_secret_in_the_story_or_the_note_needs_a_yes_of_its_own() {
    let a = editor().await;
    a.w.t
        .fake
        .on_opened(|story| with_title(story, "Log in with"));
    let note = format!("Say {} too.", secret());

    let (question, asked) = consent(a.improve(Some(&note)).await);

    for part in [
        "Send it to Claude Code anyway?",
        "in the title and your note",
    ] {
        assert!(question.contains(part), "{part} in {question}");
    }
    assert!(!question.contains(&secret()), "{question}");
    assert!(a.ai.runs().is_empty());

    // Somebody changed the title while the question was open.
    a.w.t
        .fake
        .on_opened(|story| with_title(story, "Log out with"));
    let (_, asked) = consent(a.window(agreeing_to(Some(&note), asked)).await);
    assert!(a.ai.runs().is_empty());

    a.adds_a_line().await;
    improved(a.window(agreeing_to(Some(&note), asked)).await);
    let data = &a.ai.runs()[0].1;
    let title = format!("Log out with {}", secret());
    assert_eq!(
        (&data["title"], &data["note"]),
        (&json!(title), &json!(note))
    );
}

#[tokio::test(start_paused = true)]
async fn a_secret_that_is_gone_needs_no_other_yes() {
    let a = editor().await;
    a.w.t.fake.on_opened(|story| {
        let text = format!("{}\n{}\n", story.input().text, secret());
        with_text(story, text);
    });
    let (question, asked) = consent(a.improve(None).await);
    assert!(question.contains("in the description"), "{question}");

    a.w.t.fake.on_opened(|_| ());
    a.adds_a_line().await;
    improved(a.window(agreeing_to(None, asked)).await);
}

#[tokio::test(start_paused = true)]
async fn a_secret_in_the_template_needs_a_yes_too() {
    let a = editor().await;
    let repo = a.w.t.dir.path();
    std::fs::write(repo.join("story.md"), format!("Log in with {}", secret())).expect("write");
    let settings = format!(
        "[[repos]]\npath = {repo:?}\njira_projects = [\"PAY\"]\n\
         templates = {{ story = \"story.md\" }}\n"
    );
    std::fs::write(repo.join("settings.toml"), settings).expect("write");

    let (question, asked) = consent(a.improve(None).await);

    assert!(question.contains("in the template"), "{question}");
    assert!(a.ai.runs().is_empty());
    a.adds_a_line().await;
    improved(a.window(agreeing_to(None, asked)).await);
}

/// Signs before others can stand in a text that somebody typed as Markdown, and cruisectl
/// writes them itself where a text would mean something else without them.
#[tokio::test(start_paused = true)]
async fn a_secret_is_found_behind_backslashes() {
    let a = editor().await;
    a.w.t.fake.on_opened(|story| {
        let written = secret().replace('_', "\\_");
        let text = format!("{}\n## {written} ~~\\~~~\n", story.input().text);
        with_text(story, text);
    });

    let note = format!("Say {} too.", secret().replace('_', "\\_"));
    let (question, asked) = consent(a.improve(Some(&note)).await);

    let places = "in the description and your note";
    assert!(question.contains(places), "{question}");
    a.adds_a_line().await;
    improved(a.window(agreeing_to(Some(&note), asked)).await);
    assert_eq!(a.ai.runs()[0].1["note"], json!(note));
}

/// Else the next question comes only after all other stories are done.
#[tokio::test(start_paused = true)]
async fn the_first_question_names_all_places() {
    let a = editor().await;
    let repo = a.w.t.dir.path();
    let written = secret().replace('_', "\\_");
    std::fs::write(repo.join("story.md"), format!("Log in with {written}")).expect("write");
    let settings = format!(
        "[[repos]]\npath = {repo:?}\njira_projects = [\"PAY\"]\n\
         templates = {{ story = \"story.md\" }}\n"
    );
    std::fs::write(repo.join("settings.toml"), settings).expect("write");
    let note = format!("Say {} too.", secret());

    let (question, asked) = consent(a.improve(Some(&note)).await);

    let places = "in your note and the template";
    assert!(question.contains(places), "{question}");
    a.adds_a_line().await;
    improved(a.window(agreeing_to(Some(&note), asked)).await);
}
