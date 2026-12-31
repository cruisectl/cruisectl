//! What is read from GitHub only while somebody looks at it: when to ask for it,
//! and the last answers.

use std::cell::OnceCell;
use std::slice;

use jiff::{SignedDuration, Timestamp};
use ratatui::style::Style;

use super::words::{LOADING, age};
use crate::domain::folder_changes::{FolderChanges, FolderOwner};
use crate::domain::half_merge::{MergeAt, MergeFolder};
use crate::domain::noticed::NoticedPage;
use crate::domain::numbers::NumbersPage;
use crate::domain::proof::{ProofFile, ProofPage};
use crate::domain::put_aside::{AsideId, AsideList, OnlyAside};
use crate::domain::repo_check::RepoPage;
use crate::domain::report::Report;
use crate::domain::rule::RulesPage;
use crate::domain::slides::DemoMaterial;
use crate::domain::work::{WorkId, WorkPage};
use crate::domain::{
    Changes, Content, Deployments, FailedJob, Failure, FilePlace, KnownHints, KnownReplies,
    KnownSplit, Log, NoJobs, NoLog, Person, PrId, Run, Since, Subject, Talk,
};
use crate::ui::forms::posting::{Names, Posted};
use crate::ui::signs::LOOK;
use crate::ui::text::clean;
use crate::ui::theme::Theme;

/// How often to ask while it is open.
const REFRESH: SignedDuration = SignedDuration::from_secs(20);
/// Each look at a work folder reads all files that an agent has changed.
const REFRESH_FOLDER: SignedDuration = SignedDuration::from_secs(30);
/// Each look at a repo starts its sandbox, and may ask GitHub.
const REFRESH_REPO: SignedDuration = SignedDuration::from_secs(60);
/// The same while its tests run, whose end somebody waits for.
const REFRESH_RUN: SignedDuration = SignedDuration::from_secs(5);
/// So many answers are kept for the way back.
const KEPT: usize = 20;
/// Of whole logs, which can be large.
const KEPT_LOGS: usize = 3;

pub const BROKEN: &str = "The workflow file is broken, so no job could start.";
pub const NO_NOTES: &str = "What GitHub noted about this job could not be read, and may name another \
                            reason. cruisectl tries it again.";
pub const NO_FAILED_JOB: &str = "GitHub names no job that failed.";

/// The last question about a subject, and what came of it.
#[derive(Debug)]
struct Look {
    at: Subject,
    asked: Timestamp,
    /// With the time that it is from.
    content: Option<(Box<Content>, Timestamp)>,
    /// Those of the talk in `content`, once somebody has asked for them.
    names: OnceCell<Names>,
    /// Why the last question brought nothing.
    problem: Option<String>,
}

impl Look {
    /// A clock that was set back must not put a question off.
    fn is_due(&self, now: Timestamp) -> bool {
        // It takes very many requests, so the user says when.
        if is_read_on_wish(&self.at) {
            return self.asked == Timestamp::UNIX_EPOCH;
        }
        let content = self.content.as_ref().map(|(content, _)| &**content);
        let is_final = match content {
            Some(Content::Failure(failure)) => failure.is_final(),
            Some(Content::Log(log)) => log.is_final(),
            // Commits never change.
            Some(Content::Proof(_) | Content::Since(_)) => true,
            _ => false,
        };
        let every = match (&self.at, content) {
            (Subject::Repo(_), Some(Content::Repo(page))) if page.is_tested_now() => REFRESH_RUN,
            (Subject::Repo(_), Some(_)) => REFRESH_REPO,
            (Subject::FolderChanges(_), _) => REFRESH_FOLDER,
            _ => REFRESH,
        };
        let waited = now.duration_since(self.asked);
        let is_time = !(SignedDuration::ZERO..every).contains(&waited);
        is_time && !is_final
    }
}

fn is_report(at: &Subject) -> bool {
    matches!(at, Subject::Report(_))
}

fn is_for_slides(at: &Subject) -> bool {
    matches!(at, Subject::Slides(_))
}

fn is_read_on_wish(at: &Subject) -> bool {
    is_report(at) || is_for_slides(at)
}

#[derive(Debug, Default)]
pub struct Looks {
    /// The one that was asked for last is at the end.
    known: Vec<Look>,
    /// The question on its way.
    open: Option<(u64, Subject)>,
}

