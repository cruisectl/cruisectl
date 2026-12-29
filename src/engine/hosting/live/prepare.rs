//! What happens in the work folder before an agent starts there: the user sees it first, and if
//! it fails, no agent starts.

use std::path::Path;

use jiff::Timestamp;

use super::Live;
use super::start::ASK_IN_FORM;
use crate::config::{Prepare, RepoConfig};
use crate::domain::work::WorkPlace;
use crate::domain::{AgentAnswer, CopiedFile, Preparing};
use crate::engine::create::on_disk;
use crate::engine::hosting::Host;
use crate::engine::hosting::folders::{AgreedSetup, NotReady};
use crate::engine::works::{Cut, Prepared, Readied, TestRun, seen_now};
use crate::git::{Harmless, looks_private};

const ENDING: &str = "The engine is ending, so no agent has started.";

const LOOK_AGAIN: &str = "Look at the story again first.";

/// Why no agent starts.
pub(super) enum Refused {
    /// The setup didn't work.
    Setup {
        run: Box<TestRun>,
        /// Which changes are gone since a setup ran.
        lost: Option<String>,
        /// What is new about the folder.
        notes: Vec<String>,
    },
    /// In whole sentences, for the user.
    Else(String),
}

impl Refused {
    /// Says this too, if there is something.
    pub fn with(self, more: Option<String>) -> Self {
        match self {
            Self::Setup { run, lost, notes } => Self::Setup {
                run,
                lost,
                notes: notes.into_iter().chain(more).collect(),
            },
            Self::Else(why) => Self::Else(in_one(None, why, more.into_iter().collect())),
        }
    }

    /// Only the form has room for what a setup wrote.
    pub fn answer(self, has_form: bool) -> Result<AgentAnswer, String> {
        match self {
            Self::Setup { run, lost, notes } if has_form => Ok(AgentAnswer::NotPrepared {
                run: Box::new(seen_now(*run, Timestamp::now())),
                lost,
                notes,
            }),
            Self::Setup { lost, notes, .. } => {
                let why = format!("The setup failed, so the agent can't go on. {ASK_IN_FORM}");
                Err(in_one(lost, why, notes))
            }
            Self::Else(why) => Err(why),
        }
    }
}

/// What the user must not miss comes first.
pub(super) fn in_one(lost: Option<String>, why: String, notes: Vec<String>) -> String {
    let all: Vec<String> = lost.into_iter().chain([why]).chain(notes).collect();
    all.join(" ")
}

impl Live {
    /// Does it, or says why no agent can start. `notes` are about the folder: the next start
    /// finds nothing new about them, so they are said now. Returns all that the user should
    /// know, and whether changes are gone. `changed` is for other settings than agreed.
    pub(super) async fn prepare(
        &self,
        host: &Host,
        work: &WorkPlace,
        agreed: &AgreedSetup,
        mut notes: Vec<String>,
        changed: &str,
    ) -> Result<(Vec<String>, bool), Refused> {
        let stop = host.ending.clone();
        let Readied {
            how,
            lost,
            notes: more,
            ..
        } = match self.folders.prepare(work, agreed, stop).await {
            Ok(readied) => readied,
            // Nothing ran there.
            Err(not) => {
                let why = match not {
                    NotReady::Failed(failure) => format!("{}.", failure.why),
                    NotReady::OtherSettings => changed.into(),
                    NotReady::MayBeSecret(names) => {
                        let (what, next) = match agreed.harmless {
                            Harmless::Named(_) | Harmless::AllBut(_) => {
                                ("No agent has started", LOOK_AGAIN)
                            }
                            Harmless::AsCopied => ("The agent can't go on", ASK_IN_FORM),
                        };
                        format!("{what}, because this may hold secrets by now: {names}. {next}")
                    }
                };
                return Err(Refused::Else(in_one(None, why, notes)));
            }
        };
        notes.extend(more);
        let run = match how {
            Ok(Cut::Done(Prepared::Nothing | Prepared::Already | Prepared::Now(_))) => {
                let has_lost = lost.is_some();
                return Ok((lost.into_iter().chain(notes).collect(), has_lost));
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
                lost,
                notes,
            },
            Err(why) => Refused::Else(in_one(lost, why, notes)),
        })
    }
}

/// As the user sees it before the start. Without `live`, nobody can look into the files.
pub(in crate::engine::hosting) async fn preparing(
    live: Option<&Live>,
    repo: &RepoConfig,
) -> Preparing {
    let Prepare {
        setup,
        minutes,
        files,
    } = repo.prepare.clone();
    let secrets = match live {
        Some(live) => may_be_secret(live, &repo.path, &files).await,
        None => vec![true; files.len()],
    };
    let files = files.into_iter().zip(secrets);
    Preparing {
        setup,
        minutes,
        tries_app: repo.app.is_some(),
        files: files
            .map(|(path, may_be_secret)| CopiedFile {
                path,
                may_be_secret,
            })
            .collect(),
    }
}

pub(super) fn agreed(seen: Preparing) -> AgreedSetup {
    let harmless = seen.files.iter().filter(|file| !file.may_be_secret);
    AgreedSetup {
        harmless: Harmless::Named(harmless.map(|file| file.path.clone()).collect()),
        prepare: Prepare {
            setup: seen.setup,
            minutes: seen.minutes,
            files: seen.files.into_iter().map(|file| file.path).collect(),
        },
    }
}

/// One for each file. If nobody can look in time, all of them may be.
async fn may_be_secret(live: &Live, root: &Path, files: &[String]) -> Vec<bool> {
    let unknown = vec![true; files.len()];
    if files.is_empty() {
        return unknown;
    }
    let (calls, root, files) = (live.files.clone(), root.to_path_buf(), files.to_vec());
    let (patience, look) = (live.patience, move || {
        let looks = files
            .iter()
            .map(|file| looks_private(&root, Path::new(file)));
        looks.collect()
    });
    let looked = on_disk(move || calls.within(patience, look)).await;
    looked.ok().and_then(Result::ok).unwrap_or(unknown)
}
