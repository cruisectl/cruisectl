//! How often a step has asked the model, and what that took.
//!
//! Antigravity CLI tells each answer in its output. But once a command runs in the background, it
//! holds back all that comes after it until the command ends, while the model goes on. It writes
//! each answer into the file of its conversation at once, though. An agent can write to both, so
//! for each answer the larger number counts.

use std::collections::BTreeMap;
use std::mem;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::Value;
use tokio::task::spawn_blocking;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::agent::growing::Growing;
use crate::agent::steps;
use crate::agent::used::{UsedTokens, sum};

/// Where it writes them, in the folder of the conversation among what the agent notes.
const FILE: &str = "transcript.jsonl";
const IN_FOLDER: &str = ".system_generated/logs";
/// A folder with the ID of the conversation, and the two above.
const DEPTH: usize = 3;

/// The answers of the model in this step by their number, which only grows in a conversation.
/// All clones are the same one.
#[derive(Clone, Default)]
pub(super) struct Answers(Arc<Mutex<BTreeMap<u64, Option<UsedTokens>>>>);

impl Answers {
    fn all(&self) -> MutexGuard<'_, BTreeMap<u64, Option<UsedTokens>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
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
            let folder = brain.join(id.to_string());
            Growing::from_now_on(&folder.join(IN_FOLDER).join(FILE))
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
        let (mut file, brain) = (mem::take(&mut self.file), self.brain.clone());
        let looking = spawn_blocking(move || {
            // In a new conversation there is no other one.
            let lines = file.look(|| steps::find(&brain, FILE, DEPTH));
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
        let folder = brain.path().join(ID.to_string()).join(IN_FOLDER);
        fs::create_dir_all(&folder).expect("create");
        let mut options = OpenOptions::new();
        let file = options.create(true).append(true).open(folder.join(FILE));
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
        let (mut meter, _) = meter(&brain, None, 2);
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
