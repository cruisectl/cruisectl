//! What an agent notices outside of its story: the words that ask it for that, and what is kept of
//! its answer.

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::timeout;

use super::carry_out::Task;
use super::words::Words;
use crate::agent::AgentEnd;
use crate::domain::noticed::{
    Claims, InCommit, LONGEST_WHAT, LONGEST_WHY, MOST_NOTICED, NoticedGap, Origin, StepNoticed,
    shape as list,
};
use crate::domain::weakened::Text;
use crate::domain::work::Step;

const PART: &str = "noticed";
/// For all files of an answer. The answer isn't saved before that, and it is worth more than they
/// are.
pub(super) const LONGEST_LOOK: Duration = Duration::from_secs(10);

/// The part of an answer about it.
pub(super) fn task() -> String {
    format!(
        "`{PART}`: what you have seen outside of this story that somebody should look at, such as \
        a bug in other code. Usually it is an empty list. Don't go looking for it, and change \
        nothing for it. What belongs to the story or to its change goes into the other parts of \
        your answer, never here. Give at most {MOST_NOTICED}, the most important one first, each \
        with:\n\
        \u{20} - `file`: the one file that it is about, by its path from the root of the repo. \
        Never name a folder. `null` if it isn't about a file.\n\
        \u{20} - `line`: where it is in that file, or `null`.\n\
        \u{20} - `what`: what is wrong, in one line with at most {LONGEST_WHAT} characters.\n\
        \u{20} - `why`: what follows from it, in at most {LONGEST_WHY} characters."
    )
}

/// The form of an answer, with this part too. The agent sees which form it should have. But the
/// programs of the agents refuse an answer as a whole if a part has another one, and no work may
/// be lost because of a remark beside it. So any form counts, and it doesn't have to be there.
pub(super) fn with_part(mut shape: Value) -> Value {
    shape["properties"][PART] = json!({ "anyOf": [list(), {}] });
    shape
}

pub(super) fn without_part(answer: &Value) -> Value {
    without(answer, PART)
}

/// The rest of an answer, for a reader that refuses what it doesn't know.
pub(super) fn without(answer: &Value, part: &str) -> Value {
    let mut rest = answer.clone();
    if let Some(rest) = rest.as_object_mut() {
        rest.remove(part);
    }
    rest
}

/// A list in which a `file` that begins with the folder of the agent is one of the repo.
pub(super) fn in_repo(folder: &Path, list: &Value) -> Value {
    let mut list = list.clone();
    for one in list.as_array_mut().into_iter().flatten() {
        if let Some(Value::String(file)) = one.get_mut("file") {
            let in_repo = Path::new(file.trim()).strip_prefix(folder);
            if let Some(path) = in_repo.ok().and_then(Path::to_str) {
                *file = path.into();
            }
        }
    }
    list
}

impl Words {
    /// See [`Script::noticed`](super::outside::Script::noticed). A path that begins with the
    /// folder of the agent is one of the repo, and no secret stays in what is saved.
    pub(super) fn noticed_in(&self, folder: &Path, answer: &Value) -> Claims {
        let noticed = in_repo(folder, &answer[PART]);
        Claims::read(&noticed, |text| self.hidden.redact(text))
    }
}

impl Task {
    /// What the agent has noticed, whatever becomes of the rest of its answer.
    pub(super) async fn noticed(&self, folder: &Path, end: &AgentEnd) -> StepNoticed {
        // These two only settle the checks and aren't asked for it, so nothing is missing.
        if matches!(self.record.step, Step::Agree | Step::Reply) {
            return StepNoticed::default();
        }
        let outside = &self.hub.outside;
        let Some(claims) = outside.script.noticed(folder, end) else {
            return StepNoticed::default();
        };
        let account = self.saved.beside.account.as_ref();
        let from = Origin {
            site: account.map(|account| account.site.to_ascii_lowercase()),
            repo: self.saved.work.repo.clone(),
            story: self.saved.work.story.clone(),
            step: self.record.id,
            at: outside.clock.now(),
        };
        let files = self.look_up_all(claims.paths().into_iter()).await;
        let left_out = claims.left_out;
        let noticed = claims.keep(&from, |path| {
            let file = files.iter().find(|(known, _)| known == path);
            file.map_or(InCommit::Unknown, |(_, found)| *found)
        });
        StepNoticed {
            noticed,
            gap: (left_out != Some(0)).then_some(NoticedGap { from, left_out }),
        }
    }

    /// Those that it finds in time, and before somebody stops the work.
    async fn look_up_all<'a>(
        &self,
        paths: impl Iterator<Item = &'a str> + Send,
    ) -> Vec<(String, InCommit)> {
        let mut files = Vec::new();
        let look = async {
            for path in paths {
                files.push((path.to_owned(), self.look_up(path).await));
            }
        };
        tokio::select! {
            biased;
            () = self.stop.cancelled() => {}
            _ = timeout(LONGEST_LOOK, look) => {}
        }
        files
    }

    /// In the commit that the agent began with, since its own changes aren't committed yet.
    async fn look_up(&self, path: &str) -> InCommit {
        let Ok(commit) = self.since() else {
            return InCommit::Unknown;
        };
        let folders = &self.hub.outside.folders;
        let text = folders.text_at(&self.place(), commit, path).await;
        text.map_or(InCommit::Unknown, |text| in_commit(text.as_ref()))
    }
}

/// What the text of a file in a commit says about it. `None` if the commit has no such file.
pub(super) fn in_commit(text: Option<&Text>) -> InCommit {
    match text {
        Some(Text::Whole(text)) => InCommit::Yes {
            lines: Some(text.lines().count()),
        },
        Some(_) => InCommit::Yes { lines: None },
        None => InCommit::No,
    }
}
