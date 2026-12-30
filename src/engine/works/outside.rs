//! What the engine of the works needs from outside, so that tests can make it up.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use jiff::Timestamp;
use tokio_util::sync::CancellationToken;

use super::agreed::AboutChecks;
use super::app_place::{AppPlace, ChangedFiles, FileStamps, TrialRequest};
use super::evidence::Pictures;
use super::readiness::Judge;
use super::{fix, review, try_app};
use crate::agent::{
    AgentEnd, AgentPlace, LoginValues, OR_DROP_IT, StepJob, StepRunner, TestEnd, TestStop,
};
use crate::domain::agreed;
use crate::domain::found_places::FoundPlace;
use crate::domain::noticed::{Claims, StepNoticed};
use crate::domain::numbers::{Corrected, WorkRecord};
use crate::domain::pr_text::Places;
use crate::domain::proof::{CriterionId, HeadTests, Proposal};
use crate::domain::tidy_up::TidyChange;
use crate::domain::weakened::{Agreed, FilePair, Text, WeakChange};
use crate::domain::work::{
    AgreedLoss, Answer, Facts, GivenBack, LeftOut, LoopLimits, LoopRules, LostFile, LostInMerge,
    Merged, Open, Step, StepRecord, Tree, WeakId, WorkId, WorkPlace,
};
use crate::domain::{LogEntry, OwnAnswer, PrId, ReadyRecord, RemarkId, Sha, StoryKey, Talk};
use crate::ports::{GitHub, LoopDeed, LoopHands};
use crate::store::{
    Loaded, LostWork, Note, NoteKind, SavedReady, SavedWork, StepLine, StoreError, ToldStory,
};

/// All that acts for the works. An agent gets none of it: only its own folder,
/// through the runner.
#[derive(Clone)]
pub struct Outside {
    pub runner: Arc<dyn StepRunner>,
    pub folders: Arc<dyn FolderHands>,
    pub github: Arc<dyn GitHub>,
    pub hands: Arc<dyn LoopHands>,
    pub clock: Arc<dyn Clock>,
    pub script: Arc<dyn Script>,
    pub book: Arc<dyn Book>,
    pub pictures: Arc<Pictures>,
}

pub trait Clock: Send + Sync {
    fn now(&self) -> Timestamp;
}

/// The clock of this computer.
pub struct RealClock;

impl Clock for RealClock {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }
}

/// Why a step didn't do what it should.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// Fits into the question to the user, without a full stop.
    pub why: String,
    /// Whether another try may help.
    pub again: bool,
}

/// The end of a text about something that the user can also leave as it is.
pub const OR_DROP: &str = ", or drop this work";

impl Failure {
    /// The same for somebody who has no work that could be dropped.
    #[must_use]
    pub fn without_work(mut self) -> Self {
        let ends = [OR_DROP, OR_DROP_IT];
        if let Some(why) = ends.iter().find_map(|end| self.why.strip_suffix(end)) {
            self.why = why.into();
        }
        self
    }
}

/// What became of the files that a step wanted to commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoopCommit {
    /// `None` if there is nothing new.
    Made(Option<Sha>),
    /// The merge is committed without this, because the user has agreed to that.
    MadeWithout { commit: Sha, left_out: Vec<LeftOut> },
    /// Nothing was committed: the merge that waits lacks something of the main branch in these
    /// files. See [`Folders::lost`].
    Lacks { files: Vec<LostFile>, main: Sha },
}

/// How a step ended that a stop can cut short.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cut<T> {
    Done(T),
    /// Nothing of it runs any more. What it had done by then is unknown.
    Stopped,
}

impl<T> Cut<T> {
    pub fn map<U>(self, change: impl FnOnce(T) -> U) -> Cut<U> {
        match self {
            Self::Done(done) => Cut::Done(change(done)),
            Self::Stopped => Cut::Stopped,
        }
    }
}

/// The folder of a work as it was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    pub base: Sha,
    /// The files of that commit.
    pub tree: Tree,
}