impl Looks {
    /// What to ask for now. There is one question at a time, because the engine
    /// answers only the last one for sure. What has waited longest comes first.
    pub fn due(&self, wanted: &[Subject], now: Timestamp) -> Option<Subject> {
        let is_due = |at: &&Subject| self.find(at).is_none_or(|look| look.is_due(now));
        let next = wanted.iter().filter(is_due);
        let next = next.min_by_key(|at| self.asked_at(at))?;
        self.lets_in(wanted, self.asked_at(next))
            .then(|| next.clone())
    }

    /// Whether a question about something else may end the one on its way. `asked` is when
    /// that was asked for last. An answer that somebody waits for is only given up for what
    /// nobody has asked for yet, and only if the page still shows the old one.
    pub fn lets_in(&self, wanted: &[Subject], asked: Option<Timestamp>) -> bool {
        let open = self.awaited().filter(|open| wanted.contains(open));
        open.is_none_or(|open| asked.is_none() && self.read_at(open).is_some())
    }

    /// When somebody last asked about it.
    pub fn asked_at(&self, at: &Subject) -> Option<Timestamp> {
        self.find(at).map(|look| look.asked)
    }

    /// `wanted` is all that the page shows.
    pub fn ask(&mut self, number: u64, at: Subject, wanted: &[Subject], now: Timestamp) {
        // The engine answers only the last one.
        self.forget_question();
        let old = self.known.iter().position(|look| look.at == at);
        let old = old.map(|index| self.known.remove(index));
        let look = Look {
            at: at.clone(),
            asked: now,
            content: None,
            names: OnceCell::new(),
            problem: None,
        };
        self.known.push(Look {
            asked: now,
            ..old.unwrap_or(look)
        });
        self.drop_old(wanted);
        self.drop_logs();
        self.open = Some((number, at));
    }

    /// Only the newest stay, and what the page shows: it would be asked for again at once.
    /// So would the last report and the last slides on the way back to them, and that takes
    /// long.
    fn drop_old(&mut self, wanted: &[Subject]) {
        let mut extra = self.known.len().saturating_sub(KEPT);
        let last = |is_it: fn(&Subject) -> bool| {
            let mut looks = self.known.iter().filter(|look| is_it(&look.at));
            looks.next_back().map(|look| look.at.clone())
        };
        let last = [last(is_report), last(is_for_slides)];
        self.known.retain(|look| {
            let is_last = last.iter().flatten().any(|at| *at == look.at);
            let stays = wanted.contains(&look.at) || is_last;
            let goes = extra > 0 && !stays;
            extra -= usize::from(goes);
            !goes
        });
    }

    /// Only the newest logs stay.
    fn drop_logs(&mut self) {
        let is_log = |look: &Look| matches!(look.at, Subject::Log { .. });
        let logs = self.known.iter().filter(|look| is_log(look)).count();
        let mut extra = logs.saturating_sub(KEPT_LOGS);
        self.known.retain(|look| {
            let goes = extra > 0 && is_log(look);
            extra -= usize::from(goes);
            !goes
        });
    }

    pub fn waits_for(&self, number: u64) -> bool {
        self.open.as_ref().is_some_and(|(open, _)| *open == number)
    }

    /// What the question on its way is about.
    pub fn awaited(&self) -> Option<&Subject> {
        self.open.as_ref().map(|(_, at)| at)
    }

    /// Takes the answer to the last question and says whether something reads
    /// differently now. Any other answer is too old.
    pub fn answer(&mut self, number: u64, answer: Result<Box<Content>, String>) -> bool {
        let Some((_, at)) = self.open.take_if(|(open, _)| *open == number) else {
            return false;
        };
        let Some(look) = self.known.iter_mut().find(|look| look.at == at) else {
            return false;
        };
        match answer {
            Ok(content) => {
                let had_problem = look.problem.take().is_some();
                let is_same = matches!(&look.content, Some((old, _)) if *old == content);
                look.content = Some((content, look.asked));
                if !is_same {
                    look.names = OnceCell::new();
                }
                had_problem || !is_same
            }
            Err(why) => {
                let problem = Some(clean(&why));
                let is_new = look.problem != problem;
                look.problem = problem;
                is_new
            }
        }
    }

    /// Whether the last question about one of these brought nothing.
    pub fn has_failed(&self, wanted: &[Subject]) -> bool {
        let failed = |at| self.find(at).is_some_and(|look| look.problem.is_some());
        wanted.iter().any(failed)
    }

