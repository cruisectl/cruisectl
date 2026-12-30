//! A work as somebody sees it who opens it.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use tokio::time::timeout;
use uuid::Uuid;

use super::findings::Findings;
use super::outside::Failure;
use super::seen_notes::seen_notes;
use super::seen_trial::seen_trial;
use super::settle::{safe_review, to_settle};
use super::{GONE, Works, plan, test_run};
use crate::clean::{clean, clean_lines, cut_after};
use crate::domain::Readiness;
use crate::domain::work::{
    ChecksLeft, Hold, HowEnded, LimitKind, LostInMerge, Merged, Need, Open, PastEnd, PastStep,
    SeenPlan, Settled, Spent, Step, StepEnd, Tried, Unsettled, WorkId, WorkPage, Yield,
    in_few_words,
};
use crate::store::{Beside, Loaded, Note, NoteKind, StepLine, StepPart, StepResult};

/// Nobody reads more, and a work can go on for weeks.
const MOST_STEPS: usize = 100;
/// In characters, of what a step said at its end.
const MOST_WORDS: usize = 4_000;
/// In characters.
const MOST_PLAN: usize = 64 * 1024;

/// Somebody waits for the page.
const LONGEST_LOOK: Duration = Duration::from_secs(5);
/// The user can't answer before they see it, and a big merge takes a while.
const LONGEST_COMPARISON: Duration = Duration::from_secs(30);

const NO_FINDINGS: &str = "Some of what the review has found can't be read any more.";
const NO_WORDS_ABOUT_TRIAL: &str =
    "Some of what was said about the last trial of the app can't be read any more.";
const LOST_WORDS: &str = "What you told the agent when you handed the story over can't be read \
    any more, so no agent gets it.";
const NO_TESTS: &str = "What the last run of the tests said can't be read any more.";
const NO_SETUP: &str = "What the setup of the work folder said can't be read any more.";

impl Works {
    /// All that is known about a work. An error is for the user.
    pub async fn page(&self, work: WorkId) -> Result<WorkPage, String> {
        let mut states = self.states().into_iter();
        let state = states.find(|state| state.saved.work.id == work);
        let saved = state.ok_or(GONE)?.saved;
        let folders = &self.hub.outside.folders;
        let place = saved.work.place();
        let look = timeout(LONGEST_LOOK, folders.path(&place));
        let folder = look.await.unwrap_or_else(|_| Err(slow()));
        let book = &self.hub.outside.book;
        let steps = book.steps(work).await.map_err(|error| error.to_string())?;
        let notes = book.notes(NoteKind::Proof, work).await;
        let notes = notes.map_err(|error| error.to_string())?;
        let findings = book.notes(NoteKind::Finding, work).await;
        let findings = findings.map_err(|error| error.to_string())?;
        let (seen, earlier) = seen_notes(&saved.work, &steps.items);
        let trial = seen_trial(&saved.work, &findings, &steps.items);
        let mut page = page(&saved.beside, steps, &notes);
        let known = Findings::of(&findings, &saved.work);
        match trial {
            Ok(trial) => {
                page.trial = trial;
                let is_lost = known.has_lost_words_about_trial();
                page.unread
                    .extend(is_lost.then(|| NO_WORDS_ABOUT_TRIAL.into()));
            }
            Err(lost) => page.unread.push(lost),
        }
        (page.notes, page.earlier_notes) = (seen, earlier);
        let lost = match &saved.work.hold {
            Some(Hold::Needs(Need::LinesLost { .. })) => {
                let look = timeout(
                    LONGEST_COMPARISON,
                    folders.lost(&place, &saved.work.agreed_losses),
                );
                look.await.unwrap_or_else(|_| Err(slow()))
            }
            _ => Ok(LostInMerge::default()),
        };
        page.review = known.seen_review(&saved.work).map(safe_review);
        page.to_settle = to_settle(&saved, &findings, &lost);
        let asked = page.to_settle.as_ref().map(|asked| &asked.what);
        let has_findings = matches!(
            asked,
            Some(Unsettled::Disputed(_) | Unsettled::WrongWords(_) | Unsettled::Left(_))
        );
        if has_findings && !known.is_review_whole {
            page.unread.push(NO_FINDINGS.into());
        }
        match folder {
            Ok(path) => page.folder = path.map(|path| clean(&path.to_string_lossy())),
            Err(failure) => {
                page.is_folder_unread = true;
                let why = clean(&failure.why);
                page.unread
                    .push(format!("Nobody could look for its work folder: {why}."));
            }
        }
        Ok(page)
    }
}