/// The folder for a part of a finished change as it was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartStart {
    pub start: Start,
    /// Files that the main branch has changed too, in a way that somebody has to sort out.
    pub conflicts: Vec<String>,
    /// Files of the part that every commit of ours would leave out without a word, such as
    /// ignored ones.
    pub missing: Vec<String>,
    /// Files that would make a commit of ours fail as they are now, apart from the marks in
    /// `conflicts`: they belong to a filter such as Git LFS, or the user has to look at them
    /// first.
    pub held_up: Vec<String>,
}

/// The newest commit of a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Newest {
    pub commit: Sha,
    pub parents: Vec<Sha>,
    pub tree: Tree,
    /// The files that a merge of the main branch has written, as long as it isn't over. Its
    /// commit can be there already, but nothing can be pushed until then.
    pub open_merge: Option<Tree>,
}

/// What our tests said, and about which files.
#[derive(Clone, PartialEq, Eq)]
pub struct Tested {
    /// The files that they ran on: those that a commit would have, and nothing else.
    pub tree: Tree,
    /// `None` if the settings name no command, so nobody has tested anything.
    pub run: Option<TestRun>,
}

/// One run of the command of the settings, which came to its end or took too long.
#[derive(Clone, PartialEq, Eq)]
pub struct TestRun {
    pub command: String,
    /// It was the setup. If that fails, the tests don't run.
    pub is_setup: bool,
    pub end: TestEnd,
}

impl TestRun {
    pub fn has_passed(&self) -> bool {
        self.end.how == TestStop::Ended && self.end.code == Some(0)
    }
}

/// What came of the setup of a work folder.
#[derive(Clone, PartialEq, Eq)]
pub enum Prepared {
    /// The settings name no command.
    Nothing,
    /// It has worked there before, with the same command and the same files.
    Already,
    Now(TestRun),
    /// The command failed or took too long. It runs again the next time.
    Failed {
        run: TestRun,
        /// What else is wrong in the folder since then. Without a full stop.
        left: Option<String>,
    },
}

/// A work folder that has its files, and after the setup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Readied {
    pub how: Result<Cut<Prepared>, Failure>,
    /// Changes of an agent or of the user that are gone since a setup ran, maybe since an
    /// earlier one. In whole sentences, for the user. It comes again each time until somebody
    /// says that they know it.
    pub lost: Option<String>,
    /// About the copied files, in the same way.
    pub notes: Vec<String>,
    /// Files that may hold secrets, which the user has to hear first. `how` asks them, and
    /// nothing was copied.
    pub new_secrets: Vec<String>,
}

/// Without what the command wrote.
impl fmt::Debug for Prepared {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Nothing => "Nothing",
            Self::Already => "Already",
            Self::Now(_) => "Now",
            Self::Failed { .. } => "Failed",
        })
    }
}

impl Tested {
    /// Also `true` if there is no command.
    pub fn is_fine(&self) -> bool {
        self.run.as_ref().is_none_or(TestRun::has_passed)
    }
}

/// Without what the tests wrote.
impl fmt::Debug for Tested {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let how = self.run.as_ref().map(|run| (run.end.how, run.end.code));
        f.debug_struct("Tested")
            .field("tree", &self.tree)
            .field("run", &how)
            .finish()
    }
}

/// The rules of a repo for those who work in it, as its main branch has them. An agent
/// can change those in its folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Guide {
    /// The name and the text of each file.
    pub files: Vec<(String, String)>,
    /// What is there but can't be read, each with the reason and without a full stop.
    pub left_out: Vec<String>,
}

/// The text that the main branch has for the description of a new pull request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RepoTemplate {
    None,
    Text(String),
    /// Only a person can choose.
    Several,
    /// It is there but can't be read, or the settings name one that isn't there.
    Unread,
}

/// What a commit has changed since the branch and the main branch have parted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changed {
    /// All files of the commit.
    pub tree: Tree,
    pub files: Vec<FilePair>,
}

/// What can be read in the work folders. No call changes a file, commits or pushes. Some first
/// fetch, or take over the commits that an agent has made in the folder. Unless a call says
/// otherwise, its error means that nobody could look. Every call ends only when nothing of it
/// runs any more.
#[async_trait]
pub trait Folders: Send + Sync {
    /// The folder with this branch, if it is there and whole.
    async fn find(&self, work: &WorkPlace) -> Result<Option<Start>, Failure>;