    /// The user doesn't want to wait for the next try of what failed.
    pub fn retry(&mut self) {
        let failed = self.known.iter_mut().filter(|look| look.problem.is_some());
        failed.for_each(|look| look.asked = Timestamp::UNIX_EPOCH);
    }

    /// Something was done about it, so what is here is old, and so is an answer that is on
    /// its way.
    pub fn read_again(&mut self, at: &Subject) {
        if self.awaited() == Some(at) {
            self.forget_question();
        }
        if let Some(look) = self.known.iter_mut().find(|look| look.at == *at) {
            look.asked = Timestamp::UNIX_EPOCH;
        }
    }

    /// Nobody will answer any more, so the next question is due at once.
    pub fn forget_question(&mut self) {
        if let Some((_, at)) = self.open.take() {
            self.known
                .retain(|look| look.at != at || look.content.is_some());
            // It isn't due by itself.
            if is_read_on_wish(&at) {
                self.read_again(&at);
            }
        }
    }

    fn find(&self, at: &Subject) -> Option<&Look> {
        self.known.iter().find(|look| look.at == *at)
    }

    fn content(&self, at: &Subject) -> Option<&Content> {
        let (content, _) = self.find(at)?.content.as_ref()?;
        Some(content)
    }

    pub fn changes(&self, pr: &PrId) -> Option<&Changes> {
        match self.content(&Subject::Changes(pr.clone()))? {
            Content::Changes(changes) => Some(changes),
            _ => None,
        }
    }

    /// `Some(None)` if there is no such folder.
    pub fn folder(&self, owner: FolderOwner) -> Option<Option<&FolderChanges>> {
        match self.content(&Subject::FolderChanges(owner))? {
            Content::FolderChanges(found) => Some(found.as_deref()),
            _ => None,
        }
    }

    pub fn since(&self, at: &Subject) -> Option<&Since> {
        match self.content(at)? {
            Content::Since(since) => Some(since),
            _ => None,
        }
    }

    pub fn talk(&self, pr: &PrId) -> Option<&Talk> {
        match self.content(&Subject::Talk(pr.clone()))? {
            Content::Talk(talk) => Some(talk),
            _ => None,
        }
    }

    /// `None` also if nobody has asked an AI.
    pub fn hints(&self, pr: &PrId) -> Option<&KnownHints> {
        match self.content(&Subject::Hints(pr.clone()))? {
            Content::Hints(known) => known.as_deref(),
            _ => None,
        }
    }

    /// `None` also if nobody has asked an AI.
    pub fn split(&self, pr: &PrId) -> Option<&KnownSplit> {
        match self.content(&Subject::Split(pr.clone()))? {
            Content::Split(known) => known.as_deref(),
            _ => None,
        }
    }

    /// `None` also if nobody has asked an AI.
    pub fn replies(&self, pr: &PrId) -> Option<&KnownReplies> {
        match self.content(&Subject::Replies(pr.clone()))? {
            Content::Replies(known) => known.as_deref(),
            _ => None,
        }
    }

    /// The same talk, to see what this user has answered there.
    pub fn posted<'a>(&'a self, pr: &PrId, me: Option<&'a Person>) -> Option<Posted<'a>> {
        let talk = self.talk(pr)?;
        let names = &self.find(&Subject::Talk(pr.clone()))?.names;
        Some(Posted {
            talk,
            names: names.get_or_init(|| Names::of(talk)),
            me,
        })
    }

    pub fn failure(&self, run: &Run) -> Option<&Failure> {
        match self.content(&failure_of(run))? {
            Content::Failure(failure) => Some(failure),
            _ => None,
        }
    }

    /// What the run waits for, unless GitHub has another attempt of it by now.
    pub fn deployments(&self, run: &Run) -> Option<&Deployments> {
        match self.content(&deployments_of(run))? {
            Content::Deployments(found) => {
                let is_same = (found.attempt, &found.head) == (run.attempt, &run.head);
                is_same.then_some(found)
            }
            _ => None,
        }
    }

    pub fn log(&self, at: &Subject) -> Option<&Log> {
        match self.content(at)? {
            Content::Log(log) => Some(log),
            _ => None,
        }
    }

