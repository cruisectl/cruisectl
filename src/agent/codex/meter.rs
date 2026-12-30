//! How often a step has asked the model, from the file of its conversation.
//!
//! Codex tells its commands, but not that it only waits for one or looks at a picture. Each
//! of that is another question to the model, which costs money. It writes down every answer
//! in that file, though. An agent could change it, so this is only one of two counts.

use std::mem;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;
use tokio::sync::watch;
use tokio::task::spawn_blocking;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

use super::step::tokens;
use super::thread::{Thread, find};
use crate::agent::growing::Growing;
use crate::agent::used::UsedTokens;

pub(in crate::agent) struct Meter {
    seen: Seen,
    told: watch::Sender<Count>,
    most: u64,
    pause: Duration,
    is_over: bool,
}

/// The answers of the model in this step, and the tokens of the whole conversation, also
/// before it.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Count {
    pub answers: u64,
    pub tokens: Option<UsedTokens>,
}

/// What was found in the file so far.
#[derive(Default)]
struct Seen {
    sessions: PathBuf,
    file: Growing,
    answers: u64,
    /// As it told them last.
    last: Option<UsedTokens>,
    /// Of the whole conversation, also before this step.
    tokens: Option<UsedTokens>,
}

impl Meter {
    /// Has to be made before Codex starts. `thread` is the conversation that goes on: what
    /// it has already doesn't count.
    pub(super) fn new(sessions: PathBuf, thread: Option<Thread>, most: u32) -> Self {
        let file = thread.and_then(|thread| thread.file_in(&sessions));
        let file = file.map(|file| Growing::from_now_on(&file));
        Self {
            seen: Seen {
                sessions,
                file: file.unwrap_or_default(),
                ..Seen::default()
            },
            told: watch::Sender::default(),
            most: most.into(),
            pause: Duration::from_secs(2),
            is_over: false,
        }
    }

    /// Returns when the model was asked too often, or when this is `over`.
    pub async fn watch(&mut self, over: &CancellationToken) {
        while !self.is_over {
            tokio::select! {
                () = over.cancelled() => return,
                () = sleep(self.pause) => {}
            }
            self.look().await;
            self.is_over = self.answers() > self.most;
        }
    }

    pub async fn look(&mut self) {
        let mut seen = mem::take(&mut self.seen);
        let looking = spawn_blocking(move || {
            seen.look();
            seen
        });
        self.seen = looking.await.unwrap_or_default();
        self.told.send_replace(Count {
            answers: self.seen.answers,
            tokens: self.seen.tokens,
        });
    }

    /// What it finds from now on, for others.
    pub(super) fn count(&self) -> watch::Receiver<Count> {
        self.told.subscribe()
    }

    /// Whether the step was ended for this.
    pub fn is_over(&self) -> bool {
        self.is_over
    }

    pub fn answers(&self) -> u64 {
        self.seen.answers
    }

    pub fn tokens(&self) -> Option<UsedTokens> {
        self.seen.tokens
    }
}

impl Seen {
    fn look(&mut self) {
        // In a new conversation there is no other one.
        let lines = self.file.look(|| find(&self.sessions, ".jsonl"));
        for line in lines {
            self.count(&line);
        }
    }

