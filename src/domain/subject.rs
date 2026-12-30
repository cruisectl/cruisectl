//! What is only read while somebody looks at it, since it can be long. It is never
//! part of a snapshot and never saved.
//!
//! All texts are safe to show, unless a field says otherwise.

use serde::{Deserialize, Serialize};

use super::folder_changes::{FolderChanges, FolderOwner};
use super::half_merge::{MergeAt, MergeFolder};
use super::noticed::NoticedPage;
use super::numbers::{Filter, NumbersPage};
use super::proof::{CriterionId, ProofFile, ProofPage};
use super::put_aside::{AsideId, AsideList, OnlyAside};
use super::repo_check::RepoPage;
use super::report::{Report, ReportOf};
use super::rule::RulesPage;
use super::slides::DemoMaterial;
use super::work::{WorkId, WorkPage};
use super::{Input, KnownHints, KnownReplies, KnownSplit, PrId, Sha, StoryKey, ToReview, ToTeam};

mod changes;
mod deployments;
mod failure;
mod plan;
mod since;
mod skipped;
mod suggestion;
mod talk;

pub use changes::{ChangeBody, ChangeKind, Changes, FileChange};
pub use deployments::{Deployment, Deployments, NewCommit, NewThere, Shipped, Unsure};
pub use failure::{
    FailedIn, FailedJob, FailedStep, FailedTest, FailedTests, Failure, Log, NoJobs, NoLog,
};
pub use plan::{MergeMethod, MergePlan, MergeWay, NewPr};
pub use since::Since;
pub use skipped::Skipped;
pub use suggestion::{is_fence, suggestions};
pub use talk::{Remark, SeenRemark, Talk, Thread, ThreadId, ThreadKind, ThreadRights};

/// What somebody looks at.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Subject {
    Changes(PrId),
    /// Only what came after a commit, up to another one.
    Since {
        pr: PrId,
        from: Sha,
        to: Sha,
    },
    Talk(PrId),
    MergePlan(PrId),
    NewPr {
        repo: String,
        branch: String,
    },
    Failure {
        repo: String,
        run: u64,
        attempt: u32,
    },
    Log {
        repo: String,
        run: u64,
        job: u64,
        /// Only this step, by its number. `None` is the whole job.
        step: Option<u32>,
    },
    Workflows {
        repo: String,
    },
    Inputs {
        repo: String,
        workflow: u64,
        branch: String,
    },
    Deployments {
        repo: String,
        run: u64,
    },
    /// This isn't on GitHub: the engine itself has it.
    Work(WorkId),
    /// What shows that each criterion of its story is met. The engine has this too.
    Proofs(WorkId),
    /// The file with one of these proofs.
    Proof(WorkId, CriterionId),
    /// What an AI said last about a pull request. The engine has this too.
    Hints(PrId),
    /// What an AI prepared for its comments. The engine has this too.
    Replies(PrId),
    /// How an AI would split it. The engine has this too.
    Split(PrId),
    /// What an AI suggested last as rules for this repo. The engine has this too.
    Rules(String),
    /// Where the story goes once a pull request of this repo is with the team. The engine
    /// asks Jira.
    ToReview {
        story: StoryKey,
        repo: String,
    },
    /// What the user and their agents did. The engine puts it together.
    Report(ReportOf),
    /// What agents noticed outside of their stories, and the user hasn't put away. The engine
    /// has this.
    Noticed,
    /// How well agents get on by themselves. The engine has this too.
    Numbers(Filter),
    /// What slides about these days can show. The engine asks Jira and GitHub.
    Slides(ReportOf),
    /// What the user has to know before this draft goes to the team. GitHub knows whom it
    /// asks for a review by itself, and the engine what an agent has left.
    ToTeam(PrId),
    /// What cruisectl has put aside. The engine finds it on the disk.
    PutAside,
    /// What would be gone with one of these. It takes Git a while.
    OnlyAside(AsideId),
    /// The merge of the main branch that waits in a work folder, and what was kept there. The
    /// engine looks into the folder.
    HalfMerge(MergeAt),
    /// What the work folder of a story has changed, before there is a pull request. The engine
    /// looks into it.
    FolderChanges(FolderOwner),
    /// What this repo of the settings lacks before agents work in it. The engine collects it.
    Repo(String),
    /// The names of all repos of the settings. The engine reads them.
    Repos,
}

/// The answer to the [`Subject`] of the same name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Content {
    Changes(Changes),
    Since(Since),
    Talk(Talk),
    MergePlan(MergePlan),
    NewPr(NewPr),
    Failure(Failure),
    Log(Log),
    Workflows(Workflows),
    Inputs(Inputs),
    Deployments(Deployments),
    Work(Box<WorkPage>),
    Proofs(ProofPage),
    Proof(ProofFile),
    /// `None` if nobody has asked one.
    Hints(Option<Box<KnownHints>>),
    /// The same.
    Replies(Option<Box<KnownReplies>>),
    /// The same.
    Split(Option<Box<KnownSplit>>),
    Rules(Box<RulesPage>),
    ToReview(ToReview),
    Report(Box<Report>),
    Noticed(Box<NoticedPage>),
    Numbers(Box<NumbersPage>),
    Slides(Box<DemoMaterial>),
    ToTeam(Box<ToTeam>),
    PutAside(AsideList),
    OnlyAside(Box<OnlyAside>),
    /// `None` if there is no such work folder.
    HalfMerge(Option<Box<MergeFolder>>),
    /// The same.
    FolderChanges(Option<Box<FolderChanges>>),
    Repo(Box<RepoPage>),
    /// As the settings have them, each one once, and in their order.
    Repos(Vec<String>),
}

/// The workflows that can be started by hand, as far as that is known.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workflows {
    pub workflows: Vec<Workflow>,
    /// Whether there are more than we read.
    pub is_cut: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workflow {
    pub id: u64,
    pub name: String,
    /// Such as `.github/workflows/ci.yml`.
    pub path: String,
}

/// What a workflow asks for at its start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inputs {
    /// `None` if it can't be started by hand from this branch.
    pub inputs: Option<Vec<Input>>,
}