    /// The folder as it was made for these files of `whole`. `None` if there is none, if it is
    /// for another part, or if somebody has changed something in it.
    async fn find_part(
        &self,
        work: &WorkPlace,
        whole: &Sha,
        files: &[String],
    ) -> Result<Option<PartStart>, Failure>;

    /// Where that folder is, if it is there. It asks no remote.
    async fn path(&self, work: &WorkPlace) -> Result<Option<PathBuf>, Failure>;

    /// Whether surely no program of an earlier step runs there any more.
    async fn is_quiet(&self, work: &WorkPlace) -> Result<bool, Failure>;

    /// The files that are there now.
    async fn tree(&self, work: &WorkPlace) -> Result<Tree, Failure>;

    /// The same after an agent. Fails if its login could be in there, since the next steps
    /// show the files, commit them and send them.
    async fn tree_of_agent(&self, work: &WorkPlace) -> Result<Tree, Failure>;

    /// What nobody else may read of the logins that agents of this work had. After an error
    /// nobody knows it, so nothing of an agent may be sent.
    async fn logins_of(&self, work: &WorkPlace) -> Result<LoginValues, Failure>;

    /// The folder once the user gives it back. Fails, with what to do
    /// about it, as long as no step can go on from there: a program of the user is still open
    /// in it, Git is in the middle of something, `since` isn't part of the branch any more, or
    /// a login of the agents is in there.
    async fn given_back(&self, work: &WorkPlace, since: &Sha) -> Result<GivenBack, Failure>;

    async fn changed(&self, work: &WorkPlace, commit: &Sha) -> Result<Changed, Failure>;

    /// The tests that these proposals name, as the files of the commit have them.
    async fn tests_at(
        &self,
        work: &WorkPlace,
        commit: &Sha,
        proposals: &[Proposal],
    ) -> Result<HeadTests, Failure>;

    /// A file as the commit has it. `None` if it has none with this path.
    async fn text_at(
        &self,
        work: &WorkPlace,
        commit: &Sha,
        path: &str,
    ) -> Result<Option<Text>, Failure>;

    /// The same for several files, in their order, with one look at the commit.
    async fn texts_at(
        &self,
        work: &WorkPlace,
        commit: &Sha,
        paths: &[String],
    ) -> Result<Vec<Option<Text>>, Failure>;

    /// Whether `new`, a commit of the work, comes after `old`. `false` for one that the
    /// repo doesn't have, since our own ones are all there.
    async fn is_before(&self, work: &WorkPlace, old: &Sha, new: &Sha) -> Result<bool, Failure>;

    /// `CLAUDE.md`, `GEMINI.md` and `AGENTS.md` as the main branch had them at the last fetch.
    async fn guide(&self, work: &WorkPlace) -> Result<Guide, Failure>;

    /// The template of the main branch as it was at the last fetch. `wanted` is its path in
    /// the settings.
    async fn template(
        &self,
        work: &WorkPlace,
        wanted: Option<&str>,
    ) -> Result<RepoTemplate, Failure>;

    /// The names of folders of this computer that an agent can have learned here, and that
    /// nobody else should read.
    async fn places(&self, work: &WorkPlace) -> Result<Places, Failure>;

    async fn newest(&self, work: &WorkPlace) -> Result<Newest, Failure>;

    /// What the merge that waits lacks of the main branch, without what is in `agreed`. Nothing
    /// if none waits.
    async fn lost(&self, work: &WorkPlace, agreed: &[AgreedLoss]) -> Result<LostInMerge, Failure>;

    /// The checks that this commit has weakened, also those that the user has accepted. Fails
    /// if the branch has another one by now.
    async fn inspect(&self, work: &WorkPlace, commit: &Sha) -> Result<Vec<WeakChange>, Failure>;

    /// Whether all that the branch has changed up to this commit is only a small tidy-up. Fails
    /// like [`Folders::inspect`].
    async fn judge_tidy_up(&self, work: &WorkPlace, commit: &Sha) -> Result<TidyChange, Failure>;