fn slow() -> Failure {
    Failure {
        why: "the disk takes too long".into(),
        again: true,
    }
}

fn page(beside: &Beside, steps: Loaded<StepLine>, notes: &Loaded<Note>) -> WorkPage {
    let (told, words) = (beside.told.as_ref(), beside.words.as_ref());
    let story_changed = told.and_then(|told| told.changed);
    let plan = plan::newest(&steps.items).map(|(text, at)| SeenPlan {
        text: cut_after(&clean_lines(text), MOST_PLAN),
        at,
        is_old: story_changed.is_some_and(|changed| changed >= at),
    });
    let mut unread = steps.problems;
    let tests = test_run::seen(notes).unwrap_or_else(|()| {
        unread.push(NO_TESTS.into());
        None
    });
    let setup = test_run::seen_setup(notes).unwrap_or_else(|()| {
        unread.push(NO_SETUP.into());
        None
    });
    if beside.are_words_lost {
        unread.push(LOST_WORDS.into());
    }
    let looks = empty_looks(&steps.items);
    let mut steps = past(steps.items);
    steps.retain(|step| !looks.contains(&step.id));
    let earlier = steps.len().saturating_sub(MOST_STEPS);
    steps.drain(..earlier);
    WorkPage {
        title: told.map(|told| clean(&told.title)),
        story_changed,
        steps,
        earlier,
        words: words.map(|words| clean_lines(words.as_str())),
        to_settle: None,
        review: None,
        plan,
        setup,
        tests,
        trial: None,
        notes: Vec::new(),
        earlier_notes: 0,
        folder: None,
        is_folder_unread: false,
        unread,
    }
}

/// Before a push and the like, there is a look whether it was done already. If it wasn't,
/// the user has nothing from that.
fn empty_looks(lines: &[StepLine]) -> HashSet<Uuid> {
    let mut looks = HashSet::new();
    let mut empty = HashSet::new();
    for line in lines {
        match &line.part {
            StepPart::Began(record) if record.attempt == 0 => {
                looks.insert(line.step);
            }
            StepPart::Ended {
                result: StepResult::NotDone,
                ..
            } if looks.contains(&line.step) => {
                empty.insert(line.step);
            }
            _ => {}
        }
    }
    empty
}

/// Each step once, in the order in which they began. What was seen of its end last counts.
fn past(lines: Vec<StepLine>) -> Vec<PastStep> {
    let mut steps: Vec<PastStep> = Vec::new();
    let mut places: HashMap<Uuid, usize> = HashMap::new();
    let mut tasks: HashMap<Uuid, Task> = HashMap::new();
    let mut is_red = false;
    for line in lines {
        if let StepPart::Ended {
            result:
                StepResult::Said(StepEnd::Done(Yield::Tested { passed, .. }))
                | StepResult::Seen(Yield::Tested { passed, .. }),
            ..
        } = &line.part
        {
            is_red = !passed;
        }
        let known = places.get(&line.step).copied();
        match (line.part, known) {
            (StepPart::Began(record), None) => {
                let repairs = matches!(record.step, Step::Build | Step::Fix);
                let task = Task {
                    continued: record.before.automatic_continuation,
                    told: record.before.told,
                    had_failed_tests: is_red && repairs,
                };
                places.insert(line.step, steps.len());
                steps.push(PastStep {
                    id: line.step,
                    step: record.step,
                    began: record.began,
                    tried: tried(&task, None),
                    end: None,
                });
                tasks.insert(line.step, task);
            }
            (StepPart::Ended { result, spent, at }, Some(place)) => {
                let task = tasks.get(&line.step);
                let end = Some((&result, spent.as_deref()));
                steps[place].tried = task.and_then(|task| tried(task, end));
                let how = how_ended(result);
                let spent = spent.map(|spent| *spent);
                steps[place].end = Some(PastEnd { at, how, spent });
            }
            // It goes on after a look, or nobody can read how it began.
            (StepPart::Began(_), Some(_)) | (StepPart::Ended { .. }, None) => {}
        }
    }
    steps
}

