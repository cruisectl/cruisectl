//! Which stories the user means with `:ready` for several. The board decides, and only here
//! is it known what of it couldn't be read.

use super::verdict::capital;
use super::{Account, Engine};
use crate::clean::clean;
use crate::domain::{ManyStories, Snapshot, Story, StoryKey, is_unstarted};

const NOT_HERE: &str = "Nothing was checked, because the account changed.";
const NO_COLUMNS: &str = "The columns of your board couldn't be read, so cruisectl can't tell which \
                          stories have started already. Type :sync and try again.";
const ALL_STARTED: &str =
    "All selected stories have started already, so there is nothing to check.";
const NO_SPRINT: &str =
    "Your board doesn't have this sprint any more. Go to a story of another one.";

pub(super) struct Picked {
    pub stories: Vec<StoryKey>,
    /// What the user has to know about them. Without any, it says why.
    pub remarks: Vec<String>,
}

impl Engine {
    /// Only those that nobody has started.
    pub(super) fn pick(&self, account: &Account, of: ManyStories) -> Result<Picked, String> {
        let mut state = self.lock();
        // Also notices a change that nobody has noticed yet.
        self.jira_now(&mut state);
        if state.whose.account != *account {
            return Err(NOT_HERE.into());
        }
        let board = state.snapshot();
        if board.first_column().is_none() {
            return Err(NO_COLUMNS.into());
        }
        match of {
            ManyStories::Selected(keys) => Ok(among(&board, keys)),
            ManyStories::Sprint(id) => {
                if !board.sprints.iter().any(|sprint| sprint.id == id) {
                    return Err(NO_SPRINT.into());
                }
                let name = clean(&state.board.list_name(Some(id)));
                let unread = state.unread_list(Some(id));
                in_sprint(&board, (id, &name), unread.as_deref())
            }
        }
    }

    /// Whether the board says that somebody has started or finished this story.
    pub(super) fn has_begun(&self, account: &Account, key: &StoryKey) -> bool {
        let state = self.lock();
        state.whose.account == *account && is_begun(&state.snapshot(), key)
    }
}

/// What the board doesn't have is read from Jira anyway. Without columns no story has begun.
fn is_begun(board: &Snapshot, key: &StoryKey) -> bool {
    let mut stories = board.stories.iter();
    let story = stories.find(|story| story.key == *key);
    story.is_some_and(|story| !is_unstarted(board, story))
}

fn among(board: &Snapshot, mut keys: Vec<StoryKey>) -> Picked {
    let all = keys.len();
    keys.retain(|key| !is_begun(board, key));
    let remark = match all - keys.len() {
        0 => None,
        begun if begun == all => Some(ALL_STARTED.into()),
        begun => {
            let has = if begun == 1 { "has" } else { "have" };
            Some(format!(
                "{begun} of the {all} selected stories {has} started already, so only the others \
                 count here."
            ))
        }
    };
    Picked {
        stories: keys,
        remarks: remark.into_iter().collect(),
    }
}

/// Without sub-tasks: the check of their story sees them.
fn in_sprint(
    board: &Snapshot,
    (id, name): (u64, &str),
    unread: Option<&str>,
) -> Result<Picked, String> {
    let is_open = |story: &&Story| {
        story.sprint == Some(id) && story.sub_task_of.is_none() && is_unstarted(board, story)
    };
    let mut open: Vec<&Story> = board.stories.iter().filter(is_open).collect();
    open.sort_by_key(|story| (story.rank, &story.key));
    let count = match open.len() {
        0 => "no story".to_string(),
        1 => "1 story".into(),
        many => format!("{many} stories"),
    };
    let unread = unread.map(|unread| capital(&clean(unread)));
    let remarks = match (open.is_empty(), unread) {
        (true, Some(unread)) => {
            return Err(format!(
                "{unread}, so cruisectl can't tell what is left to check there. Type :sync and \
                 try again."
            ));
        }
        (true, None) => {
            vec![format!(
                "Nothing is left to check in {name}: no story waits for its start."
            )]
        }
        (false, unread) => {
            let missing = unread.map(|unread| format!("{unread}, so there may be more."));
            let found = format!("{name} has {count} that nobody has started.");
            [capital(&found)].into_iter().chain(missing).collect()
        }
    };
    Ok(Picked {
        stories: open.into_iter().map(|story| story.key.clone()).collect(),
        remarks,
    })
}