    pub fn work(&self, work: WorkId) -> Option<&WorkPage> {
        match self.content(&Subject::Work(work))? {
            Content::Work(page) => Some(page),
            _ => None,
        }
    }

    pub fn proofs(&self, work: WorkId) -> Option<&ProofPage> {
        match self.content(&Subject::Proofs(work))? {
            Content::Proofs(page) => Some(page),
            _ => None,
        }
    }

    pub fn proof(&self, at: &Subject) -> Option<&ProofFile> {
        match self.content(at)? {
            Content::Proof(file) => Some(file),
            _ => None,
        }
    }

    pub fn report(&self, at: &Subject) -> Option<&Report> {
        match self.content(at)? {
            Content::Report(report) => Some(report),
            _ => None,
        }
    }

    pub fn noticed(&self) -> Option<&NoticedPage> {
        match self.content(&Subject::Noticed)? {
            Content::Noticed(page) => Some(page),
            _ => None,
        }
    }

    pub fn numbers(&self, at: &Subject) -> Option<&NumbersPage> {
        match self.content(at)? {
            Content::Numbers(page) => Some(page),
            _ => None,
        }
    }

    pub fn put_aside(&self) -> Option<&AsideList> {
        match self.content(&Subject::PutAside)? {
            Content::PutAside(list) => Some(list),
            _ => None,
        }
    }

    pub fn only_aside(&self, id: &AsideId) -> Option<&OnlyAside> {
        match self.content(&Subject::OnlyAside(id.clone()))? {
            Content::OnlyAside(only) => Some(only),
            _ => None,
        }
    }

    /// `None` also if the work folder isn't there.
    pub fn merge_folder(&self, at: &MergeAt) -> Option<&MergeFolder> {
        match self.content(&Subject::HalfMerge(at.clone()))? {
            Content::HalfMerge(folder) => folder.as_deref(),
            _ => None,
        }
    }

    /// The names of those in the settings.
    pub fn repos(&self) -> Option<&[String]> {
        match self.content(&Subject::Repos)? {
            Content::Repos(names) => Some(names),
            _ => None,
        }
    }

    /// What an AI suggests for this repo, and what the user made of it.
    pub fn rules(&self, repo: &str) -> Option<&RulesPage> {
        match self.content(&Subject::Rules(repo.into()))? {
            Content::Rules(page) => Some(page),
            _ => None,
        }
    }

    /// What slides can be about.
    pub fn material(&self, at: &Subject) -> Option<&DemoMaterial> {
        match self.content(at)? {
            Content::Slides(material) => Some(material),
            _ => None,
        }
    }

    pub fn repo(&self, name: &str) -> Option<&RepoPage> {
        match self.content(&Subject::Repo(name.into()))? {
            Content::Repo(page) => Some(page),
            _ => None,
        }
    }

    /// Why the last question brought nothing.
    pub fn problem(&self, at: &Subject) -> Option<&str> {
        self.find(at)?.problem.as_deref()
    }

    /// What was done with another login is nobody's business now.
    pub fn forget_reports(&mut self) {
        self.open.take_if(|(_, at)| is_read_on_wish(at));
        self.known.retain(|look| !is_read_on_wish(&look.at));
    }

    /// When the content was asked for that is here.
    pub fn read_at(&self, at: &Subject) -> Option<Timestamp> {
        let (_, read) = self.find(at)?.content.as_ref()?;
        Some(*read)
    }

    /// What to say about its state: that it comes, or why it is old or missing.
    pub fn state(&self, at: &Subject, now: Timestamp, theme: Theme) -> Option<(String, Style)> {
        let look = self.find(at);
        let content = look.and_then(|look| look.content.as_ref());
        let problem = look.and_then(|look| look.problem.as_ref());
        match (content, problem) {
            (Some(_), None) => None,
            (None, None) => Some((LOADING.into(), theme.dim())),
            (None, Some(why)) => Some((format!("{LOOK} {why}"), theme.warning())),
            (Some((_, from)), Some(why)) => {
                let age = match age(now, *from).as_str() {
                    "now" => "just now".into(),
                    age => format!("{age} ago"),
                };
                Some((format!("{LOOK} This is from {age}. {why}"), theme.warning()))
            }
        }
    }