/// What an agent had to do in a step.
#[derive(Default)]
pub(super) struct Task {
    pub continued: bool,
    pub told: Vec<Open>,
    /// An agent repairs them without any point that is open.
    pub had_failed_tests: bool,
}

/// What came of it. `None` if there was nothing to settle, if no agent began, or if the engine
/// ended meanwhile and nothing shows that one had begun. Only an agent that came to its end
/// says which points it wasn't told of. Otherwise they are named too.
pub(super) fn tried(task: &Task, end: Option<(&StepResult, Option<&Spent>)>) -> Option<Tried> {
    let (result, spent) = end.unzip();
    let had_no_agent = spent.flatten() == Some(&Spent::NO_AGENT);
    if had_no_agent || result == Some(&StepResult::NotDone) {
        return None;
    }
    let (answers, not_told) = match result {
        Some(
            StepResult::Said(StepEnd::Done(Yield::Files {
                answers, not_told, ..
            }))
            | StepResult::Seen(Yield::Files {
                answers, not_told, ..
            }),
        ) => (&answers[..], &not_told[..]),
        Some(StepResult::Said(StepEnd::Done(Yield::Reworded { answers, .. }))) => {
            (&answers[..], &[][..])
        }
        _ => (&[][..], &[][..]),
    };
    let told = task.told.iter().filter(|point| !not_told.contains(point));
    let told: Vec<Open> = told.cloned().collect();
    let mut about = in_few_words(&told, task.had_failed_tests);
    if task.continued {
        about.insert(0, "an automatic follow-up after no files changed".into());
    }
    // Small findings go along without being named here.
    // The page has a list of its own for the notes of the user.
    let is_counted = |point: &Open| told.contains(point) && !matches!(point, Open::Noted { .. });
    let answers = answers.iter().filter(|answer| is_counted(&answer.point));
    let (fixed, rejected): (Vec<_>, Vec<_>) =
        answers.partition(|answer| answer.how == Settled::Fixed);
    (!about.is_empty()).then_some(Tried {
        about,
        fixed: fixed.len(),
        rejected: rejected.len(),
    })
}

pub(super) fn how_ended(result: StepResult) -> HowEnded {
    let failed = |why: &str| HowEnded::Failed(cut_after(clean_lines(why).trim(), MOST_WORDS));
    match result {
        StepResult::Said(StepEnd::Done(what)) | StepResult::Seen(what) => what_it_found(&what),
        StepResult::Said(StepEnd::Failed { why, .. } | StepEnd::WrongForm { why, .. }) => {
            failed(&why)
        }
        StepResult::Said(StepEnd::Limit(kind)) => failed(match kind {
            LimitKind::Time => "it reached its time limit",
            LimitKind::Turns => "it reached its turn limit",
            LimitKind::Price => "it reached its price limit",
        }),
        StepResult::Said(StepEnd::UsageLimit { .. }) => {
            failed("the usage limit of the agent was reached")
        }
        StepResult::Said(StepEnd::Unreachable) => failed("GitHub gave no answer"),
        StepResult::Said(StepEnd::Login(_)) => failed("the agent needed a login"),
        StepResult::Said(StepEnd::GaveUp(words)) => failed(&format!("the agent gave up: {words}")),
        StepResult::Said(StepEnd::ConversationLost) => {
            failed("the previous agent conversation was lost")
        }
        StepResult::Said(StepEnd::Stalled) => failed("nothing moved for too long"),
        StepResult::Said(StepEnd::Stopped) => failed("it was stopped"),
        StepResult::NotDone => failed("it was cut short and did nothing"),
        StepResult::ForeignCommit => {
            HowEnded::Found("the branch on GitHub has a commit that isn't from here".into())
        }
        StepResult::ClosedPr(pr) => {
            HowEnded::Found(clean(&format!("{pr} is closed or merged already")))
        }
        StepResult::Unknown => HowEnded::Unknown,
    }
}

