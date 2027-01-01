//! Keys that are held down while Jira is slow: the real engine behind the UI.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use crossterm::event::{KeyCode, KeyEvent};
use cruisectl::demo;
use cruisectl::domain::samples::status;
use cruisectl::domain::*;
use cruisectl::engine::Engine;
use cruisectl::ports::{
    Ask, Fetched, Jira, PortError, Ports, RankMove, Refusal, SprintMove, StatusMove, StoryMoved,
    Unplanned,
};
use cruisectl::protocol::{ActionOutcome, ToEngine, ToUi};
use cruisectl::store::Store;
use cruisectl::ui::app::{App, Effect};
use cruisectl::ui::keymap::KeyMap;
use cruisectl::ui::signs;
use jiff::Timestamp;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use tokio::task::JoinHandle;
use tokio::time::sleep;
use uuid::Uuid;

/// Takes 700 ms for every change.
struct SlowJira(Arc<dyn Jira>);

async fn slowly<T>(change: impl Future<Output = T>) -> T {
    sleep(Duration::from_millis(350)).await;
    let answer = change.await;
    sleep(Duration::from_millis(350)).await;
    answer
}

#[async_trait]
impl Jira for SlowJira {
    async fn fetch(&self, ask: &Ask) -> Result<Fetched, PortError> {
        self.0.fetch(ask).await
    }

    async fn details(&self, key: &StoryKey, known: Option<u64>) -> Result<StoryDetails, PortError> {
        self.0.details(key, known).await
    }

    async fn move_story(&self, change: &StatusMove) -> Result<StoryMoved, PortError> {
        slowly(self.0.move_story(change)).await
    }

    async fn rank(&self, change: &RankMove) -> Result<(), PortError> {
        slowly(self.0.rank(change)).await
    }

    async fn set_sprint(&self, change: &SprintMove) -> Result<Vec<Refusal>, Unplanned> {
        slowly(self.0.set_sprint(change)).await
    }
}

/// The virtual clock jumps to whatever happens next.
fn with_paused_clock(test: impl Future<Output = ()>) {
    let mut runtime = tokio::runtime::Builder::new_current_thread();
    let runtime = runtime.enable_time().start_paused(true).build();
    runtime.expect("runtime").block_on(test);
}

fn now() -> Timestamp {
    "2026-03-10T12:00:00Z".parse().expect("a time")
}

/// The window, as somebody at the keys has it in front of them.
struct Window(App);

impl Window {
    fn open(command: &str, data: Snapshot) -> Self {
        let mut app = App::new(KeyMap::default());
        app.on_message(ToUi::Snapshot(Box::new(data)));
        let mut window = Self(app);
        window.keys(command);
        window.key(KeyCode::Enter);
        window
    }

    /// Looks at the screen for a second before the key.
    fn key(&mut self, code: KeyCode) -> Vec<Effect> {
        self.lines();
        let then = now() + Duration::from_secs(1);
        self.0.on_key(KeyEvent::from(code), then)
    }

    fn keys(&mut self, text: &str) -> Vec<Effect> {
        let keys = text.chars();
        keys.flat_map(|key| self.key(KeyCode::Char(key))).collect()
    }

    fn lines(&self) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(100, 40)).expect("terminal");
        let frame = terminal.draw(|frame| self.0.draw(frame, now()));
        let buffer = frame.expect("should draw").buffer;
        let text = |row: &[ratatui::buffer::Cell]| {
            let row: String = row.iter().map(ratatui::buffer::Cell::symbol).collect();
            row.trim_end().to_string()
        };
        buffer.content.chunks(100).map(text).collect()
    }

    /// The line for messages, above the one with the keys.
    fn bottom(&self) -> String {
        let mut lines = self.lines();
        lines.swap_remove(lines.len() - 2)
    }

    fn shows(&self, text: &str) -> bool {
        self.lines().iter().any(|line| line.contains(text))
    }

    /// Moves the cursor from the top to the row with the text.
    fn go_to(&mut self, text: &str) {
        let is_there = |line: &String| {
            let is_on = line.chars().nth(1).map(String::from);
            is_on.as_deref() == Some(signs::CURSOR) && line.contains(text)
        };
        self.keys("gg");
        for _ in 0..40 {
            if self.lines().iter().any(is_there) {
                return;
            }
            self.keys("j");
        }
        panic!("no row with {text:?} in\n{}", self.lines().join("\n"));
    }
}

struct Desk {
    ui: Window,
    engine: Engine,
    me: Uuid,
    jira: Arc<dyn Jira>,
    sent: VecDeque<(u64, JoinHandle<ActionOutcome>)>,
    _folder: tempfile::TempDir,
}

