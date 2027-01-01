//! Does one step for real, once.

use std::path::PathBuf;
use std::sync::Arc;

use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::agreed::AboutChecks;
use super::deeds::{Answered, ask, made, same_login};
use super::drive::Outcome;
use super::outside::{
    Assignment, Cut, Failure, Given, LoopCommit, NoJob, Prepared, Readied, Reading,
};
use super::readiness;
use super::sent::prepare;
use super::shelf::Hub;
use super::test_run;
use super::tidy_up;
use super::try_app;
use crate::agent::{AgentEnd, AgentPlace, Rights, StepJob};
use crate::clean::clean;
use crate::domain::numbers::Model;
use crate::domain::proof::CriterionId;
use crate::domain::weakened::SeenChange;
use crate::domain::work::RunNotes;
use crate::domain::work::{
    COPILOT_NOT_IN_SETTINGS, Conversation, Event, Found, PriceBefore, Refusal, Spent, Step,
    StepEnd, StepRecord, WorkPlace, Yield,
};
use crate::domain::{PrState, Sha};
use crate::ports::PortError;
use crate::store::{Note, NoteKind, SavedWork, ToldStory};

pub(super) struct Task {
    pub hub: Arc<Hub>,
    pub saved: SavedWork,
    pub record: StepRecord,
    /// What the conversation had cost before this step.
    pub price: PriceBefore,
    pub stop: CancellationToken,
}

type Notes = Vec<(NoteKind, Note)>;

/// What a step without an agent gives besides its end. It is saved together with it.
#[derive(Default)]
struct Extra {
    notes: Notes,
    story: Option<ToldStory>,
    text: Option<TextNow>,
    has_lost: bool,
    new_secrets: Vec<String>,
}

/// What became of our text in the description of the pull request.
pub(super) enum TextNow {
    /// It is about these criteria, or nobody could read the story.
    About(Option<Vec<CriterionId>>),
    /// It is still the one from before.
    NotSent,
}

/// How a step ended, or that nobody can tell.
enum Ending {
    Is(StepEnd),
    /// All weakened checks, also those that the user has accepted.
    Inspected(Vec<SeenChange>),
    Unclear,
}

impl From<Result<Yield, Failure>> for Ending {
    fn from(result: Result<Yield, Failure>) -> Self {
        Self::Is(match result {
            Ok(result) => StepEnd::Done(result),
            Err(failure) => failed(failure),
        })
    }
}

/// The reason can have words of Git, GitHub or a repo in it, and the user sees it.
pub(super) fn failed(Failure { why, again }: Failure) -> StepEnd {
    let why = clean(&why);
    StepEnd::Failed { why, again }
}

/// The same for an answer that doesn't have the form.
pub(super) fn wrong_form(Failure { why, again }: Failure) -> StepEnd {
    let why = clean(&why);
    StepEnd::WrongForm { why, again }
}

pub(super) async fn carry_out(mut task: Task) -> Outcome {
    let _runs = task.hub.runs(task.saved.work.id, task.record.step);
    // This clock stands still while the computer sleeps.
    let began = Instant::now();
    if task.record.step.needs_agent() {
        return let_agent(&task).await;
    }
    let mut extra = Extra::default();
    let mut weakened = None;
    let ending = match task.accepted_anew().await {
        Ok(anew) => {
            if anew.is_some() {
                task.saved.beside.weakened.clone_from(&anew);
                weakened = anew;
            }
            task.on_this_computer_or_github(&mut extra).await
        }
        Err(ending) => ending,
    };
    let spent = Spent {
        seconds: began.elapsed().as_secs(),
        ..Spent::default()
    };
    let step = task.record.id;
    let event = match ending {
        // What was stopped has not failed.
        Ending::Is(StepEnd::Failed { .. }) if task.stop.is_cancelled() => Event::Ended {
            step,
            end: StepEnd::Stopped,
            spent,
        },
        Ending::Is(end) => Event::Ended { step, end, spent },
        Ending::Inspected(seen) => {
            let open = seen.iter().filter(|seen| seen.agreed.is_none());
            let open = open.map(|seen| seen.change.id().clone()).collect();
            weakened = Some(seen);
            let end = StepEnd::Done(Yield::Inspected(open));
            Event::Ended { step, end, spent }
        }
        Ending::Unclear => Event::Found {
            step,
            found: Found::Unclear,
            spent: Some(spent),
        },
    };
    Outcome {
        notes: extra.notes,
        story: extra.story,
        text: extra.text,
        has_lost: extra.has_lost,
        new_secrets: extra.new_secrets,
        weakened,
        ..event.into()
    }
}

