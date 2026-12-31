//! How an agent starts where our sandbox doesn't work, beside the user: with their own login and
//! settings, as if they had typed its name in a terminal. Only the first words come from us.

use std::path::Path;

use uuid::Uuid;

use super::{LiveError, LiveJob, TaskFile, check, first_words, folder_name, task};
use crate::agent::agents::{check_terminal, known};
use crate::ai::Program;

/// Makes the arguments of one program.
pub(in crate::agent) type Unguarded = fn(&AsUser) -> Vec<String>;

/// What a program has to know, already checked.
pub(in crate::agent) struct AsUser<'a> {
    pub model: Option<&'a str>,
    /// A new one.
    pub conversation: Uuid,
    /// The full path of the file with the task.
    pub task: &'a str,
    pub words: &'a str,
}

/// Why this program can't start without our sandbox, although it could with it.
pub fn check_unguarded(program: Program) -> Result<(), LiveError> {
    adapter(program).map(|_| ())
}

fn adapter(program: Program) -> Result<Unguarded, LiveError> {
    check_terminal(program)?;
    let adapter = known(program).terminal.unguarded();
    adapter.ok_or(LiveError::NeedsSandbox(program))
}

/// The arguments, and the file that has to be there before.
pub(super) fn unguarded_start(
    job: &LiveJob,
    temp: &Path,
) -> Result<(Vec<String>, Option<TaskFile>), LiveError> {
    let arguments = adapter(job.choice.program)?;
    check(&job.choice)?;
    let Some(brief) = &job.brief else {
        return Ok((Vec::new(), None));
    };
    let task = task(brief, &folder_name(temp)?)?;
    let place = task.path.display().to_string();
    let arguments = arguments(&AsUser {
        model: job.choice.model.as_deref(),
        conversation: job.conversation.id,
        task: &place,
        words: &first_words(&task, &place),
    });
    Ok((arguments, Some(task)))
}
