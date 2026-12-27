//! Finds the board of the user.

use tokio::runtime::Runtime;

use super::Context;
use crate::config::setup::{SetupError, Talk};
use crate::jira::{BoardChoice, Client, boards, rights};
use crate::ports::PortError;

/// Why there is no board yet.
pub(super) enum NoBoard {
    Setup(SetupError),
    Jira(PortError),
}

impl<E: Into<SetupError>> From<E> for NoBoard {
    fn from(error: E) -> Self {
        Self::Setup(error.into())
    }
}

/// Asks for a project until it has a board, and then which one it is.
pub(super) fn pick_board(
    context: &mut Context,
    runtime: &Runtime,
    client: &Client,
) -> Result<u64, NoBoard> {
    let talk = &mut context.talk();
    loop {
        let question = "Key of your Jira project, such as PAY";
        let project = talk.ask(question)?.to_uppercase();
        let choices = if project.is_empty() {
            Err("Please type a project.".to_string())
        } else {
            runtime
                .block_on(find(client, &project))
                .map_err(NoBoard::Jira)?
        };
        match choices {
            Ok(choices) => return Ok(choose(talk, &choices)?),
            Err(why) => talk.say(&why)?,
        }
    }
}

/// The boards of a project, or why another one is needed.
async fn find(
    client: &Client,
    project: &str,
) -> Result<Result<Vec<BoardChoice>, String>, PortError> {
    if !rights(client, project).await?.can_see {
        return Ok(Err(format!(
            "You can't see the project {project}. Check its key, or ask a Jira \
             administrator for access."
        )));
    }
    let found = boards(client, project).await?;
    if found.is_empty() {
        return Ok(Err(format!(
            "{project} has no board that you can see. Create one in Jira, or type \
             another project."
        )));
    }
    Ok(Ok(found))
}

fn choose(talk: &mut Talk, boards: &[BoardChoice]) -> Result<u64, SetupError> {
    if let [board] = boards {
        talk.say(&format!("Using the board \"{}\".", board.name))?;
        return Ok(board.id);
    }
    for (at, board) in boards.iter().enumerate() {
        let note = if board.has_sprints {
            ""
        } else {
            " (without sprints)"
        };
        talk.say(&format!("{}. {}{note}", at + 1, board.name))?;
    }
    loop {
        let answer = talk.ask("Number of your board")?;
        let number = answer.parse::<usize>().ok();
        let board = number.and_then(|number| boards.get(number.checked_sub(1)?));
        match board {
            Some(board) => return Ok(board.id),
            None => talk.say(&format!("Type a number from 1 to {}.", boards.len()))?,
        }
    }
}