/// The newest commit that an agent of this step reads. Before the first one of the work, that is
/// the start of the branch.
pub(super) fn since<'a>(saved: &'a SavedWork, record: &'a StepRecord) -> Option<&'a Sha> {
    let head = record.before.head.as_ref();
    head.or(saved.work.base.as_ref())
}

impl Task {
    pub(super) fn place(&self) -> WorkPlace {
        self.saved.work.place()
    }

    async fn on_this_computer_or_github(&self, extra: &mut Extra) -> Ending {
        if self.record.step.needs_login() {
            return self.on_github(extra).await;
        }
        let place = self.place();
        let _folder = tokio::select! {
            biased;
            () = self.stop.cancelled() => return Ending::Is(StepEnd::Stopped),
            folder = self.hub.folder(&place) => folder,
        };
        if self.record.step == Step::Inspect {
            let commit = self.record.before.head.as_ref();
            let commit = commit.ok_or_else(|| unknown("commit"));
            let is_judged = self.saved.work.pushed.is_none() && !self.saved.work.tidying.is_wanted;
            if let Ok(commit) = &commit
                && is_judged
                && self.saved.work.is_tidy_up()
            {
                let folders = &self.hub.outside.folders;
                match folders.judge_tidy_up(&place, commit).await {
                    Ok(change) => {
                        if let Some(result) = tidy_up::judged(&change) {
                            return Ending::Is(StepEnd::Done(result));
                        }
                    }
                    Err(failure) => return Ending::Is(failed(failure)),
                }
            }
            let seen = match commit {
                Ok(commit) => self.inspect(&place, commit).await,
                Err(failure) => Err(failure),
            };
            return match seen {
                Ok(seen) => Ending::Inspected(seen),
                Err(failure) => Ending::Is(failed(failure)),
            };
        }
        match self.in_folder(&place, extra).await {
            Ok(Cut::Done(result)) => Ending::Is(StepEnd::Done(result)),
            Ok(Cut::Stopped) => Ending::Is(StepEnd::Stopped),
            Err(failure) => Ending::Is(failed(failure)),
        }
    }

    /// See [`since`].
    pub(super) fn since(&self) -> Result<&Sha, Failure> {
        since(&self.saved, &self.record).ok_or_else(|| unknown("commit"))
    }

    async fn commit(&self, place: &WorkPlace) -> Result<Cut<Yield>, Failure> {
        let outside = &self.hub.outside;
        let files = self.record.before.tree.as_ref();
        let files = files.ok_or_else(|| unknown("files"))?;
        let message = tokio::select! {
            biased;
            () = self.stop.cancelled() => return Ok(Cut::Stopped),
            message = outside.script.message(&self.saved) => message?,
        };
        let since = self.since()?;
        let agreed = &self.saved.work.agreed_losses;
        let made = outside
            .folders
            .commit(place, since, files, &message, agreed)
            .await?;
        Ok(Cut::Done(match made {
            LoopCommit::Made(commit) => Yield::Commit(commit),
            LoopCommit::MadeWithout { commit, left_out } => {
                Yield::CommitWithout { commit, left_out }
            }
            LoopCommit::Lacks { files, main } => Yield::Lacks { files, main },
        }))
    }

