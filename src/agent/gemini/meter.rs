//! What a step has used up, from the file of its conversation.
//!
//! Gemini CLI tells its tokens only at the end. But it writes down each answer of the model at
//! once, with what that took. An agent could change the file, so this only counts where nothing
//! else does: for a step that was cut off, or that ended together with cruisectl. For the
//! second, the answers that were counted are kept beside the conversation, where no agent can
//! change them.

use std::collections::{BTreeSet, HashMap};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent::lines::Lines;
use crate::agent::plain;
use crate::agent::used::{UsedTokens, sum};
use crate::files;

/// In bytes. No conversation that fits into a model is that long.
const MOST: u64 = 64 * 1024 * 1024;
const FILE: &str = "counted.json";

/// What nobody has to count any more.
#[derive(Default, Serialize, Deserialize)]
struct Counted {
    /// The IDs of the answers.
    answers: BTreeSet<String>,
    /// What an earlier conversation in this place took, if nobody has counted that.
    owed: Option<UsedTokens>,
}

impl Counted {
    /// A conversation from before has none. Nobody knows then what was counted, and nothing may
    /// count twice.
    fn read(own: &Path) -> Option<Self> {
        serde_json::from_slice(&plain::read(&own.join(FILE)).ok()?).ok()
    }

    fn save(&self, own: &Path) -> io::Result<()> {
        files::replace(&own.join(FILE), &serde_json::to_string(self)?)
    }
}

/// What was used up in the conversation at this place without anybody counting it. `file` is
/// its file, if there is one.
pub(super) fn owed(own: &Path, file: Option<PathBuf>) -> io::Result<Option<UsedTokens>> {
    let Some(counted) = Counted::read(own) else {
        return Ok(None);
    };
    let answers = file.map(answers).transpose()?.unwrap_or_default();
    let new = all(&answers, |id| !counted.answers.contains(id));
    Ok(sum(counted.owed, new))
}

/// Notes that a new conversation begins at this place.
pub(super) fn begin(own: &Path, owed: Option<UsedTokens>) -> io::Result<()> {
    let answers = BTreeSet::new();
    Counted { answers, owed }.save(own)
}

pub(super) struct Meter {
    /// The answers before this step, by their IDs.
    before: BTreeSet<String>,
    /// What earlier steps took without anybody counting it.
    pub owed: Option<UsedTokens>,
}

impl Meter {
    /// Has to be made before the step. `file` is there if a conversation goes on.
    pub fn new(own: &Path, file: Option<PathBuf>) -> io::Result<Self> {
        let owed = owed(own, file.clone())?;
        let before = file.map(answers).transpose()?.unwrap_or_default();
        let before = before.into_keys().collect();
        Ok(Self { before, owed })
    }

    /// What this step has used up. `None` if the file has no answer from it. From now on, all
    /// that is in the file counts as counted.
    pub fn end(self, own: &Path, file: Option<PathBuf>) -> io::Result<Option<UsedTokens>> {
        let now = file.map(answers).transpose()?.unwrap_or_default();
        let used = all(&now, |id| !self.before.contains(id));
        let counted = Counted {
            answers: now.into_keys().collect(),
            owed: None,
        };
        // First the old one goes. If that is all that works, the next step counts too little
        // rather than all of this again.
        let kept = files::remove_if_there(&own.join(FILE)).and_then(|()| counted.save(own));
        if let Err(error) = kept {
            tracing::warn!("could not note what was counted: {}", error.kind());
        }
        Ok(used)
    }
}

fn all(answers: &HashMap<String, UsedTokens>, counts: impl Fn(&str) -> bool) -> Option<UsedTokens> {
    let new = answers.iter().filter(|(id, _)| counts(id));
    new.fold(None, |all, (_, used)| sum(all, Some(*used)))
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

    /// A place with a conversation that has these lines.
    fn place(lines: &[String]) -> (TempDir, PathBuf) {
        let own = TempDir::new().expect("temp dir");
        let file = own.path().join("session.jsonl");
        write(&file, lines);
        (own, file)
    }

    fn write(file: &Path, lines: &[String]) {
        fs::write(file, lines.join("\n")).expect("write");
    }

    fn total(used: Option<UsedTokens>) -> Option<u64> {
        used.map(|used| used.all)
    }

    #[test]
    fn each_new_answer_counts_once() {
        let old = vec![answer("a", 10)];
        let (own, file) = place(&old);
        let own = own.path();
        let meter = || Meter::new(own, Some(file.clone())).expect("read");
        let first = meter();
        assert_eq!(first.end(own, Some(file.clone())).expect("read"), None);
        let second = meter();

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
        write(&file, &[old, new.to_vec()].concat());

        let expected = UsedTokens {
            all: 50,
            cached: Some(25),
        };
        let used = second.end(own, Some(file.clone())).expect("read");
        assert_eq!(used, Some(expected));
        assert_eq!(meter().owed, None);
    }

    /// As after a crash of the engine during a step.
    #[test]
    fn what_nobody_has_counted_is_owed_until_a_step_ends() {
        let (own, file) = place(&[answer("a", 10)]);
        let own = own.path();
        let owed_now = || total(owed(own, Some(file.clone())).expect("read"));
        // Nobody knows whether an older version has counted it.
        assert_eq!(owed_now(), None);
        begin(own, None).expect("write");
        assert_eq!(owed_now(), Some(10));
        begin(
            own,
            Some(UsedTokens::NOTHING.plus(UsedTokens {
                all: 5,
                cached: None,
            })),
        )
        .expect("write");
        assert_eq!(owed_now(), Some(15));

        let meter = Meter::new(own, Some(file.clone())).expect("read");
        assert_eq!(total(meter.owed), Some(15));
        write(&file, &[answer("a", 10), answer("b", 20)]);
        let used = meter.end(own, Some(file.clone())).expect("read");
        assert_eq!(total(used), Some(20));
        assert_eq!(owed_now(), None);
    }

    /// Rather too little than twice.
    #[test]
    fn a_count_that_can_not_be_kept_is_forgotten() {
        let (own, file) = place(&[answer("a", 10)]);
        let own = own.path();
        begin(own, None).expect("write");
        let meter = Meter::new(own, Some(file.clone())).expect("read");
        // Nothing can take the place of a folder.
        let counted = own.join(FILE);
        fs::remove_file(&counted).expect("remove");
        fs::create_dir(&counted).expect("a folder");
        write(&file, &[answer("a", 10), answer("b", 20)]);
        let used = meter.end(own, Some(file.clone())).expect("read");
        assert_eq!(total(used), Some(20));
        assert_eq!(owed(own, Some(file)).expect("read"), None);
    }
}