    /// The commit that the branch has on GitHub, if it is there.
    async fn remote(&self, work: &WorkPlace) -> Result<Option<Sha>, Failure>;
}

/// All that Git and the tests do in the work folders. Whoever only looks can do with
/// [`Folders`]. Every call ends only when nothing of it runs any more.
#[async_trait]
pub trait FolderHands: Folders {
    async fn make(&self, work: &WorkPlace) -> Result<Start, Failure>;

    /// Makes the folder for one of several pull requests that a finished change becomes. It
    /// begins at the newest main branch and has these files of `whole`, which nobody has
    /// committed yet. Fails if a file isn't in the change, or if there is none.
    async fn make_part(
        &self,
        work: &WorkPlace,
        whole: &Sha,
        files: &[String],
    ) -> Result<PartStart, Failure>;

    /// What an agent gets to see, with an empty folder for this step. Give it back with
    /// [`FolderHands::leave_place`].
    async fn agent_place(&self, work: &WorkPlace) -> Result<AgentPlace, Failure>;

    /// A copy of what the folder has now, for the second agent while no commit has all of it. The
    /// copies of files that Git ignores aren't in there: the user has only agreed that the agent
    /// that builds can read them. Give it back in the same way.
    async fn reading_place(&self, work: &WorkPlace) -> Result<AgentPlace, Failure>;

    /// A copy of exactly this commit, for an agent that only reads. Nothing that anybody
    /// does in the folder meanwhile gets into it. Give it back in the same way.
    async fn review_place(&self, work: &WorkPlace, commit: &Sha) -> Result<AgentPlace, Failure>;

    /// A copy of exactly this commit for an agent that tries the app, with what the tests get
    /// too: the setup has run in it, and the app has started once. All of that counts for the
    /// time that a trial may take. Only what is [`AppPlace::Ready`] has to be given back.
    async fn app_place(
        &self,
        work: &WorkPlace,
        request: &TrialRequest,
        stop: CancellationToken,
    ) -> Result<Cut<AppPlace>, Failure>;

    /// The files of the commit and of the user that somebody has written to since the app had
    /// started. The app can have done that itself. Nobody looks for new ones.
    async fn changed_in_app(
        &self,
        place: &AgentPlace,
        files: &FileStamps,
    ) -> Result<ChangedFiles, Failure>;

    /// Deletes what a step that is over has left in the folder for itself, and the copy if
    /// it had one. If that isn't possible now, the next start of the engine does it.
    async fn leave_place(&self, place: &AgentPlace);

    /// Deletes what earlier engines and agents have left and nobody needs any more. Steps
    /// can run meanwhile.
    async fn clean_up(&self);

    /// Before an agent starts in the folder: copies the files that the settings name, and
    /// runs their setup unless it has worked there already. What it changes may only be
    /// what Git ignores, the rest is a question. So is a file that may hold secrets and isn't
    /// one of `known_secrets`.
    async fn prepare(
        &self,
        work: &WorkPlace,
        known_secrets: &[String],
        stop: CancellationToken,
    ) -> Result<Readied, Failure>;

    /// The user knows now which changes are gone, see [`Readied::lost`].
    async fn told_of_lost(&self, work: &WorkPlace) -> Result<(), Failure>;

    /// Runs our tests on a copy of the files that a commit would have, so that nothing
    /// else can make them pass. They change nothing in the folder, and what they do with
    /// Git ends with the copy. The setup runs there first, and if that fails, it's the run
    /// that is told.
    async fn test(&self, work: &WorkPlace, stop: CancellationToken)
    -> Result<Cut<Tested>, Failure>;

    /// Commits all files if they are still these, or ends the merge that waits with
    /// them. Commits that an agent has made after `since` stay. A merge may lack what is in
    /// `agreed`. Fails if a login of the agents would get into it.
    async fn commit(
        &self,
        work: &WorkPlace,
        since: &Sha,
        files: &Tree,
        message: &str,
        agreed: &[AgreedLoss],
    ) -> Result<LoopCommit, Failure>;

    /// Pushes this commit, and never over one that somebody else has pushed. Fails if a login
    /// of the agents would get to GitHub with it, also in an earlier commit.
    async fn push(&self, work: &WorkPlace, commit: &Sha) -> Result<(), Failure>;