    async fn in_folder(&self, place: &WorkPlace, extra: &mut Extra) -> Result<Cut<Yield>, Failure> {
        let folders = &self.hub.outside.folders;
        let before = &self.record.before;
        let result = match self.record.step {
            Step::Folder => {
                let start = folders.make(place).await?;
                Yield::Folder {
                    base: start.base,
                    tree: start.tree,
                }
            }
            Step::Prepare => {
                let known = &self.saved.beside.known_secrets;
                let Readied {
                    how,
                    lost,
                    notes,
                    new_secrets,
                } = folders.prepare(place, known, self.stop.clone()).await?;
                extra.new_secrets = new_secrets;
                let has_lost = lost.is_some();
                let to_know: Vec<String> = lost.into_iter().chain(notes).collect();
                let to_know = (!to_know.is_empty()).then(|| to_know.join(" "));
                let prepared = match how {
                    // The next run says it, also after the user had the folder.
                    Ok(Cut::Stopped) => return Ok(Cut::Stopped),
                    Ok(Cut::Done(prepared)) => prepared,
                    Err(failure) => {
                        // Another try says it too, and only the last one asks the user.
                        extra.has_lost = has_lost && !failure.again;
                        let why = test_run::with_more(failure.why, None, to_know);
                        return Err(Failure { why, ..failure });
                    }
                };
                extra.has_lost = has_lost;
                let now = self.hub.outside.clock.now();
                match prepared {
                    Prepared::Nothing | Prepared::Already => {}
                    Prepared::Now(run) => {
                        let note = test_run::setup_note(run, now);
                        extra.notes.push((NoteKind::Proof, note));
                    }
                    Prepared::Failed { run, left } => {
                        let why = test_run::why_not_set_up(&run, left, to_know);
                        let note = test_run::setup_note(run, now);
                        extra.notes.push((NoteKind::Proof, note));
                        // The same command would fail again.
                        return Err(Failure { why, again: false });
                    }
                }
                Yield::Prepared {
                    tree: folders.tree(place).await?,
                    to_know,
                }
            }
            Step::Test => {
                let Cut::Done(tested) = folders.test(place, self.stop.clone()).await? else {
                    return Ok(Cut::Stopped);
                };
                let now = self.hub.outside.clock.now();
                extra
                    .notes
                    .push((NoteKind::Proof, test_run::note(&tested, now)));
                if let Some(why) = tested.run.as_ref().and_then(test_run::why_not_known) {
                    // The same would run out of memory again, and no agent can repair that.
                    return Err(Failure { why, again: false });
                }
                let passed = tested.is_fine();
                let tree = tested.tree;
                Yield::Tested { tree, passed }
            }
            Step::Commit => return self.commit(place).await,
            Step::Push => {
                let commit = before.head.clone().ok_or_else(|| unknown("commit"))?;
                extra.story = tokio::select! {
                    biased;
                    () = self.stop.cancelled() => return Ok(Cut::Stopped),
                    story = self.hub.outside.script.look_again(&self.saved) => story,
                };
                // Not before the look, which can take a while.
                same_login(&self.hub, &self.saved).await?;
                folders.push(place, &commit).await?;
                Yield::Pushed(commit)
            }
            Step::MergeMain => {
                // A merge that was cut short is of an older main branch.
                folders.leave_merge(place, before.head.as_ref()).await?;
                Yield::MergedMain(folders.merge_main(place, self.since()?).await?)
            }
            Step::ReadFolder => Yield::Read(folders.tree_of_agent(place).await?),
            _ => return Err(unknown("step")),
        };
        Ok(Cut::Done(result))
    }

    /// What this commit has weakened, each with the yes of the user if it has one.
    async fn inspect(&self, place: &WorkPlace, commit: &Sha) -> Result<Vec<SeenChange>, Failure> {
        let outside = &self.hub.outside;
        let weak = outside.folders.inspect(place, commit).await?;
        let accepted = outside.book.accepted(self.saved.work.id).await;
        let accepted = accepted.map_err(|error| Failure {
            why: error.to_string().trim_end_matches('.').into(),
            again: true,
        })?;
        let seen = weak.into_iter().map(|change| {
            let mut accepted = accepted.iter();
            let agreed = accepted.find(|(id, _)| id == change.id());
            let agreed = agreed.map(|(_, agreed)| agreed.clone());
            SeenChange { change, agreed }
        });
        Ok(seen.collect())
    }

    /// The text of the pull request tells what the user has accepted. If the list got
    /// lost, this makes it anew. `None` if there is no need, or if something was never
    /// accepted: then the text says that nobody knows the list.
    async fn accepted_anew(&self) -> Result<Option<Vec<SeenChange>>, Ending> {
        let has_text = matches!(self.record.step, Step::Open | Step::Describe);
        if !has_text || self.saved.beside.weakened.is_some() {
            return Ok(None);
        }
        let Some(pushed) = &self.saved.work.pushed else {
            return Ok(None);
        };
        let place = self.place();
        let _folder = tokio::select! {
            biased;
            () = self.stop.cancelled() => return Err(Ending::Is(StepEnd::Stopped)),
            folder = self.hub.folder(&place) => folder,
        };
        match self.inspect(&place, pushed).await {
            Ok(seen) => {
                let is_known = seen.iter().all(|seen| seen.agreed.is_some());
                Ok(is_known.then_some(seen))
            }
            Err(failure) if failure.again => Err(Ending::Is(failed(failure))),
            // Without the folder, for example, the work can still tell what it did.
            Err(_) => Ok(None),
        }
    }