impl Desk {
    async fn new(command: &str) -> Self {
        let real = demo::ports(now());
        let jira = real.jira.clone();
        let ports = Ports {
            jira: Arc::new(SlowJira(real.jira)),
            ..real
        };
        let folder = tempfile::tempdir().expect("temp dir");
        let store = Store::open(&folder.path().join("data.db")).expect("open");
        let engine = Engine::new(ports, store, true);
        engine.sync().await;
        let shown = engine.subscribe().borrow().as_ref().clone();
        let mut desk = Self {
            ui: Window::open(command, shown),
            engine,
            me: Uuid::new_v4(),
            jira,
            sent: VecDeque::new(),
            _folder: folder,
        };
        desk.catch_up().await;
        desk
    }

    /// Presses the key, and hands over what the engine has to say after a while.
    async fn press(&mut self, key: &str, then: u64) {
        for effect in self.ui.keys(key) {
            let Effect::Send(ToEngine::Act {
                id,
                account,
                action,
                confirmed,
            }) = effect
            else {
                panic!("{effect:?}");
            };
            let (engine, me) = (self.engine.clone(), self.me);
            let task = async move {
                engine
                    .act_for(account.as_ref(), me, id, action, confirmed)
                    .await
            };
            self.sent.push_back((id, tokio::spawn(task)));
        }
        sleep(Duration::from_millis(then)).await;
    }

    async fn catch_up(&mut self) {
        let shown = self.engine.subscribe().borrow().as_ref().clone();
        self.ui.0.on_message(ToUi::Snapshot(Box::new(shown)));
        for (id, task) in std::mem::take(&mut self.sent) {
            if task.is_finished() {
                let answer = task.await.expect("act");
                let answer = ToUi::Outcome {
                    id,
                    outcome: answer,
                };
                self.ui.0.on_message(answer);
            } else {
                self.sent.push_back((id, task));
            }
        }
        self.ui.lines();
    }

    async fn in_jira(&self, name: &str) -> (usize, usize) {
        let data = self.jira.fetch(&Ask::everything()).await.expect("fetch");
        let data = data.data.expect("data");
        let find = |story: &&Story| story.key.0 == name;
        let story = data.stories.iter().find(find).expect("known").clone();
        let mut list: Vec<_> = data.stories.iter().collect();
        list.retain(|other| other.sprint == story.sprint);
        list.sort_by_key(|other| other.rank);
        let place = list.iter().position(|other| other.key == story.key);
        (place.expect("in its list"), list.len())
    }
}

/// Of the ten stories in the sprint, nine presses lead from one end to the
/// other, however slow Jira is. Only the next press says that it is the end.
#[test]
fn a_story_that_is_ranked_quickly_stops_exactly_at_the_end() {
    with_paused_clock(async {
        for (name, key, end, says) in [
            ("PAY-155", "J", 9, " Already last."),
            ("PAY-130", "K", 0, " Already first."),
        ] {
            for pause in [30, 300, 900] {
                let mut desk = Desk::new(":backlog").await;
                desk.ui.go_to(name);
                for number in 1..=9 {
                    desk.press(key, pause).await;
                    assert_ne!(desk.ui.bottom(), says, "press {number}");
                    desk.catch_up().await;
                }
                for _ in 0..3 {
                    desk.press(key, 0).await;
                    assert_eq!(desk.ui.bottom(), says, "every {pause} ms");
                }
                sleep(Duration::from_secs(5)).await;
                desk.catch_up().await;
                assert_eq!(desk.in_jira(name).await, (end, 10));
                assert!(desk.sent.is_empty());
            }
        }
    });
}

#[test]
fn a_card_that_is_moved_quickly_stops_exactly_at_the_outer_column() {
    with_paused_clock(async {
        for pause in [30, 300, 900] {
            let mut desk = Desk::new(":board").await;
            for _ in 0..3 {
                desk.press("L", pause).await;
                assert!(!desk.ui.shows("There is no column"));
                desk.catch_up().await;
            }
            desk.press("L", 0).await;
            assert_eq!(desk.ui.bottom(), " There is no column to the right.");
            sleep(Duration::from_secs(5)).await;
            desk.catch_up().await;
            let stories = desk.jira.fetch(&Ask::everything()).await.expect("fetch");
            let stories = stories.data.expect("data").stories;
            let moved = stories.iter().find(|story| story.key.0 == "PAY-155");
            assert_eq!(moved.expect("known").status, status("Done"));
        }
    });
}

/// Presses that arrive before the engine has shown the last one count once, but
/// they never claim an end that is not there.
#[test]
fn presses_before_the_answer_of_the_engine_claim_nothing() {
    with_paused_clock(async {
        let mut desk = Desk::new(":backlog").await;
        desk.ui.go_to("PAY-129");
        for _ in 0..4 {
            desk.press("J", 0).await;
            assert_ne!(desk.ui.bottom(), " Already last.");
        }
        sleep(Duration::from_millis(1)).await;
        desk.catch_up().await;

        desk.press("J", 0).await;

        assert_eq!(desk.ui.bottom(), " Already last.");
        sleep(Duration::from_secs(5)).await;
        desk.catch_up().await;
        assert_eq!(desk.in_jira("PAY-129").await.0, 9);
    });
}