    /// Merges the newest main branch into the one of the work, whose newest commit is
    /// this.
    async fn merge_main(&self, work: &WorkPlace, since: &Sha) -> Result<Merged, Failure>;

    /// Leaves a merge that is half done, so that this is the newest commit again
    /// and the files are the ones from before the merge. Does nothing if there is
    /// none.
    async fn leave_merge(&self, work: &WorkPlace, head: Option<&Sha>) -> Result<(), Failure>;
}

/// What an agent has said, as far as its step needs it.
#[derive(Clone, PartialEq, Eq)]
pub enum Reading {
    Plan {
        text: String,
        /// The checks that it names, if it was asked for any.
        checks: Option<AboutChecks>,
    },
    /// What it says about the checks of the plan.
    Checks(AboutChecks),
    /// Nothing is worth tidying up, and why.
    NothingToTidy(String),
    Built(Built),
    /// The writer was only asked about the words of the pull request. With the new ones, if it
    /// has any.
    Reworded(Built, Option<Note>),
    /// It has found no other words for these that would arrive, and may say why. With the new ones
    /// to keep, if it has any.
    NoWords(Vec<Open>, Option<String>, Option<Note>),
    /// The findings of our reviewer, which are saved together with the end of
    /// the step.
    Reviewed(Vec<Note>),
    /// What trying the app has shown, to save in the same way.
    Tried(Note),
    /// It can't go on, in its words.
    GaveUp(String),
    /// Its answer doesn't have the form that it was asked for.
    WrongForm(Failure),
    Failed(Failure),
}

/// What an agent that changes files says about them.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Built {
    pub answers: Vec<Answer>,
    /// The open points that it wasn't told about.
    pub not_told: Vec<Open>,
    /// For the user, if there is something.
    pub to_know: Option<String>,
    /// What to remember of it about the findings.
    pub notes: Vec<Note>,
}

/// Why there is no job for an agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoJob {
    Failed(Failure),
    /// The settings name another one for this step now, which needs a job of its own.
    OtherAgent,
    /// The story isn't the one any more that was checked.
    Outdated,
    /// The step has no job, because of the checks for the criteria: nothing is left for it to
    /// say about them, or something else has to happen before the story is built. The list says
    /// what comes next.
    Checks(AboutChecks),
    /// GitHub gives no answer for now. Trying again later can help, and nobody has to do
    /// anything.
    Unreachable,
    /// Somebody has closed or merged the pull request.
    Closed(PrId),
    /// These points were open, but no agent has to do anything about them any more. What
    /// GitHub and the reviewer say now counts. The folder has these files, which are those of
    /// the newest commit: nothing in it is left half done.
    NothingToDo {
        tree: Tree,
        not_told: Vec<Open>,
    },
    /// The same, but these points are about the title or the description of the pull request,
    /// and an agent has already tried to find other words, or they could never arrive.
    OnlyWords {
        tree: Tree,
        points: Vec<Open>,
    },
}

impl From<Failure> for NoJob {
    fn from(failure: Failure) -> Self {
        Self::Failed(failure)
    }
}

/// What an agent is told in a step.
#[derive(Clone)]
pub struct Assignment {
    pub job: StepJob,
    /// The story in it, to notice later that somebody has changed it.
    pub story: Option<ToldStory>,
    pub given: Option<Given>,
}

/// What an agent was given, if its answer can only be read with it.
#[derive(Clone)]
pub enum Given {
    /// The checks for the criteria, as they were when the agent was asked.
    Checks(agreed::Agreed),
    Review(review::Given),
    Fix(fix::Given),
    Try(try_app::Given),
}

/// The words of the loop: what agents and GitHub get to read, and what the
/// answers mean. All that it changes is what this computer knows of the comments of other AIs.
#[async_trait]
pub trait Script: Judge {
    /// The program that does this step, as far as these settings tell.
    fn program(&self, saved: &SavedWork, step: Step, settings: &Settings) -> String;

    /// The job for this step of an agent. It can take minutes while a service doesn't
    /// answer, and ends at once if nobody waits for it any more.
    async fn job(&self, saved: &SavedWork, record: &StepRecord) -> Result<Assignment, NoJob>;