    /// Whether the text may still replace the one from before: writing it takes a while, and
    /// people read it as soon as the pull request is ready.
    async fn is_text_wanted(&self) -> Result<bool, PortError> {
        let Some(id) = &self.saved.work.pr else {
            return Ok(true);
        };
        let pr = self.hub.outside.github.pr(id).await?;
        // Whoever sends it says so if there is none.
        Ok(pr.is_none_or(|pr| {
            pr.state == PrState::Open
                && pr.draft
                && Some(&pr.head) == self.record.before.head.as_ref()
        }))
    }

    async fn on_github(&self, extra: &mut Extra) -> Ending {
        let (hub, saved, record) = (&self.hub, &self.saved, &self.record);
        let asked = match record.step {
            Step::Open | Step::Describe | Step::Retitle => {
                let prepared = prepare(hub, saved, record, &self.stop).await;
                prepared.map(|(asked, kept)| (asked, Some(kept)))
            }
            _ => ask(hub, saved, record).await.map(|asked| (asked, None)),
        };
        if record.step == Step::AskCopilot {
            // Each request can cost money, and the user can have switched it off since this
            // step was chosen.
            match hub.outside.script.wants_copilot(saved).await {
                Ok(true) => {}
                Ok(false) => {
                    return Ending::Is(StepEnd::Done(Yield::CopilotRefused {
                        why: COPILOT_NOT_IN_SETTINGS.into(),
                        refusal: Refusal::ForNow,
                    }));
                }
                Err(failure) => return Ending::Is(failed(failure)),
            }
        }
        let (asked, kept) = match asked {
            Ok(asked) => asked,
            Err(failure) => return Ending::Is(failed(failure)),
        };
        let wanted = match record.step {
            Step::Describe => self.is_text_wanted().await,
            _ => Ok(true),
        };
        let was_sent = matches!(wanted, Ok(true));
        let sent = match wanted {
            Ok(true) => hub.outside.hands.make(&asked.me, &asked.deed).await,
            // The next look at GitHub finds out what this means for the work.
            Ok(false) => {
                let note = kept.and_then(|kept| kept.after(&Answered::NotSent));
                extra.notes.extend(note.map(|note| (NoteKind::Proof, note)));
                extra.text = Some(TextNow::NotSent);
                return Ending::Is(StepEnd::Done(Yield::NotDescribed(None)));
            }
            Err(error) => Err(error),
        };
        let answer = match made(record, &saved.work.repo, sent) {
            Answered::Unclear if !was_sent => Answered::NotSent,
            answer => answer,
        };
        let known = kept.and_then(|kept| kept.after(&answer));
        extra
            .notes
            .extend(known.map(|note| (NoteKind::Proof, note)));
        if record.step == Step::Describe
            && matches!(answer, Answered::Done(_) | Answered::Theirs(_))
        {
            extra.text = Some(TextNow::About(asked.criteria));
        }
        match answer {
            Answered::Theirs(why) => Ending::Is(StepEnd::Done(match record.step {
                Step::Describe => Yield::NotDescribed(Some(why)),
                _ => Yield::Noted(why),
            })),
            Answered::Done(result) => Ending::Is(StepEnd::Done(result)),
            Answered::Failed(failure) => Ending::Is(failed(failure)),
            // Without a trace on GitHub, a look couldn't tell this from a lost answer.
            Answered::NotSent if record.step == Step::AskCopilot => {
                Ending::Is(StepEnd::Unreachable)
            }
            Answered::NotSent | Answered::Unclear => Ending::Unclear,
        }
    }
}

/// Another try would know no more.
pub(super) fn unknown(what: &str) -> Failure {
    Failure {
        why: format!("nobody knows which {what} it is about"),
        again: false,
    }
}

