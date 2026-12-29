//! What a step has used up if it was cut off, from the file of its conversation.
//!
//! Gemini CLI tells its tokens only at the end. But it writes down each answer of the model at
//! once, with what that took. An agent could change the file, so this only counts where nothing
//! else does.

use std::collections::HashMap;
use std::io::{self, Read};
use std::path::PathBuf;

use serde_json::Value;

use crate::agent::lines::Lines;
use crate::agent::plain;
use crate::agent::used::{UsedTokens, sum};

/// In bytes. No conversation that fits into a model is that long.
const MOST: u64 = 64 * 1024 * 1024;

pub(super) struct Meter {
    /// What the answers before this step took, by their IDs.
    before: HashMap<String, UsedTokens>,
}

impl Meter {
    /// Has to be made before the step. `file` is there if a conversation goes on.
    pub fn new(file: Option<PathBuf>) -> io::Result<Self> {
        let before = file.map(answers).transpose()?.unwrap_or_default();
        Ok(Self { before })
    }

    /// What this step has used up. `None` if the file has no answer from it.
    pub fn since(&self, file: PathBuf) -> io::Result<Option<UsedTokens>> {
        let new = answers(file)?.into_iter();
        let new = new.filter(|(id, _)| !self.before.contains_key(id));
        Ok(new.fold(None, |all, (_, used)| sum(all, Some(used))))
    }
}

/// It writes an answer again when a tool has ended, so the last line about it counts.
fn answers(file: PathBuf) -> io::Result<HashMap<String, UsedTokens>> {
    let mut text = Vec::new();
    plain::open(&file)?.take(MOST).read_to_end(&mut text)?;
    let mut lines = Lines::default();
    let mut all = lines.take(&text);
    all.extend(lines.last());
    let answers = all.iter().filter_map(|line| {
        let line: Value = serde_json::from_slice(line).ok()?;
        let id = line["id"].as_str().filter(|_| line["type"] == "gemini")?;
        let tokens = &line["tokens"];
        let used = UsedTokens {
            all: tokens["total"].as_u64()?,
            cached: tokens["cached"].as_u64(),
        };
        Some((id.to_owned(), used))
    });
    Ok(answers.collect())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;
    use tempfile::TempDir;

    use super::*;

    fn answer(id: &str, total: u64) -> String {
        let tokens =
            json!({ "input": total - 1, "output": 1, "cached": total / 2, "total": total });
        json!({ "id": id, "type": "gemini", "content": "", "tokens": tokens }).to_string()
    }

    #[test]
    fn each_new_answer_counts_once() {
        let folder = TempDir::new().expect("temp dir");
        let file = folder.path().join("session.jsonl");
        let write = |lines: &[String]| fs::write(&file, lines.join("\n")).expect("write");
        let old = vec![answer("a", 10)];
        write(&old);
        let meter = Meter::new(Some(file.clone())).expect("read");
        assert_eq!(meter.since(file.clone()).expect("read"), None);

        let user = json!({ "id": "u", "type": "user", "tokens": { "total": 7 } }).to_string();
        let open = json!({ "id": "c", "type": "gemini", "tokens": null }).to_string();
        let new = [
            answer("a", 10),
            "{\"$set\": {}}".into(),
            "oops".into(),
            user,
            answer("b", 20),
            open,
            answer("b", 20),
            answer("c", 30),
        ];
        write(&[old, new.to_vec()].concat());

        let expected = UsedTokens {
            all: 50,
            cached: Some(25),
        };
        assert_eq!(meter.since(file.clone()).expect("read"), Some(expected));
        let first = Meter::new(None).expect("read");
        let all = first.since(file).expect("read").map(|used| used.all);
        assert_eq!(all, Some(60));
    }
}
