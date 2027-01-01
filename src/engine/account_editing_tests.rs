//! Changes of stories through the login that the real engine uses.

use serde_json::Value;

use super::*;
use crate::domain::{
    Changed, Denied, Landed, Right, StoryAnswer, StoryChange, StoryPage, StoryRequest, TEXT, TITLE,
    Typing,
};
use crate::engine::Desk;
use crate::jira::fake::writes::Loss;
use crate::paths::{Folders, Paths, Profile};
use crate::story_draft::DraftStore;

/// The engine as it runs for users, and a window.
struct Office {
    world: World,
    engine: Engine,
    account: Option<JiraAccount>,
    window: Uuid,
}

impl Office {
    async fn new() -> Self {
        let world = World::new();
        world
            .fake
            .edit(|data| data.set(1, TEXT, document(&["One", "Two"])));
        let folder = |name: &str| world.folder.path().join(name);
        let folders = Folders {
            config: folder("config"),
            data: folder("data"),
            runtime: None,
            temp: folder("temp"),
        };
        let paths = Paths::in_folders(&folders, 501, &Profile::demo());
        let jira = world.account();
        let account = jira.current().account.known();
        let ports = Ports {
            jira: Arc::new(jira),
            ..not_connected()
        };
        let store = Store::open(&folder("data.db")).expect("store");
        let engine = Engine::new(ports, store, false);
        engine.sync().await;
        engine
            .keep_drafts(Desk::new(DraftStore::new(&paths), None))
            .await;
        Self {
            world,
            engine,
            account,
            window: Uuid::new_v4(),
        }
    }

    async fn ask_in(&self, window: Uuid, request: StoryRequest) -> StoryAnswer {
        let account = self.account.clone();
        self.engine.story(window, account, request).await
    }

    async fn open_in(&self, window: Uuid) -> StoryPage {
        let key = StoryKey("PAY-1".into());
        match self.ask_in(window, StoryRequest::Edit { key }).await {
            StoryAnswer::Page(page) => *page,
            other => panic!("a page, not {other:?}"),
        }
    }

    async fn open(&self) -> StoryPage {
        self.open_in(self.window).await
    }

    async fn send(&self, page: &StoryPage) -> StoryAnswer {
        self.send_in(self.window, page).await
    }

    async fn send_in(&self, window: Uuid, page: &StoryPage) -> StoryAnswer {
        let request = StoryRequest::Send {
            id: page.id,
            typing: Typing {
                seen: vec![page.version],
                now: page.version,
                edited: Vec::new(),
                edits: page.edit.as_ref().map(|edit| edit.key.clone()),
                noticed: None,
            },
            input: page.input.clone(),
            agreed: false,
            confirmed: false,
        };
        self.ask_in(window, request).await
    }

    fn field(&self, id: &str) -> Value {
        self.world
            .fake
            .edit(|data| data.issue(1).fields[id].clone())
    }

    fn texts(&self) -> Vec<String> {
        let text = self.field(TEXT);
        let blocks = text["content"].as_array().into_iter().flatten();
        let texts = blocks.filter_map(|block| block["content"][0]["text"].as_str());
        texts.map(String::from).collect()
    }

    fn changes(&self) -> usize {
        let seen = self.world.fake.seen();
        seen.iter().filter(|seen| seen.method == "PUT").count()
    }
}

fn document(texts: &[&str]) -> Value {
    let paragraph =
        |text| json!({"type": "paragraph", "content": [{"type": "text", "text": text}]});
    let blocks: Vec<Value> = texts.iter().map(paragraph).collect();
    json!({"type": "doc", "version": 1, "content": blocks})
}

#[tokio::test]
async fn an_edited_story_reaches_jira_beside_the_text_of_a_colleague() {
    let office = Office::new().await;
    let mut page = office.open().await;
    page.input.title = "A new title".into();
    page.input.text = "One of mine\n\nTwo".into();
    let theirs = document(&["One", "Two", "Three of Lena"]);
    office
        .world
        .fake
        .edit(|data| data.lena_writes(1, TEXT, theirs));

    let answer = office.send(&page).await;

    assert!(matches!(answer, StoryAnswer::Done(_)), "{answer:?}");
    assert_eq!(office.field(TITLE), "A new title");
    assert_eq!(office.texts(), ["One of mine", "Two", "Three of Lena"]);
    assert_eq!(office.world.logins(), 1);
}

/// Both forms were open before anything was saved.
#[tokio::test]
async fn two_windows_that_save_the_same_story_lose_nothing() {
    for is_at_once in [true, false] {
        let office = Office::new().await;
        let (one, two) = (office.window, Uuid::new_v4());
        let (mut title, mut text) = (office.open_in(one).await, office.open_in(two).await);
        title.input.title = "A new title".into();
        text.input.text = "One of mine\n\nTwo".into();

        let (title, text) = (office.send_in(one, &title), office.send_in(two, &text));
        let answers = if is_at_once {
            tokio::join!(title, text)
        } else {
            (title.await, text.await)
        };

        assert!(
            matches!(answers, (StoryAnswer::Done(_), StoryAnswer::Done(_))),
            "{answers:?}"
        );
        assert_eq!(office.field(TITLE), "A new title");
        assert_eq!(office.texts(), ["One of mine", "Two"]);
        assert_eq!((office.changes(), office.world.logins()), (2, 1));
    }
}