pub(super) fn slow_disk() -> Failure {
    Failure {
        why: "the disk takes too long".into(),
        again: true,
    }
}

/// Another try asks the right one.
pub(super) fn other_agent() -> Failure {
    Failure {
        why: "Your settings name another agent for this step now".into(),
        again: true,
    }
}

/// Nobody reads this, since the step counts as stopped then.
pub(super) fn stopped() -> Failure {
    Failure {
        why: "it was stopped".into(),
        again: true,
    }
}

/// Also true if the conversation is gone and another agent begins anew.
const GO_ON: &str = "\n\nThe last try has changed no file. Go on with the work now. If something is \
    in the way, or if you need to know something, say what it is in `cannot`.";

/// What an agent was told, as far as it matters after its end.
struct Told {
    /// The folder in which the agent worked.
    folder: PathBuf,
    story: Option<ToldStory>,
    given: Option<Given>,
    model: Model,
}

async fn let_agent(task: &Task) -> Outcome {
    let step = task.record.id;
    let place = task.place();
    let Some(conversation) = task.record.before.conversation else {
        let end = failed(unknown("conversation"));
        let spent = Spent::default();
        return Event::Ended { step, end, spent }.into();
    };
    // The agent didn't run, so its price is known as before.
    let nothing = Spent::NO_AGENT;
    let without_agent = |event: Event| Outcome {
        price: Some((conversation.id, task.price)),
        ..event.into()
    };
    let unspent = |end| {
        let spent = nothing;
        without_agent(Event::Ended { step, end, spent })
    };
    let _folder = tokio::select! {
        biased;
        () = task.stop.cancelled() => return unspent(StepEnd::Stopped),
        folder = task.hub.folder(&place) => folder,
    };
    if task.record.step == Step::Readiness {
        return readiness::look(task, &place, conversation, unspent).await;
    }
    if task.record.step == Step::Try {
        return try_app::try_it(task, &place, conversation, unspent).await;
    }
    let (end, spent, told) = match task.run_agent(&place, conversation).await {
        Ok(run) => run,
        Err(_) if task.stop.is_cancelled() => return unspent(StepEnd::Stopped),
        Err(NoJob::OtherAgent) => return unspent(failed(other_agent())),
        Err(NoJob::Outdated) => return unspent(StepEnd::Done(Yield::Outdated)),
        Err(NoJob::Checks(about)) => {
            return Outcome {
                about_checks: Some(about),
                // What is left to do shows once this is in the list.
                ..unspent(StepEnd::Done(Yield::Nothing))
            };
        }
        Err(NoJob::Unreachable) => return unspent(StepEnd::Unreachable),
        Err(NoJob::Failed(failure)) => return unspent(failed(failure)),
        Err(NoJob::Closed(pr)) => {
            return without_agent(Event::Found {
                step,
                found: Found::ClosedPr(pr),
                spent: Some(nothing),
            });
        }
        Err(NoJob::NothingToDo { tree, not_told }) => {
            return unspent(StepEnd::Done(Yield::Files {
                tree,
                answers: Vec::new(),
                not_told,
                to_know: None,
            }));
        }
        Err(NoJob::OnlyWords { tree, points }) => {
            let says = None;
            return unspent(StepEnd::Done(Yield::OnlyWords { tree, points, says }));
        }
    };
    let Told {
        folder,
        story,
        given,
        model,
    } = told;
    let Heard {
        end: told,
        notes,
        about_checks,
    } = task.result(&place, given.as_ref(), &end).await;
    let print = story.as_ref().map(|story| story.print.clone());
    let found_places = task.found_places(&folder, print, &end).await;
    // Any other end can have come before it read the story.
    let has_answered = matches!(told, StepEnd::Done(_) | StepEnd::GaveUp(_));
    let event = Event::Ended {
        step,
        end: told,
        spent,
    };
    let builds = rights_of(task.record.step, given.as_ref()) == Rights::Write;
    Outcome {
        price: Some((conversation.id, end.price_after(task.price))),
        run: Some(run_notes(step, &end)),
        ran_programs: builds && spent != nothing,
        // A reviewer only reads what another one has written, and a program that didn't start
        // has written nothing.
        model: (!task.record.step.is_apart() && spent != nothing).then_some(model),
        story: story.filter(|_| has_answered),
        about_checks,
        notes,
        noticed: task.noticed(&folder, &end).await,
        found_places,
        ..event.into()
    }
}