    /// The same for what takes long and comes only if the user asks for it, as long as nothing
    /// of it is here. The texts say that it comes, and that it isn't here.
    pub fn state_of_awaited(
        &self,
        at: &Subject,
        now: Timestamp,
        theme: Theme,
        [coming, not_here]: [&str; 2],
    ) -> (String, Style) {
        let is_coming = self.awaited() == Some(at);
        let text = if is_coming { coming } else { not_here };
        let failed = self.has_failed(slice::from_ref(at));
        let why = self.state(at, now, theme).filter(|_| failed);
        why.unwrap_or((text.into(), theme.dim()))
    }
}

pub fn failure_of(run: &Run) -> Subject {
    Subject::Failure {
        repo: run.repo.clone(),
        run: run.id,
        attempt: run.attempt,
    }
}

pub fn deployments_of(run: &Run) -> Subject {
    Subject::Deployments {
        repo: run.repo.clone(),
        run: run.id,
    }
}

/// The reason why a job failed, in a few lines.
#[derive(Debug, PartialEq, Eq)]
pub struct Reason {
    pub title: String,
    /// The file and the line.
    pub place: Option<String>,
    pub lines: Vec<String>,
    /// How many lines come before these, if they are only the last ones of a log
    /// because nobody found a message in it.
    pub before: Option<u64>,
    /// Why something is missing.
    pub notes: Vec<String>,
}

/// Why each job failed, as far as anyone looked. The first one is mostly the
/// reason for the others.
pub fn reasons(failure: &Failure) -> Vec<Reason> {
    let alone = |text: &str| Reason {
        title: "Why it failed".into(),
        place: None,
        lines: vec![text.into()],
        before: None,
        notes: Vec::new(),
    };
    if failure.is_workflow_broken {
        return vec![alone(BROKEN)];
    }
    if failure.jobs.is_empty() && !failure.is_running() {
        return vec![alone(NO_FAILED_JOB)];
    }
    failure.jobs.iter().filter_map(reason).collect()
}

/// What to know about jobs that nobody read.
pub fn missing_jobs(failure: &Failure) -> Option<&'static str> {
    Some(match failure.missing? {
        NoJobs::Failed => {
            "GitHub didn't send all jobs, so another one may have failed first. \
             cruisectl tries it again."
        }
        NoJobs::TooMany => {
            "This run has too many jobs to read all of them, so another one may have \
             failed first. Open it on GitHub."
        }
    })
}

/// `None` if nobody looked for one.
fn reason(job: &FailedJob) -> Option<Reason> {
    let name = clean(&job.name);
    let log = &job.log;
    let of_log = log.missing.as_ref().map(|missing| match missing {
        NoLog::Gone => format!("The log of {name} is no longer available."),
        NoLog::StillRunning => format!("{name} still runs, so its log is not complete yet."),
        NoLog::TooLarge => {
            format!("The log of {name} is too large to read all of it. Open it on GitHub.")
        }
        NoLog::Failed => {
            format!("The log of {name} could not be read. cruisectl tries it again.")
        }
        NoLog::Refused(why) => format!("The log of {name} can't be read. {}", clean(why)),
    });
    let is_empty = job.finding.is_none() && log.is_empty();
    let is_empty = is_empty.then(|| format!("The log of {name} is empty."));
    let lacks_notes = job.lacks_notes.then(|| NO_NOTES.into());
    let notes: Vec<String> = [of_log, is_empty, lacks_notes]
        .into_iter()
        .flatten()
        .collect();
    let (title, place, lines) = match &job.finding {
        Some(finding) => {
            let why = if finding.is_sure {
                "Why"
            } else {
                "Probably why"
            };
            let title = format!("{why} {name} failed");
            let place = finding.place.as_ref().map(place);
            (title, place, finding.text.clone())
        }
        None => {
            let lines = log.lines.iter().filter(|_| !log.is_blank());
            let lines: Vec<String> = lines.map(|line| line.text.clone()).collect();
            let end = if lines.is_empty() {
                "Log"
            } else {
                "End of the log"
            };
            (format!("{end} of {name}"), None, lines)
        }
    };
    (!lines.is_empty() || !notes.is_empty()).then(|| Reason {
        title,
        place,
        lines,
        before: job.finding.is_none().then(|| log.before.unwrap_or(0)),
        notes,
    })
}

pub fn place(place: &FilePlace) -> String {
    let path = clean(&place.path);
    match place.line {
        Some(line) => format!("{path}:{line}"),
        None => path,
    }
}

#[cfg(test)]
mod tests;