fn what_it_found(what: &Yield) -> HowEnded {
    match what {
        Yield::Tested { passed: false, .. } => HowEnded::Found("the tests failed".into()),
        Yield::Inspected(checks) if !checks.is_empty() => HowEnded::Found(match checks.len() {
            1 => "1 weakened check".into(),
            number => format!("{number} weakened checks"),
        }),
        Yield::CopilotRefused { why: words, .. }
        | Yield::Noted(words)
        | Yield::NotDescribed(Some(words)) => {
            HowEnded::Found(cut_after(clean_lines(words).trim(), MOST_WORDS))
        }
        Yield::NotDescribed(None) => HowEnded::Found("the description stays as it was".into()),
        // It has only the start of each text.
        Yield::Files {
            to_know: Some(words),
            ..
        }
        | Yield::Prepared {
            to_know: Some(words),
            ..
        } => HowEnded::Found(clean_lines(words)),
        Yield::OnlyWords { says, .. } => {
            let wrong = "the title or the description is wrong";
            let text = match says {
                Some(says) => format!("{wrong}. The agent says: {}", clean(says)),
                None => wrong.into(),
            };
            HowEnded::Found(cut_after(&text, MOST_WORDS))
        }
        Yield::Reworded {
            has_words: true, ..
        } => HowEnded::Found("new words for the description".into()),
        Yield::Reworded { .. } => {
            HowEnded::Found("the agent finds its description right as it is".into())
        }
        Yield::MergedMain(Merged::Conflict { files, .. }) => {
            let files = clean(&files.join(", "));
            HowEnded::Found(cut_after(&format!("conflicts in {files}"), MOST_WORDS))
        }
        Yield::Lacks { files, .. } => {
            let mut names: Vec<&str> = Vec::new();
            for file in files {
                // One file can have two losses.
                if !names.contains(&file.name.as_str()) {
                    names.push(&file.name);
                }
            }
            let names = clean(&names.join(", "));
            let text = format!("the merge may lack what main has changed in {names}");
            HowEnded::Found(cut_after(&text, MOST_WORDS))
        }
        Yield::Judged(answer) => match answer.readiness {
            Readiness::Ready => HowEnded::Done,
            Readiness::Unclear(_) => HowEnded::Found("the story isn't clear enough".into()),
            Readiness::TooBig(_) => HowEnded::Found("the story is too big".into()),
            Readiness::Unknown => HowEnded::Unknown,
        },
        Yield::NotJudged(why) => HowEnded::Failed(cut_after(&clean(why), MOST_WORDS)),
        Yield::NothingToTidy(why) => {
            let why = cut_after(clean(why).trim(), MOST_WORDS);
            HowEnded::Found(format!("nothing is worth a change: {why}"))
        }
        Yield::TooMuchTidied => HowEnded::Found("the change is too large for tidying up".into()),
        Yield::NoTidyUp(why) => HowEnded::Found(cut_after(clean(why).trim(), MOST_WORDS)),
        Yield::Outdated => HowEnded::Found("the story has changed since its check".into()),
        Yield::Checks(ChecksLeft::Plan) => HowEnded::Found("the story needs another plan".into()),
        _ => HowEnded::Done,
    }
}