    fn count(&mut self, line: &[u8]) {
        let Ok(event) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        let about = &event["payload"];
        if about["type"] != "token_count" {
            return;
        }
        let tokens = tokens(&about["info"]["total_token_usage"]);
        // It can also tell the same again, such as with a new limit of the service.
        if tokens.is_some() && tokens != self.last {
            self.answers += 1;
            self.last = tokens;
            // It says zero once a conversation got too long.
            let all = |used: Option<UsedTokens>| used.map(|used| used.all);
            if all(tokens) > all(self.tokens) {
                self.tokens = tokens;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{self, OpenOptions};
    use std::io::Write;

    use serde_json::json;
    use tempfile::TempDir;
    use uuid::Uuid;

    use super::*;

    const THREAD: Thread = Thread {
        id: Uuid::from_u128(7),
        tokens: None,
        cached: None,
    };

    fn all(meter: &Meter) -> Option<u64> {
        meter.tokens().map(|used| used.all)
    }

    fn answered(input: u64) -> String {
        let total = json!({"input_tokens": input, "output_tokens": 5});
        let about = json!({"type": "token_count", "info": {"total_token_usage": total}});
        format!("{}\n", json!({"type": "event_msg", "payload": about}))
    }

    fn file(sessions: &TempDir) -> PathBuf {
        let day = sessions.path().join("2026/12/27");
        fs::create_dir_all(&day).expect("create");
        day.join(format!("rollout-2026-12-27T13-19-03-{}.jsonl", THREAD.id))
    }

    fn add(path: &PathBuf, text: &str) {
        let mut options = OpenOptions::new();
        let file = options.create(true).append(true).open(path);
        file.expect("open")
            .write_all(text.as_bytes())
            .expect("write");
    }

    #[tokio::test]
    async fn each_answer_of_the_model_counts_once() {
        let sessions = TempDir::new().expect("temp dir");
        let mut meter = Meter::new(sessions.path().into(), None, 9);
        meter.look().await;
        assert_eq!((meter.answers(), all(&meter)), (0, None));

        let file = file(&sessions);
        let (whole, half) = (answered(10), answered(20));
        let (start, rest) = half.split_at(30);
        add(&file, &format!("oops\n{{}}\n{whole}{whole}{start}"));
        meter.look().await;
        assert_eq!((meter.answers(), all(&meter)), (1, Some(15)));
        add(&file, rest);
        // What a command wrote isn't such a line.
        let said = json!({"type": "response_item", "payload": {"output": answered(30)}});
        add(&file, &format!("{said}\n"));
        meter.look().await;
        assert_eq!((meter.answers(), all(&meter)), (2, Some(25)));

        let too_long = answered(0).replace("\"output_tokens\":5", "\"output_tokens\":0");
        add(&file, &too_long);
        meter.look().await;
        assert_eq!((meter.answers(), all(&meter)), (3, Some(25)));
    }

    #[tokio::test]
    async fn only_what_is_new_in_a_conversation_counts() {
        let sessions = TempDir::new().expect("temp dir");
        let file = file(&sessions);
        add(&file, &answered(10));
        let mut meter = Meter::new(sessions.path().into(), Some(THREAD), 9);
        add(&file, &answered(20));

        meter.look().await;

        assert_eq!((meter.answers(), all(&meter)), (1, Some(25)));
    }

    #[tokio::test]
    async fn only_more_answers_than_allowed_end_a_step() {
        let sessions = TempDir::new().expect("temp dir");
        let file = file(&sessions);
        let mut meter = Meter::new(sessions.path().into(), None, 2);
        meter.pause = Duration::from_millis(10);
        add(&file, &format!("{}{}", answered(10), answered(20)));
        let over = CancellationToken::new();
        let ending = async {
            sleep(Duration::from_millis(300)).await;
            over.cancel();
        };

        tokio::join!(meter.watch(&over), ending);
        assert_eq!((meter.answers(), meter.is_over()), (2, false));

        add(&file, &answered(30));
        let never = CancellationToken::new();
        let watching = meter.watch(&never);
        let ended = tokio::time::timeout(Duration::from_secs(20), watching).await;
        ended.expect("should end by itself");
        assert!(meter.is_over());
    }

    /// By an agent that would like to go on for longer.
    #[tokio::test]
    async fn a_file_that_is_moved_or_cut_still_counts() {
        let sessions = TempDir::new().expect("temp dir");
        let file = file(&sessions);
        add(&file, &answered(10));
        let mut meter = Meter::new(sessions.path().into(), None, 9);
        meter.look().await;

        let away = sessions.path().join("away");
        fs::rename(&file, &away).expect("move");
        add(&file, "another one\n");
        add(&away, &answered(20));
        meter.look().await;
        assert_eq!(meter.answers(), 2);

        fs::write(&away, "").expect("cut");
        add(&away, &answered(30));
        meter.look().await;
        assert_eq!(meter.answers(), 3);
    }
}