fn rights_of(step: Step, given: Option<&Given>) -> Rights {
    let is_about_words = matches!(given, Some(Given::Fix(given)) if given.is_about_words());
    match step {
        Step::Build | Step::Fix if !is_about_words => Rights::Write,
        _ => Rights::Read,
    }
}

impl Task {
    /// An error means that no agent did anything. One without its conversation has
    /// cost nothing.
    async fn run_agent(
        &self,
        place: &WorkPlace,
        conversation: Conversation,
    ) -> Result<(AgentEnd, Spent, Told), NoJob> {
        let (end, told) = match self.run_once(place, conversation).await {
            // Nothing has failed yet. If the other one doesn't know the conversation, that is
            // noticed below.
            Err(NoJob::OtherAgent) => self.run_once(place, conversation).await?,
            first => first?,
        };
        let spent = end.spent_since(self.price);
        if !end.is_conversation_lost || !conversation.is_started || self.stop.is_cancelled() {
            return Ok((end, spent, told));
        }
        // It has to begin anew, and that is no failed try.
        let new = Conversation {
            is_started: false,
            ..conversation
        };
        let (end, told) = self.run_once(place, new).await?;
        // Only the time of the first run counts, or its price of nothing would look like that
        // of both.
        let again = end.spent_since(PriceBefore::New);
        let seconds = spent.seconds.saturating_add(again.seconds);
        Ok((end, Spent { seconds, ..again }, told))
    }

    async fn run_once(
        &self,
        place: &WorkPlace,
        conversation: Conversation,
    ) -> Result<(AgentEnd, Told), NoJob> {
        let outside = &self.hub.outside;
        let mut record = self.record.clone();
        record.before.conversation = Some(conversation);
        let assignment = tokio::select! {
            biased;
            () = self.stop.cancelled() => return Err(stopped().into()),
            assignment = outside.script.job(&self.saved, &record) => assignment?,
        };
        let Assignment {
            mut job,
            story,
            given,
        } = assignment;
        // These two are never a matter of words.
        job.conversation = conversation;
        job.rights = rights_of(record.step, given.as_ref());
        if record.before.is_sent_on {
            job.instructions.push_str(GO_ON);
        }
        let program = job.choice.program;
        let agent_place = match record.step {
            Step::Review => {
                let commit = record.before.head.as_ref();
                let commit = commit.ok_or_else(|| unknown("commit"))?;
                outside.folders.review_place(place, commit).await?
            }
            Step::Agree => outside.folders.reading_place(place).await?,
            _ => outside.folders.agent_place(place).await?,
        };
        if record.step == Step::Fix {
            let (work, step, temp) = (self.saved.work.id, record.id, &agent_place.temp);
            let pictures = &outside.pictures;
            pictures.show(work, step, temp, &mut job.data).await;
        }
        let (mut end, model) = self.run_job(&agent_place, job).await?;
        // The user has handed the story to another program, maybe, and it isn't that one.
        if record.step.is_by_reviewer()
            && let Some(why) = end.end.failure_mut()
        {
            *why = format!("{}: {why}", program.name());
        }
        let told = Told {
            folder: agent_place.folder,
            story,
            given,
            model,
        };
        Ok((end, told))
    }

    /// Gives the place back, and says which model it was. An error means that no agent has seen
    /// anything.
    pub(super) async fn run_job(
        &self,
        place: &AgentPlace,
        job: StepJob,
    ) -> Result<(AgentEnd, Model), NoJob> {
        let outside = &self.hub.outside;
        let work = &self.saved.work;
        // Getting the place ready can take minutes, and the user may change something meanwhile.
        let job = tokio::select! {
            biased;
            () = self.stop.cancelled() => Err(stopped().into()),
            job = outside.script.renew(&self.saved, self.record.step, job) => job,
        };
        let end = match job {
            Ok(job) => {
                let model = job.choice.model.clone();
                let model = model.map_or(Model::ByProgram, Model::Named);
                self.hub.agent_begins(work.id, job.limits.time.as_secs());
                let tell = |now, news| self.hub.agent_told(work.id, now, news);
                let stop = self.stop.clone();
                let run = outside.runner.run(&work.id, place, job, stop, &tell);
                Ok((run.await, model))
            }
            Err(failure) => Err(failure),
        };
        outside.folders.leave_place(place).await;
        end
    }

