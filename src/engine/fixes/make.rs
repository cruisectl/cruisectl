//! One run of an agent for a fix, from an empty place to its commit. Nothing here keeps the
//! result or asks the user.

use std::fmt;
use std::sync::Arc;

use async_trait::async_trait;
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::FixFolders;
use crate::agent::{AgentEnd, Rights, StepJob, StepLimits, StepRunner, Tell};
use crate::ai::Choice;
use crate::clean::clean;
use crate::domain::numbers::Model;
use crate::domain::replies::{AskedThread, ReplyGap};
use crate::domain::work::{
    Conversation, PriceBefore, RunNotes, Spent, StepEnd, Tree, WorkPlace, Yield,
};
use crate::domain::{Person, Sha, Talk, ThreadId};
use crate::engine::text::REPORT;
use crate::engine::works::{
    Cut, Failure, FolderHands, Guide, LoopCommit, Prepared, TestRun, Tested, run_notes,
    why_not_set_up,
};
use crate::replies::{BadFix, FixOrder, FixSaid, NoQuestion, ToAnswer, ToFix, fix_order, read_fix};

const OTHER_FILES: &str = "Somebody has changed the files of this fix since the agent made it, so \
     the tests would say nothing about it. Drop the fix, then ask for a new one";

/// What the settings of the user allow for a fix.
#[async_trait]
pub trait FixRules: Send + Sync {
    /// As they are now. The error says why no agent may start.
    async fn now(&self) -> Result<FixMeans, Failure>;
}

pub struct FixMeans {
    pub choice: Choice,
    pub limits: StepLimits,
    /// The command that tests the repo, for the agent to know.
    pub test: Option<String>,
}

/// The comment that the code should change for, read right before. It holds confidential text,
/// so it has no `Debug`.
#[derive(Clone)]
pub struct Comment {
    /// The title and the text of the pull request, and who opened it.
    pub title: String,
    pub text: String,
    pub author: Person,
    /// See [`ToAnswer::talk`].
    pub talk: Talk,
    pub thread: ThreadId,
    /// See [`ToFix::change`].
    pub change: String,
}

pub struct ToMake<'a> {
    /// With the branch of the pull request, and an ID that no fix has had: without a fix, all in
    /// the place of this ID is deleted.
    pub place: &'a WorkPlace,
    /// The commit that the comment and its lines were read at.
    pub head: &'a Sha,
    pub comment: Arc<Comment>,
    /// Of the commit.
    pub message: &'a str,
    /// Files that may hold secrets, and that the user lets the agent read.
    pub known_secrets: &'a [String],
}

/// What came of it. Only a fix leaves something in its place.
pub struct Made {
    pub how: How,
    /// What the agent has used up and said, also if there is no fix. `None` if none has run.
    pub ran: Option<Ran>,
    /// What the user should know about the setup, in whole sentences.
    pub to_know: Vec<String>,
}

pub struct Ran {
    pub model: Model,
    pub spent: Spent,
    pub notes: RunNotes,
}

#[derive(PartialEq, Eq)]
pub enum How {
    Fix(Box<Fix>),
    /// The agent says why there is none, for the user.
    Cannot(String),
    /// No file is different from the pull request, or from what the setup has made of it.
    Unchanged,
    None(NoFix),
}

#[derive(PartialEq, Eq)]
pub struct Fix {
    /// The newest one of the fix. It can stand on commits that the agent has made itself.
    pub commit: Sha,
    /// The files of the commit.
    pub tree: Tree,
    /// The fix is only for the thread as it is here.
    pub asked: AskedThread,
    /// What the agent didn't get. The user has to see it beside the fix.
    pub gaps: Vec<ReplyGap>,
}

#[derive(PartialEq, Eq)]
pub enum NoFix {
    /// These files may hold secrets, and the agent could read them. So the user has to say yes
    /// first, see [`ToMake::known_secrets`].
    Secrets { why: String, files: Vec<String> },
    /// The setup of the repo has failed, so no agent has started.
    Setup { why: String, run: Box<TestRun> },
    /// The thread is another one by now.
    Thread(NoQuestion),
    /// Never `Done`.
    Ended(StepEnd),
}

