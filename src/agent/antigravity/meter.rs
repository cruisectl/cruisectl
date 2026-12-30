//! How often a step has asked the model, and what that took.
//!
//! Antigravity CLI tells each answer in its output. But once a command runs in the background, it
//! holds back all that comes after it until the command ends, while the model goes on. It writes
//! each answer into the file of its conversation at once, though. An agent can write to both, so
//! for each answer the larger number counts.

use std::collections::BTreeMap;
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use serde_json::Value;
use tokio::task::spawn_blocking;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::agent::growing::Growing;
use crate::agent::used::{UsedTokens, sum};

/// Where it writes them, in the folder of the conversation among what the agent notes.
const FILE: &str = ".system_generated/logs/transcript.jsonl";

/// The answers of the model in this step by their number, which only grows in a conversation.
/// All clones are the same one.
#[derive(Clone, Default)]
pub(super) struct Answers {
    all: Arc<Mutex<BTreeMap<u64, Option<UsedTokens>>>>,
    conversation: Arc<OnceLock<Uuid>>,
}

impl Answers {
    fn all(&self) -> MutexGuard<'_, BTreeMap<u64, Option<UsedTokens>>> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Names their conversation. Only the first name counts, since Antigravity CLI tells it before
    /// the agent can do anything. The agent can make files for others.
    pub fn are_of(&self, conversation: Uuid) {
        self.conversation.get_or_init(|| conversation);
    }

    pub fn add(&self, number: u64, tokens: Option<UsedTokens>) {
        let mut all = self.all();
        let known = all.entry(number).or_default();
        let size = |tokens: Option<UsedTokens>| tokens.map(|tokens| tokens.all);
        if size(tokens) > size(*known) {
            *known = tokens;
        }
    }

    pub fn count(&self) -> u64 {
        self.before(u64::MAX)
    }

    /// How many came before the one with this number.
    pub fn before(&self, number: u64) -> u64 {
        let count = self.all().range(..number).count();
        count.try_into().unwrap_or(u64::MAX)
    }

    pub fn tokens(&self) -> Option<UsedTokens> {
        self.all().values().copied().fold(None, sum)
    }
}

/// Follows the file of the conversation while a step runs.
pub(super) struct Meter {
    brain: PathBuf,
    file: Growing,
    answers: Answers,
    most: u64,
    pause: Duration,
    is_over: bool,
}

impl Meter {
    /// Has to be made before Antigravity CLI starts. `goes_on` is the conversation that goes on:
    /// what it has already doesn't count. `brain` is where an agent has its notes.
    pub fn new(brain: PathBuf, goes_on: Option<Uuid>, answers: Answers, most: u64) -> Self {
        let file = goes_on.map(|id| {
            answers.are_of(id);
            Growing::from_now_on(&file_of(&brain, id))
        });
        Self {
            brain,
            file: file.unwrap_or_default(),
            answers,
            most,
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
            self.is_over = self.answers.count() > self.most;
        }
    }

    pub async fn look(&mut self) {
        let Some(id) = self.answers.conversation.get() else {
            return;
        };
        let (mut file, path) = (mem::take(&mut self.file), file_of(&self.brain, *id));
        let looking = spawn_blocking(move || {
            let lines = file.look(|| Some(path));
            (file, lines)
        });
        let Ok((file, lines)) = looking.await else {
            return;
        };
        self.file = file;
        for (number, tokens) in lines.iter().filter_map(|line| answer(line)) {
            self.answers.add(number, tokens);
        }
    }

    /// Whether the step was ended for this.
    pub fn is_over(&self) -> bool {
        self.is_over
    }
}

fn file_of(brain: &Path, conversation: Uuid) -> PathBuf {
    brain.join(conversation.to_string()).join(FILE)
}

fn answer(line: &[u8]) -> Option<(u64, Option<UsedTokens>)> {
    let step: Value = serde_json::from_slice(line).ok()?;
    let number = step["step_index"].as_u64();
    let number = number.filter(|_| step["type"] == "PLANNER_RESPONSE")?;
    Some((number, tokens(&step)))
}

/// What one answer took, as both places write it.
pub(super) fn tokens(usage: &Value) -> Option<UsedTokens> {
    let count = |name: &str| usage[name].as_u64();
    let cached = count("cache_read_tokens");
    // Those from a cache aren't in the input, but what it thought is in the output.
    let others = [count("output_tokens"), cached].into_iter().flatten();
    let all = others.fold(count("input_tokens")?, u64::saturating_add);
    Some(UsedTokens { all, cached })
}

#[cfg(test)]
mod tests {
    use std::fs::{self, OpenOptions};
    use std::io::Write;