    /// This job with the model and the limits that the settings have now, or
    /// [`NoJob::OtherAgent`] if they name another one. An error if they don't let its program
    /// see the code any more.
    async fn renew(&self, saved: &SavedWork, step: Step, job: StepJob) -> Result<StepJob, NoJob>;

    /// What the agent has said after it came to its end. `given` comes from its assignment.
    async fn read(
        &self,
        saved: &SavedWork,
        record: &StepRecord,
        given: Option<&Given>,
        end: &AgentEnd,
    ) -> Reading;

    /// What to keep of the words of an agent that has changed files.
    async fn notes(&self, _: WorkId, _: &AgentEnd) -> Vec<(NoteKind, Note)> {
        Vec::new()
    }

    /// What an agent has noticed outside of its story, before anybody has looked for the files.
    /// The agent has worked in `folder`. `None` without an answer.
    fn noticed(&self, _folder: &Path, _: &AgentEnd) -> Option<Claims> {
        None
    }

    /// Where the agent of this step has found what the story is about, before anybody has looked
    /// whether the commit has that. The agent has worked in `folder`.
    fn found_places(&self, _: Step, _folder: &Path, _: &AgentEnd) -> Vec<FoundPlace> {
        Vec::new()
    }

    /// What to remember if the story has changed since an agent has read it last. Nobody
    /// is held up by a service that doesn't answer.
    async fn look_again(&self, saved: &SavedWork) -> Option<ToldStory>;

    /// The message of a commit. It can take minutes until Jira has told the type of the story.
    async fn message(&self, saved: &SavedWork) -> Result<String, Failure>;

    /// The deed of a step on GitHub: the pull request to open, our part of its
    /// text, the review to ask for or the run to start again.
    async fn deed(&self, saved: &SavedWork, record: &StepRecord) -> Result<Written, Failure>;

    /// The criteria that the story has now. An error is for the user.
    async fn criteria(&self, saved: &SavedWork) -> Result<Vec<String>, String>;

    /// What others may read of these reasons of the writer, or `None` for each that has to stay
    /// here. Everybody can read the pull request if nobody knows better.
    async fn for_others(&self, saved: &SavedWork, reasons: &[String]) -> Vec<Option<String>>;

    /// Whether the settings of now ask Copilot for a review of this work.
    async fn wants_copilot(&self, saved: &SavedWork) -> Result<bool, Failure>;

    /// What GitHub and our reviewer say now. What couldn't be read is a gap in it.
    async fn facts(&self, github: &dyn GitHub, saved: &SavedWork) -> Facts;
}

/// What a step sends to GitHub.
pub struct Written {
    pub deed: LoopDeed,
    /// The criteria that its text is about. `None` if nobody could read the story, or if it
    /// has no such text.
    pub criteria: Option<Vec<CriterionId>>,
}

impl From<LoopDeed> for Written {
    fn from(deed: LoopDeed) -> Self {
        let criteria = None;
        Self { deed, criteria }
    }
}

/// What was said on this computer about the comments of other AIs, by the user or their agent.
/// GitHub doesn't know it.
#[async_trait]
pub trait Answers: Send + Sync {
    async fn of(&self, pr: &PrId) -> Result<HashMap<RemarkId, OwnAnswer>, Failure>;

    /// Makes those of these changes whose answer nobody has changed meanwhile. Ends once all
    /// is on the disk.
    async fn change(&self, pr: &PrId, changes: Vec<AnswerChange>) -> Result<(), Failure>;

    /// The number of the login on GitHub that counts now. `None` if the engine is stopping.
    fn login(&self) -> Option<u64>;

    /// A work has read this with the login of that number.
    fn heard(&self, login: u64, pr: &PrId, talk: &Talk);
}

/// `None` is no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnswerChange {
    pub remark: RemarkId,
    pub was: Option<OwnAnswer>,
    pub now: Option<OwnAnswer>,
}

/// Where works are saved. Each call saves all of it or nothing.
#[async_trait]
pub trait Book: Send + Sync {
    async fn works(&self) -> Result<Loaded<SavedWork>, StoreError>;