/// Without the words of the agent.
impl fmt::Debug for How {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Fix(_) => "Fix",
            Self::Cannot(_) => "Cannot",
            Self::Unchanged => "Unchanged",
            Self::None(_) => "None",
        })
    }
}

/// Without what the setup wrote, or the names of files.
impl fmt::Debug for NoFix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Secrets { .. } => f.write_str("Secrets"),
            Self::Setup { .. } => f.write_str("Setup"),
            Self::Thread(why) => f.debug_tuple("Thread").field(why).finish(),
            Self::Ended(end) => f.debug_tuple("Ended").field(end).finish(),
        }
    }
}

impl From<StepEnd> for NoFix {
    fn from(end: StepEnd) -> Self {
        Self::Ended(end)
    }
}

/// The reason can have words of Git or a repo in it, and the user sees it.
impl From<Failure> for NoFix {
    fn from(Failure { why, again }: Failure) -> Self {
        let why = clean(&why);
        Self::Ended(StepEnd::Failed { why, again })
    }
}

/// Starts agents for fixes. An agent gets nothing of it but its place.
pub struct FixMaker {
    pub runner: Arc<dyn StepRunner>,
    pub folders: Arc<dyn FixFolders>,
    pub rules: Arc<dyn FixRules>,
}

impl FixMaker {
    /// The user has to have picked the comment: in a public repo, everybody can write one.
    /// `tell` hears what the agent does while it runs.
    pub async fn make(
        &self,
        wanted: &ToMake<'_>,
        stop: &CancellationToken,
        tell: Tell<'_>,
    ) -> Made {
        let mut ran = None;
        let mut to_know = Vec::new();
        let how = self
            .steps(wanted, (stop, tell), &mut ran, &mut to_know)
            .await;
        let how = how.unwrap_or_else(|why| {
            How::None(match why {
                // What was stopped has not failed.
                NoFix::Ended(StepEnd::Failed { .. }) if stop.is_cancelled() => {
                    StepEnd::Stopped.into()
                }
                why => why,
            })
        });
        if !matches!(how, How::Fix(_)) && self.folders.drop_fix(&wanted.place.id).await.is_err() {
            // The next start of the engine tries it again.
            tracing::warn!("could not delete the folder of a fix that came to nothing");
        }
        Made { how, ran, to_know }
    }

