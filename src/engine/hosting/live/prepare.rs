//! What happens in the work folder before an agent starts there: the user sees it first, and if
//! it fails, no agent starts.

use std::path::Path;
use std::time::Duration;

use jiff::Timestamp;

use super::Live;
use super::start::ASK_IN_FORM;
use crate::config::{Prepare, RepoConfig};
use crate::domain::work::WorkPlace;
use crate::domain::{AgentAnswer, CopiedFile, Preparing};
use crate::engine::create::on_disk;
use crate::engine::hosting::Host;
use crate::engine::works::{Cut, Prepared, TestRun, seen_now};
use crate::git::looks_private;

/// The user waits for the form.
const PATIENCE: Duration = Duration::from_secs(3);

const ENDING: &str = "The engine is ending, so no agent has started.";

/// Why no agent starts.
pub(super) enum Refused {
    /// The setup didn't work.
    Setup {
        run: Box<TestRun>,
        /// What is new about the folder.
        notes: Vec<String>,
    },
    /// In whole sentences, for the user.
    Else(String),
}

impl Refused {
    /// Only the form has room for what a setup wrote.
    pub fn answer(self, has_form: bool) -> Result<AgentAnswer, String> {
        match self {
            Self::Setup { run, notes } if has_form => Ok(AgentAnswer::NotPrepared {
                run: Box::new(seen_now(*run, Timestamp::now())),
                notes,
            }),
            Self::Setup { notes, .. } => {
                let why = format!("The setup failed, so the agent can't go on. {ASK_IN_FORM}");
                Err(with_notes(why, notes))
            }
            Self::Else(why) => Err(why),
        }
    }
}

fn with_notes(why: String, notes: Vec<String>) -> String {
    let all: Vec<String> = [why].into_iter().chain(notes).collect();
    all.join(" ")
}

impl Live {
    /// Does it, or says why no agent can start. `notes` are about the folder: the next start
    /// finds nothing new about it, so they are said now.
    pub(super) async fn prepare(
        &self,
        host: &Host,
        work: &WorkPlace,
        notes: &[String],
    ) -> Result<(), Refused> {
        let prepared = self.folders.prepare(work, host.ending.clone()).await;
        let mut notes = notes.to_vec();
        let run = match prepared {
            Ok(Cut::Done(Prepared::Nothing | Prepared::Already | Prepared::Now(_))) => {
                return Ok(());
            }
            Ok(Cut::Done(Prepared::Failed { run, left })) => {
                notes.extend(left.map(|why| format!("{why}.")));
                Ok(run)
            }
            Ok(Cut::Stopped) => Err(ENDING.to_string()),
            Err(failure) => Err(format!("{}.", failure.why)),
        };
        // No agent will be looked after there, but the command can have left something that the
        // user's Git has to be kept away from.
        match self.folders.look(work).await {
            Ok(look) => notes.extend(look.remarks),
            Err(failure) => {
                let unread = format!("{}.", failure.why);
                // Both can have the same reason.
                if run.as_ref().err() != Some(&unread) {
                    notes.push(unread);
                }
            }
        }
        Err(match run {
            Ok(run) => Refused::Setup {
                run: Box::new(run),
                notes,
            },
            Err(why) => Refused::Else(with_notes(why, notes)),
        })
    }
}

/// As the user sees it before the start.
pub(super) async fn preparing(live: &Live, repo: &RepoConfig) -> Preparing {
    let Prepare {
        setup,
        minutes,
        files,
    } = repo.prepare.clone();
    let secrets = may_be_secret(live, &repo.path, &files).await;
    let files = files.into_iter().zip(secrets);
    Preparing {
        setup,
        minutes,
        files: files
            .map(|(path, may_be_secret)| CopiedFile {
                path,
                may_be_secret,
            })
            .collect(),
    }
}

/// The same as the settings have it.
pub(super) fn as_in_settings(agreed: Preparing) -> Prepare {
    Prepare {
        setup: agreed.setup,
        minutes: agreed.minutes,
        files: agreed.files.into_iter().map(|file| file.path).collect(),
    }
}

/// One for each file. If nobody can look in time, all of them may be.
async fn may_be_secret(live: &Live, root: &Path, files: &[String]) -> Vec<bool> {
    let unknown = vec![true; files.len()];
    if files.is_empty() {
        return unknown;
    }
    let (calls, root, files) = (live.files.clone(), root.to_path_buf(), files.to_vec());
    let look = move || {
        let looks = files
            .iter()
            .map(|file| looks_private(&root, Path::new(file)));
        looks.collect()
    };
    let looked = on_disk(move || calls.within(PATIENCE, look)).await;
    looked.ok().and_then(Result::ok).unwrap_or(unknown)
}