    /// Where the works are that can't be read.
    async fn lost(&self) -> Result<Vec<LostWork>, StoreError>;

    async fn queue(&self) -> Result<Loaded<WorkId>, StoreError>;

    /// How all works went, also those that are forgotten.
    async fn records(&self) -> Result<Loaded<WorkRecord>, StoreError>;

    /// All that is known about the steps of a work, the oldest first.
    async fn steps(&self, work: WorkId) -> Result<Loaded<StepLine>, StoreError>;

    async fn notes(&self, kind: NoteKind, work: WorkId) -> Result<Loaded<Note>, StoreError>;

    /// The weakened checks of a work that the user has accepted, with their reasons.
    async fn accepted(&self, work: WorkId) -> Result<Vec<(WeakId, Agreed)>, StoreError>;

    /// Whether this story is ready, as far as anybody has said it.
    async fn ready(&self, site: String, story: StoryKey)
    -> Result<Option<ReadyRecord>, StoreError>;

    async fn save_ready(&self, ready: SavedReady) -> Result<(), StoreError>;

    async fn save(&self, page: Page) -> Result<(), StoreError>;

    /// Saves only what people have corrected, for a look that changes nothing of the work.
    async fn save_corrected(&self, work: WorkId, corrected: Corrected) -> Result<(), StoreError>;

    /// Saves a note while a step runs, before something happens that it is about.
    async fn keep(&self, work: WorkId, kind: NoteKind, note: Note) -> Result<(), StoreError>;

    /// Deletes a work that nobody needs any more, once these lines are in the action log.
    async fn forget(&self, work: WorkId, lines: Vec<LogEntry>) -> Result<(), StoreError>;

    async fn save_queue(&self, queue: Vec<WorkId>) -> Result<(), StoreError>;
}

/// A work and what is new about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub saved: SavedWork,
    pub lines: Vec<StepLine>,
    pub notes: Vec<(NoteKind, Note)>,
    /// How it went so far. `None` before its first step.
    pub record: Option<WorkRecord>,
    pub noticed: StepNoticed,
}

/// What the user set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub limits: LoopLimits,
    pub rules: LoopRules,
    /// Rules of single repos, such as `shop/pay`.
    pub of_repos: Vec<(String, LoopRules)>,
    pub reviewers: Vec<Reviewer>,
    pub local_issues: LocalIssues,
}

/// The issues that only models on this computer may read, wherever the code is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalIssues {
    /// Whether that is so for the issues of these repos.
    pub of_repos: Vec<(String, bool)>,
    /// The same for a repo that the settings don't know.
    pub of_others: bool,
}

impl LocalIssues {
    fn has(&self, story: &StoryKey) -> bool {
        story.issue().is_some_and(|(repo, _)| {
            let mut repos = self.of_repos.iter();
            let known = repos.find(|(name, _)| name.eq_ignore_ascii_case(repo));
            known.map_or(self.of_others, |(_, are_local)| *are_local)
        })
    }
}

/// That another program reviews in a repo than the one that has written the code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reviewer {
    pub repo: String,
    pub writer: String,
    pub program: String,
}

impl Settings {
    pub fn rules_of(&self, repo: &str) -> LoopRules {
        let mut repos = self.of_repos.iter();
        let own = repos.find(|(name, _)| name.eq_ignore_ascii_case(repo));
        own.map_or(self.rules, |(_, rules)| *rules)
    }

    /// The same for a work. Copilot never gets code or a story that is only for this computer.
    pub fn rules_for(&self, saved: &SavedWork) -> LoopRules {
        let rules = self.rules_of(&saved.work.repo);
        let is_only_here = saved.beside.only_here || self.local_issues.has(&saved.work.story);
        LoopRules {
            copilot: rules.copilot && !is_only_here,
            ..rules
        }
    }

    /// The program that reviews what this one has written.
    pub fn reviewer_of<'a>(&'a self, repo: &str, writer: &'a str) -> &'a str {
        let mut reviewers = self.reviewers.iter();
        let other =
            reviewers.find(|one| one.repo.eq_ignore_ascii_case(repo) && one.writer == writer);
        other.map_or(writer, |one| &one.program)
    }
}