    use serde_json::json;
    use tempfile::TempDir;

    use super::*;

    const ID: Uuid = Uuid::from_u128(7);

    /// As the real one writes it.
    fn answered(number: u64, output: u64) -> String {
        let answer = json!({
            "step_index": number, "source": "MODEL", "type": "PLANNER_RESPONSE",
            "input_tokens": 60, "cache_read_tokens": 40, "output_tokens": output,
        });
        format!("{answer}\n")
    }

    fn add(brain: &TempDir, text: &str) {
        add_to(brain, ID, text);
    }

    fn add_to(brain: &TempDir, conversation: Uuid, text: &str) {
        let file = file_of(brain.path(), conversation);
        fs::create_dir_all(file.parent().expect("a folder")).expect("create");
        let mut options = OpenOptions::new();
        let file = options.create(true).append(true).open(file);
        file.expect("open")
            .write_all(text.as_bytes())
            .expect("write");
    }

    fn meter(brain: &TempDir, goes_on: Option<Uuid>, most: u64) -> (Meter, Answers) {
        let answers = Answers::default();
        let mut meter = Meter::new(brain.path().into(), goes_on, answers.clone(), most);
        meter.pause = Duration::from_millis(10);
        (meter, answers)
    }

    fn all(answers: &Answers) -> (u64, Option<u64>) {
        (answers.count(), answers.tokens().map(|used| used.all))
    }

    #[tokio::test]
    async fn each_answer_counts_once_with_its_larger_number() {
        let brain = TempDir::new().expect("temp dir");
        let (mut meter, answers) = meter(&brain, None, 9);
        answers.are_of(ID);
        meter.look().await;
        assert_eq!(all(&answers), (0, None));

        let result = json!({"step_index": 2, "type": "GENERIC", "input_tokens": 900});
        let (whole, half) = (answered(1, 5), answered(3, 5));
        let (start, rest) = half.split_at(30);
        add(&brain, &format!("oops\n{{}}\n{whole}{result}\n{start}"));
        meter.look().await;
        assert_eq!(all(&answers), (1, Some(105)));
        add(&brain, rest);
        meter.look().await;
        assert_eq!(all(&answers), (2, Some(210)));
        assert_eq!(answers.tokens().and_then(|used| used.cached), Some(80));

        // Antigravity CLI tells the same later, or an agent something else.
        let usage = |output: u64| {
            tokens(&json!({"input_tokens": 60, "cache_read_tokens": 40, "output_tokens": output}))
        };
        answers.add(1, usage(5));
        answers.add(3, tokens(&json!({"input_tokens": 0})));
        answers.add(3, None);
        assert_eq!(all(&answers), (2, Some(210)));
        answers.add(3, usage(6));
        assert_eq!(all(&answers), (2, Some(211)));
        assert_eq!(
            [1, 2, 3, 4].map(|number| answers.before(number)),
            [0, 1, 1, 2]
        );
    }

    /// Its files would hide what the model does.
    #[tokio::test]
    async fn an_agent_can_not_make_another_file_count() {
        let brain = TempDir::new().expect("temp dir");
        let (mut meter, answers) = meter(&brain, None, 9);
        let others = (100..120).map(Uuid::from_u128);
        for other in others {
            add_to(&brain, other, "");
        }
        meter.look().await;
        answers.are_of(ID);
        answers.are_of(Uuid::from_u128(100));
        add(&brain, &answered(1, 5));

        meter.look().await;

        assert_eq!(all(&answers), (1, Some(105)));
    }

    #[tokio::test]
    async fn only_what_is_new_in_a_conversation_counts() {
        let brain = TempDir::new().expect("temp dir");
        add(&brain, &answered(1, 5));
        let (mut meter, answers) = meter(&brain, Some(ID), 9);
        add(&brain, &answered(5, 5));

        meter.look().await;

        assert_eq!(all(&answers), (1, Some(105)));
    }

    #[tokio::test]
    async fn only_more_answers_than_allowed_end_a_step() {
        let brain = TempDir::new().expect("temp dir");
        let (mut meter, answers) = meter(&brain, None, 2);
        answers.are_of(ID);
        add(&brain, &(answered(1, 5) + &answered(3, 5)));
        let over = CancellationToken::new();
        let ending = async {
            sleep(Duration::from_millis(300)).await;
            over.cancel();
        };
        tokio::join!(meter.watch(&over), ending);
        assert!(!meter.is_over());

        add(&brain, &answered(5, 5));
        let never = CancellationToken::new();
        let ended = tokio::time::timeout(Duration::from_secs(20), meter.watch(&never)).await;
        ended.expect("should end by itself");
        assert!(meter.is_over());
    }
}
