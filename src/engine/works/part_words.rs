//! What agents are told about a part of a change that was split.

use serde_json::{Value, json};

use super::outside::Failure;
use super::words::Briefing;
use crate::domain::proof::CriterionId;
use crate::domain::work::PartOf;
use crate::store::{PartTask, SavedWork};

const UNKNOWN: &str = "nobody knows any more what belongs to this part. Drop it, and what it had \
    stays in the work that was split";

/// In place of the order to build the whole story.
pub(super) const TASK: &str = "Make this part ready for a pull request of its own. The folder \
    already has its files as they are in the whole change. Build nothing new: take what is \
    missing here from the commit `whole`, and take out of the files in `shared` what belongs only \
    to other parts. The files have to build and their tests have to pass without the parts that \
    come later. If this part can't stand without a piece of a later one, take only that piece \
    along. A test that is only about what a later part brings goes out too, unless it is already \
    in the main branch: the whole change still has it, so that isn't against the rules. If a \
    file has the marks of a conflict, the main branch has changed the same place since. Then keep \
    what both sides want.";

const FOR_WRITER: &str = "- `part`: the change for this story was too big to be reviewed at once, \
    so it becomes several pull requests. You work on only one of them, which is part `number` of \
    `of`. `titles` are those of all parts in their order, `words` says what this one does, and \
    `criteria` are those of the story that it has to meet. Everything else that the story asks \
    for comes with other parts, so don't build it here. The commit `whole` has the whole change. \
    It is there only to read, for example with `git show`. `shared` names the files of this part \
    that other parts change too. In those in `conflicts`, the main branch had changed the same \
    place, so look there for the marks of a conflict. Those in `missing` belong to this part too, \
    but Git leaves them out here, for example because it ignores them. They stay in the whole \
    change: don't write them anew.\n";

const FOR_REVIEWER: &str = "- `part`: the change for this story was too big to be reviewed at once, \
    so it becomes several pull requests. This is only one of them, which is part `number` of \
    `of`. `titles` are those of all parts in their order, and `words` says what this one does. \
    `criteria` has only those of the story that this part has to meet. Everything else that the \
    story asks for comes with other parts: that it is missing here is no finding, and neither is \
    code that only a later part uses. But if something here breaks or only pretends to work \
    until a later part comes, that is a finding.\n";

pub(super) const PLAN: &str = "- `plan`: the plan for the whole story, by which the whole change was \
    built. Most of it can belong to other parts, so take from it only what is about this one.\n";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Reader {
    Writer,
    Reviewer,
}

/// `None` if the work is about all of its story. It is an error if nobody knows what belongs to
/// the part, since an agent would take it for the whole.
pub(super) fn task_of(saved: &SavedWork) -> Result<Option<(PartOf, &PartTask)>, Failure> {
    let Some(part) = saved.work.part else {
        return Ok(None);
    };
    let task = saved.beside.part.as_deref().ok_or_else(|| Failure {
        why: UNKNOWN.into(),
        again: false,
    })?;
    Ok(Some((part, task)))
}

/// Those of the criteria of the story that this work has to meet. What has changed in the story
/// since the split belongs to no part, so the work that was split meets it in the end.
pub(super) fn criteria_of(
    saved: &SavedWork,
    mut story: Vec<String>,
) -> Result<Vec<String>, Failure> {
    if let Some((_, task)) = task_of(saved)? {
        let its = CriterionId::of_all(&task.criteria);
        story.retain(|criterion| its.contains(&CriterionId::of(criterion)));
    }
    Ok(story)
}

impl Briefing {
    /// `criteria` are those of [`criteria_of`].
    pub(super) fn add_part(
        &mut self,
        saved: &SavedWork,
        criteria: &[String],
        reader: Reader,
    ) -> Result<(), Failure> {
        let Some((part, task)) = task_of(saved)? else {
            return Ok(());
        };
        let mut told: Value = json!({
            "number": part.number,
            "of": part.of,
            "titles": task.titles,
            "words": task.words,
        });
        let words = match reader {
            Reader::Writer => {
                told["criteria"] = json!(self.safe(criteria));
                told["shared"] = json!(task.shared);
                told["conflicts"] = json!(task.conflicts);
                told["missing"] = json!(task.missing);
                told["whole"] = task.whole.0.clone().into();
                FOR_WRITER
            }
            // It has its own list of the criteria, and only a copy of this commit.
            Reader::Reviewer => FOR_REVIEWER,
        };
        self.explain("part", &told, words);
        Ok(())
    }
}
