//! Finds the board of the user.

use tokio::runtime::Runtime;

use super::Context;
use crate::config::setup::{AboutQuestion, SetupError, Talk, Wait, wait_for};
use crate::jira::{BoardChoice, Client, boards, rights};
use crate::ports::PortError;

/// Jira itself allows ten characters at first, and no token is as short as this.
const LONGEST_KEPT: usize = 16;

/// The names are for the user.
pub(super) struct PickedBoard {
    pub id: u64,
    pub project: String,
    pub name: String,
}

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
) -> Result<PickedBoard, NoBoard> {
    context.talk(|talk| pick(talk, runtime, client))
}

fn could_be_a_key(project: &str) -> bool {
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    project.chars().all(is_part)
}

fn pick(talk: &mut dyn Talk, runtime: &Runtime, client: &Client) -> Result<PickedBoard, NoBoard> {
    let mut typed = String::new();
    loop {
        let question = "Key of your Jira project, such as PAY";
        talk.explain(AboutQuestion {
            meaning: "It stands before the number of each story, such as PAY-142.".into(),
            typed: typed.clone(),
            ..AboutQuestion::default()
        });
        let project = talk.ask(question, None)?.to_uppercase();
        let choices = if project.is_empty() {
            Err("Please type a project.".to_string())
        } else if !could_be_a_key(&project) {
            // It could be the token, pasted once more.
            Err("Please type the key of a project, such as PAY.".to_string())
        } else {
            let found = wait_for(talk, runtime, Wait::JiraBoards, find(client, &project))?;
            found.map_err(NoBoard::Jira)?
        };
        match choices {
            Ok(choices) => {
                let board = choose(talk, &choices)?;
                return Ok(PickedBoard {
                    id: board.id,
                    name: board.name.clone(),
                    project,
                });
            }
            Err(why) => talk.say(&why)?,
        }
        // A longer one could be a token too.
        typed = if could_be_a_key(&project) && project.len() <= LONGEST_KEPT {
            project
        } else {
            String::new()
        };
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

fn choose<'a>(
    talk: &mut dyn Talk,
    boards: &'a [BoardChoice],
) -> Result<&'a BoardChoice, SetupError> {
    if let [board] = boards {
        talk.say(&format!("Using the board \"{}\".", board.name))?;
        return Ok(board);
    }
    let options: Vec<_> = boards.iter().map(shown).collect();
    talk.explain(AboutQuestion::meaning(
        "cruisectl shows the stories of this one.",
    ));
    let at = talk.choose("your board", &options)?;
    boards.get(at).ok_or(SetupError::Cancelled)
}

fn shown(board: &BoardChoice) -> String {
    let note = if board.has_sprints {
        ""
    } else {
        " (without sprints)"
    };
    format!("{}{note}", board.name)
}