#[tokio::test]
async fn a_title_that_another_window_has_saved_is_asked_about() {
    let office = Office::new().await;
    let (one, two) = (office.window, Uuid::new_v4());
    let (mut first, mut second) = (office.open_in(one).await, office.open_in(two).await);
    first.input.title = "First".into();
    second.input.title = "Second".into();

    let saved = office.send_in(one, &first).await;
    let asked = office.send_in(two, &second).await;

    assert!(matches!(saved, StoryAnswer::Done(_)), "{saved:?}");
    let StoryAnswer::NeedsConfirmation(question) = asked else {
        panic!("a question, not {asked:?}");
    };
    assert!(question.contains("First"), "{question}");
    assert_eq!((office.field(TITLE), office.changes()), (json!("First"), 1));
}

/// Nobody can stop the later one, so that window has to hear what it replaced.
#[tokio::test]
async fn of_two_titles_that_are_saved_at_once_none_is_lost_without_a_word() {
    // On a busy computer, one window can be too late for it.
    for _ in 0..20 {
        let office = Office::new().await;
        let (one, two) = (office.window, Uuid::new_v4());
        let (mut first, mut second) = (office.open_in(one).await, office.open_in(two).await);
        first.input.title = "First".into();
        second.input.title = "Second".into();
        // Long enough for both to look before one of them writes.
        office.world.fake.edit(|data| {
            let story = "/rest/api/3/issue/PAY-1".to_string();
            data.slow.insert(story, Duration::from_millis(200));
        });

        let answers = tokio::join!(office.send_in(one, &first), office.send_in(two, &second));

        let (earlier, later, notice) = match answers {
            (StoryAnswer::Done(_), StoryAnswer::Replaced(notice)) => ("First", "Second", notice),
            (StoryAnswer::Replaced(notice), StoryAnswer::Done(_)) => ("Second", "First", notice),
            (StoryAnswer::Done(_), StoryAnswer::NeedsConfirmation(_))
            | (StoryAnswer::NeedsConfirmation(_), StoryAnswer::Done(_)) => continue,
            other => panic!("the other title is named, not {other:?}"),
        };
        assert!(notice.text.contains(earlier), "{}", notice.text);
        assert_eq!((office.field(TITLE), office.changes()), (json!(later), 2));
        return;
    }
    panic!("they never saved at once");
}

#[tokio::test]
async fn a_title_that_a_colleague_changed_meanwhile_is_asked_about() {
    let office = Office::new().await;
    let mut page = office.open().await;
    page.input.title = "Mine".into();
    office
        .world
        .fake
        .edit(|data| data.lena_writes(1, TITLE, json!("Lena's")));

    let answer = office.send(&page).await;

    let StoryAnswer::NeedsConfirmation(question) = answer else {
        panic!("a question, not {answer:?}");
    };
    assert!(question.contains("Lena's"), "{question}");
    assert_eq!(
        (office.field(TITLE), office.changes()),
        (json!("Lena's"), 0)
    );
}

#[tokio::test]
async fn a_change_that_jira_refuses_says_why_and_stays_in_the_form() {
    let office = Office::new().await;
    let mut page = office.open().await;
    let old = office.field(TITLE);
    page.input.title = "Mine".into();
    office
        .world
        .fake
        .edit(|data| data.denied.push("EDIT_ISSUES"));

    let answer = office.send(&page).await;

    let StoryAnswer::NotSent { id, why } = answer else {
        panic!("not sent, not {answer:?}");
    };
    assert_eq!(id, page.id);
    assert!(why.contains("permission"), "{why}");
    assert_eq!(office.field(TITLE), old);
}

#[tokio::test]
async fn a_change_whose_answer_got_lost_is_found_in_jira() {
    let office = Office::new().await;
    let mut page = office.open().await;
    page.input.title = "Mine".into();
    office
        .world
        .fake
        .edit(|data| data.writes.loss = Some(Loss::AfterIt));

    let answer = office.send(&page).await;

    assert!(matches!(answer, StoryAnswer::Done(_)), "{answer:?}");
    assert_eq!((office.field(TITLE), office.changes()), (json!("Mine"), 1));
}

/// Else nobody could tell after a lost answer what the change replaced.
#[tokio::test]
async fn the_history_of_a_story_is_read_with_the_same_login() {
    let world = World::new();
    world
        .fake
        .edit(|data| data.lena_writes(1, TITLE, json!("Lena's")));
    let account = world.account();
    let key = StoryKey("PAY-1".into());

    let mark = account.history_mark(&key).await.expect("should read");

    assert!(mark.is_some());
    let story = account.open_story(&key).await.expect("should read");
    let mut input = story.input();
    input.title = "Mine".into();
    let (before, after) = story.changes(&input);
    let change = StoryChange {
        id: story.id,
        key,
        before,
        after,
        replaces: [].into(),
        drops: Vec::new(),
        exact: false,
        mark,
    };
    let missing = |landed: Landed| landed.missing.len();
    assert_eq!(account.find_change(&change).await.map(missing), Ok(1));
    let changed = account.edit_story(&change).await;
    assert!(matches!(changed, Ok(Changed::Saved(_))), "{changed:?}");
    assert_eq!(account.find_change(&change).await.map(missing), Ok(0));
    assert_eq!(world.logins(), 1);
}

#[tokio::test]
async fn what_the_user_may_not_do_is_read_with_the_same_login() {
    let world = World::new();
    world
        .fake
        .edit(|data| data.denied.push("MANAGE_SPRINTS_PERMISSION"));
    let account = world.account();

    let denied = account.denied(&["PAY".into()]).await;

    let sprints = Denied {
        project: "PAY".into(),
        right: Right::Sprints,
    };
    assert_eq!(denied, Ok(vec![sprints]));
    assert_eq!(world.logins(), 1);
}