    async fn steps(
        &self,
        wanted: &ToMake<'_>,
        (stop, tell): (&CancellationToken, Tell<'_>),
        ran: &mut Option<Ran>,
        to_know: &mut Vec<String>,
    ) -> Result<How, NoFix> {
        let place = wanted.place;
        not_stopped(stop)?;
        self.folders.begin_fix(place, wanted.head).await?;
        let folders = self.folders.of_fix(&place.id);
        set_up(&*folders, wanted, stop, to_know).await?;
        let before = folders.tree(place).await?;
        let guide = folders.guide(place).await?;
        // The setup can take minutes, and the user may change something meanwhile.
        let means = self.rules.now().await?;
        let order = order_for(&wanted.comment, guide, means.test.clone()).await?;
        not_stopped(stop)?;
        let FixOrder { asked, gaps, .. } = &order;
        let (asked, gaps) = (asked.clone(), gaps.clone());
        let end = self
            .run(&*folders, place, (means, order), (stop, tell), ran)
            .await?;
        let said = match &end.end {
            StepEnd::Done(Yield::Nothing) => end.answer.as_ref().map(read_fix),
            other => return Err(other.clone().into()),
        };
        if let FixSaid::Cannot(why) = said.unwrap_or(Err(BadFix)).map_err(bad)? {
            return Ok(How::Cannot(why));
        }
        let tree = folders.tree_of_agent(place).await?;
        if tree == before {
            return Ok(How::Unchanged);
        }
        let Some(commit) = commit(&*folders, wanted, &tree).await? else {
            return Ok(How::Unchanged);
        };
        Ok(How::Fix(Box::new(Fix {
            commit,
            tree,
            asked,
            gaps,
        })))
    }

    async fn run(
        &self,
        folders: &dyn FolderHands,
        place: &WorkPlace,
        (means, order): (FixMeans, FixOrder),
        (stop, tell): (&CancellationToken, Tell<'_>),
        ran: &mut Option<Ran>,
    ) -> Result<AgentEnd, NoFix> {
        let model = means.choice.model.clone();
        let job = StepJob {
            choice: means.choice,
            conversation: Conversation {
                id: Uuid::new_v4(),
                is_started: false,
            },
            rights: Rights::Write,
            instructions: order.instructions,
            data: order.data,
            shape: Some(order.shape),
            limits: means.limits,
        };
        let agent_place = folders.agent_place(place).await?;
        let stop = stop.clone();
        let run = self.runner.run(&place.id, &agent_place, job, stop, tell);
        let end = run.await;
        folders.leave_place(&agent_place).await;
        *ran = Some(Ran {
            model: model.map_or(Model::ByProgram, Model::Named),
            spent: end.spent_since(PriceBefore::New),
            notes: run_notes(place.id.0, &end),
        });
        Ok(end)
    }

    /// Runs the tests of the repo on a fix with these files. It is there already, so neither a
    /// stop nor a crash takes it away, and nobody pays twice.
    pub async fn test(
        &self,
        fix: &WorkPlace,
        files: &Tree,
        stop: CancellationToken,
    ) -> Result<Cut<Tested>, Failure> {
        let tested = self.folders.of_fix(&fix.id).test(fix, stop).await?;
        match tested {
            Cut::Done(tested) if tested.tree != *files => Err(Failure {
                why: OTHER_FILES.into(),
                again: false,
            }),
            tested => Ok(tested),
        }
    }
}

fn not_stopped(stop: &CancellationToken) -> Result<(), NoFix> {
    if stop.is_cancelled() {
        return Err(StepEnd::Stopped.into());
    }
    Ok(())
}

fn bad(why: BadFix) -> NoFix {
    let why = why.to_string().trim_end_matches('.').into();
    StepEnd::Failed { why, again: true }.into()
}

async fn set_up(
    folders: &dyn FolderHands,
    wanted: &ToMake<'_>,
    stop: &CancellationToken,
    to_know: &mut Vec<String>,
) -> Result<(), NoFix> {
    let known = wanted.known_secrets;
    let ready = folders.prepare(wanted.place, known, stop.clone()).await?;
    to_know.extend(ready.lost.into_iter().chain(ready.notes));
    match ready.how {
        Ok(Cut::Done(Prepared::Failed { run, left })) => Err(NoFix::Setup {
            why: why_not_set_up(&run, left, None),
            run: Box::new(run),
        }),
        Ok(Cut::Done(_)) => Ok(()),
        Ok(Cut::Stopped) => Err(StepEnd::Stopped.into()),
        Err(failure) if !ready.new_secrets.is_empty() => Err(NoFix::Secrets {
            why: clean(&failure.why),
            files: ready.new_secrets,
        }),
        Err(failure) => Err(failure.into()),
    }
}

async fn order_for(
    comment: &Arc<Comment>,
    guide: Guide,
    test: Option<String>,
) -> Result<FixOrder, NoFix> {
    let comment = comment.clone();
    let order = spawn_blocking(move || {
        let about = ToAnswer {
            title: &comment.title,
            text: &comment.text,
            author: &comment.author,
            talk: &comment.talk,
        };
        let fix = ToFix {
            thread: &comment.thread,
            change: &comment.change,
            guide: &guide.files,
            test_command: test.as_deref(),
            missing: &guide.left_out,
        };
        fix_order(&about, &fix)
    });
    let order = order.await.map_err(|_| Failure {
        why: REPORT.trim_end_matches('.').into(),
        again: false,
    })?;
    order.map_err(NoFix::Thread)
}

/// `None` if these are the files of the pull request, such as after the agent has only deleted
/// what the setup had made.
async fn commit(
    folders: &dyn FolderHands,
    wanted: &ToMake<'_>,
    files: &Tree,
) -> Result<Option<Sha>, NoFix> {
    let ToMake {
        place,
        head,
        message,
        ..
    } = *wanted;
    match folders.commit(place, head, files, message, &[]).await? {
        LoopCommit::Made(commit) => Ok(commit),
        LoopCommit::MadeWithout { .. } | LoopCommit::Lacks { .. } => Err(Failure {
            why: "Git is in the middle of a merge in the folder of this fix".into(),
            again: false,
        }
        .into()),
    }
}
