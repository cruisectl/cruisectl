//! Finds the board of the user.

use tokio::runtime::Runtime;

use super::Context;
use crate::config::setup::{SetupError, Talk, Wait, wait_for};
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
    context.talk(|talk| pick(talk, runtime, client))
}

fn pick(talk: &mut dyn Talk, runtime: &Runtime, client: &Client) -> Result<u64, NoBoard> {
    loop {
        let question = "Key of your Jira project, such as PAY";
        let project = talk.ask(question, None)?.to_uppercase();
        let choices = if project.is_empty() {
            Err("Please type a project.".to_string())
        } else {
            let found = wait_for(talk, runtime, Wait::JiraBoards, find(client, &project))?;
            found.map_err(NoBoard::Jira)?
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

fn choose(talk: &mut dyn Talk, boards: &[BoardChoice]) -> Result<u64, SetupError> {
    if let [board] = boards {
        talk.say(&format!("Using the board \"{}\".", board.name))?;
        return Ok(board.id);
    }
    let options: Vec<_> = boards.iter().map(shown).collect();
    let at = talk.choose("your board", &options)?;
    boards
        .get(at)
        .map(|board| board.id)
        .ok_or(SetupError::Cancelled)
}

fn shown(board: &BoardChoice) -> String {
    let note = if board.has_sprints {
        ""
    } else {
        " (without sprints)"
    };
    format!("{}{note}", board.name)
}