    /// What the step has given, as Git and the answer show it. That the program
    /// ended says nothing about its work.
    async fn result(&self, place: &WorkPlace, given: Option<&Given>, end: &AgentEnd) -> Heard {
        match &end.end {
            StepEnd::Done(_) => {}
            end if end.failure().is_some() && self.stop.is_cancelled() => {
                return StepEnd::Stopped.into();
            }
            other => return other.clone().into(),
        }
        let outside = &self.hub.outside;
        let script = &outside.script;
        match script.read(&self.saved, &self.record, given, end).await {
            Reading::Reworded(built, words) => match outside.folders.tree_of_agent(place).await {
                Ok(tree) => {
                    let result = Yield::Reworded {
                        tree,
                        answers: built.answers,
                        has_words: words.is_some(),
                    };
                    let mut notes = about_findings(built.notes);
                    notes.extend(words.map(|note| (NoteKind::Proof, note)));
                    Heard {
                        notes,
                        ..StepEnd::Done(result).into()
                    }
                }
                Err(failure) => failed(failure).into(),
            },
            Reading::NoWords(points, says, words) => {
                match outside.folders.tree_of_agent(place).await {
                    Ok(tree) => Heard {
                        notes: words
                            .map(|note| (NoteKind::Proof, note))
                            .into_iter()
                            .collect(),
                        ..StepEnd::Done(Yield::OnlyWords { tree, points, says }).into()
                    },
                    Err(failure) => failed(failure).into(),
                }
            }
            Reading::Plan { text, checks } => Heard {
                about_checks: checks,
                ..StepEnd::Done(Yield::Plan(text)).into()
            },
            Reading::NothingToTidy(why) => StepEnd::Done(Yield::NothingToTidy(why)).into(),
            Reading::Checks(about) => Heard {
                about_checks: Some(about),
                // What is left to do shows once this is in the list.
                ..StepEnd::Done(Yield::Nothing).into()
            },
            Reading::Built(built) => match outside.folders.tree_of_agent(place).await {
                Ok(tree) => {
                    let result = Yield::Files {
                        tree,
                        answers: built.answers,
                        not_told: built.not_told,
                        to_know: built.to_know,
                    };
                    let mut notes = about_findings(built.notes);
                    notes.extend(script.notes(self.saved.work.id, end).await);
                    Heard {
                        notes,
                        ..StepEnd::Done(result).into()
                    }
                }
                Err(failure) => failed(failure).into(),
            },
            Reading::Reviewed(findings) => Heard {
                notes: about_findings(findings),
                ..StepEnd::Done(Yield::Reviewed).into()
            },
            Reading::Tried(note) => Heard {
                notes: about_findings(vec![note]),
                ..StepEnd::Done(Yield::Tried).into()
            },
            Reading::GaveUp(words) => StepEnd::GaveUp(words).into(),
            Reading::WrongForm(failure) => wrong_form(failure).into(),
            Reading::Failed(failure) => failed(failure).into(),
        }
    }
}

/// What an agent has said, as far as its step needs it.
struct Heard {
    end: StepEnd,
    notes: Notes,
    about_checks: Option<AboutChecks>,
}

impl From<StepEnd> for Heard {
    fn from(end: StepEnd) -> Self {
        Self {
            end,
            notes: Vec::new(),
            about_checks: None,
        }
    }
}

fn about_findings(notes: Vec<Note>) -> Notes {
    let notes = notes.into_iter();
    notes.map(|note| (NoteKind::Finding, note)).collect()
}

pub(in crate::engine) fn run_notes(step: Uuid, end: &AgentEnd) -> RunNotes {
    RunNotes {
        step,
        words: end.words.clone(),
        refused: end.refused.clone(),
        blocked: end.blocked.clone(),
        left_out: end.left_out.clone(),
        about_login: end.about_login.clone(),
        is_memory_open: end.is_memory_open,
        out_of_memory: end.out_of_memory,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The facts stay the same, but a disk can be faster the next time.
    #[test]
    fn only_a_slow_disk_is_worth_another_try() {
        assert!(!unknown("commit").again);
        assert!(slow_disk().again);
    }
}
