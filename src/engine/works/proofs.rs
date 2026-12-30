//! What shows that each criterion of a story is met, for somebody who looks at it.
//!
//! The reviewer only proposes. What a proof is compared with comes from the commit, from
//! our own tests and from GitHub, and nothing of it is saved: a look later compares anew.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::Mutex as TurnMutex;
use tokio::task::spawn_blocking;
use tokio::time::{Instant, sleep_until, timeout, timeout_at};
use tokio_util::task::AbortOnDropHandle;

use super::agreed::Planned;
use super::findings::Findings;
use super::outside::{Failure, Folders};
use super::test_run::{Named, named};
use super::{GONE, Works};
use crate::agent::tests_in;
use crate::clean::{clean, clean_code};
use crate::domain::proof::{
    Answer, CiJob, CriterionId, HeadChecks, HeadTests, Opens, Proof, ProofFacts, ProofFile,
    ProofPage, ProofState, Proposal, RunBy, SeenCheck, SeenDispute, SeenProof, Target, TestEnd,
    TestResult, TestRun, WantedFiles, Why, Written, added_lines, proofs, test_results, verify,
};
use crate::domain::review::{AiFinding, Decision, FindingState, Reply, ReviewAnswer};
use crate::domain::weakened::Text;
use crate::domain::work::{Tree, Work, WorkId, WorkPlace};
use crate::domain::{Changes, Check, CheckState, Content, Pr, Row, Sha, Subject, newest};
use crate::ports::{GitHub, LOOK_LIMIT};
use crate::store::{Loaded, Note, NoteKind, SavedWork};

/// A large repo takes its time, and somebody waits.
const LONGEST_READ: Duration = Duration::from_secs(30);
/// So many logs are read for one look. The next look reads more.
const LOGS_AT_ONCE: usize = 3;
/// Of one commit. Each can have megabytes.
const MOST_LOGS: usize = 12;
/// A file of a proof has at most so many lines here, those around the proof.
const MOST_LINES: usize = 20_000;

const NO_REVIEW: &str = "Some of what the review has said can't be read any more.";
const NO_PROOF: &str = "Nobody knows any more where this proof is.";
const NO_CHECKS: &str = "cruisectl hasn't read all checks of this commit.";
const NOT_NAMED: &str = "The tests passed here, but their output doesn't say that this one did.";
const ONLY_DOTS: &str = "Python's unittest names each test only with -v, so add that to `test` in \
    the settings, or -v 2 for Django.";
const NOT_ALL_NAMED: &str = "The tests passed here, but not all of their names are known.";
const NOT_PASSED: &str = "The last run of the tests here didn't pass.";
const NO_COMMAND: &str = "The settings name no tests for this repo.";
const NOT_RUN: &str = "Nobody has run the tests of this commit here.";
const RUN_LOST: &str = "What the tests here said can't be read any more.";
const LOGS_COME: &str = "cruisectl is still reading the logs of CI.";
const MORE_LOGS: &str = "CI has more logs than cruisectl reads.";
const STILL_READS: &str = "cruisectl is still reading the commit.";
const MISTAKE: &str = "Something went wrong in cruisectl. Please report this.";
const CI_RUNS: &str = "CI still runs.";
/// So many jobs are named for one proof. The others are counted.
const MOST_NAMED: usize = 3;

/// The pause between two looks for a text for people.
const PAUSE: Duration = Duration::from_secs(5);
/// So often it tries to read the same thing.
const TRIES: u32 = 3;

/// Where proofs are looked for.
#[derive(Clone)]
pub(super) struct Eyes {
    pub folders: Arc<dyn Folders>,
    pub github: Arc<dyn GitHub>,
}

/// What proofs are looked for, and what is known before.
pub(super) struct Wanted<'a> {
    pub work: &'a Work,
    /// The commit that the proofs have to be about.
    pub head: Option<Sha>,
    pub pr: Option<&'a Pr>,
    pub criteria: Vec<CriterionId>,
    pub proposals: Vec<Proposal>,
    /// What our own tests said.
    pub runs: &'a Loaded<Note>,
}

/// What came out of one look.
struct Look {
    facts: ProofFacts,
    problems: Problems,
    proofs: Vec<Proof>,
}

/// What the engine knows without asking anybody.
#[derive(Clone, Default)]
pub struct Around {
    /// The pull request of the work, as it was read last.
    pub pr: Option<Pr>,
}

/// What was read for proofs, by its work. A page asks every few seconds.
#[derive(Default)]
pub(super) struct Memory(Mutex<HashMap<WorkId, Arc<TurnMutex<Known>>>>);

impl Memory {
    /// Forgets works that aren't there any more.
    fn of(&self, work: WorkId, works: &HashSet<WorkId>) -> Arc<TurnMutex<Known>> {
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        known.retain(|id, _| works.contains(id));
        known.entry(work).or_default().clone()
    }
}

/// All of it is about these proposals for one commit, and forgotten with them.
#[derive(Default)]
struct Known {
    head: Option<Sha>,
    proposals: Vec<Proposal>,
    /// A commit that GitHub had, the one that we had then, and whether it came before ours.
    older: Option<(Sha, Sha, bool)>,
    reading: Option<AbortOnDropHandle<Result<Commit, String>>>,
    commit: Option<Commit>,
    logs: HashMap<u64, ReadLog>,
    /// Whether another look will likely find more in the logs.
    waits_for_logs: bool,
}

/// What a commit says about the proposals.
struct Commit {
    tree: Tree,
    changes: Changes,
    tests: HeadTests,
}

struct ReadLog {
    /// How often nobody could read it to its end.
    failed: u32,
    /// Whether another question would bring nothing new.
    is_final: bool,
    /// `None` if nobody could read anything of it.
    said: Option<Said>,
}

/// What a log says about the proposed tests.
#[derive(Clone)]
struct Said {
    is_whole: bool,
    /// Whether it surely names a test that failed, be it another one.
    has_failure: bool,
    results: Vec<TestResult>,
}

/// What couldn't be read, each in a whole sentence.
#[derive(Default)]
struct Problems {
    commit: Option<String>,
    /// About the runs of the tests, here and in CI. It says why nobody has seen a test.
    runs: Vec<String>,
    /// About those that failed, and that nobody could read to their end.
    unread_failures: Vec<String>,
    /// What somebody has to know who sees that a test has passed all the same.
    beside: Vec<String>,
    /// Whether our tests of Python passed, but had no names.
    has_dots: bool,
}

impl Problems {
    fn add_run(&mut self, text: impl Into<String>) {
        let text = text.into();
        if !self.runs.contains(&text) {
            self.runs.push(text);
        }
    }

    fn add(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.beside.push(text.clone());
        self.add_run(text);
    }
}

/// The first of these sentences, and how many more there are.
fn some_of(sentences: &[String]) -> Option<String> {
    let shown = sentences.iter().take(MOST_NAMED);
    let shown = shown.map(String::as_str).collect::<Vec<_>>().join(" ");
    match sentences.len() {
        0 => None,
        count if count <= MOST_NAMED => Some(shown),
        count => Some(format!("{shown} There are {} more.", count - MOST_NAMED)),
    }
}

/// A job of CI that is over, and whose log can name tests.
struct Job {
    run: u64,
    id: u64,
    ci: CiJob,
    /// `None` if it ended well.
    failure: Option<How>,
}

/// How a job ended that can have a test that failed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    Failed,
    TookTooLong,
    WasCancelled,
}

impl How {
    fn of(state: CheckState) -> Option<Self> {
        match state {
            CheckState::Failed => Some(Self::Failed),
            CheckState::TimedOut => Some(Self::TookTooLong),
            CheckState::Cancelled => Some(Self::WasCancelled),
            _ => None,
        }
    }

    /// The start of a sentence about this job.
    fn about(self, check: &str) -> String {
        let how = match self {
            Self::Failed => "failed",
            Self::TookTooLong => "took too long",
            Self::WasCancelled => "was cancelled",
        };
        format!("The CI job \"{}\" {how}", clean(check))
    }
}

impl Works {
    /// The proof for each criterion of a work, as far as somebody can tell now. An error is
    /// for the user.
    pub async fn proofs(&self, id: WorkId, around: Around) -> Result<ProofPage, String> {
        let saved = self.saved(id)?;
        let work = &saved.work;
        let works = self.states().into_iter().map(|state| state.saved.work.id);
        let known = self.proofs.of(id, &works.collect());
        let mut known = known.lock().await;
        let outside = &self.hub.outside;
        let eyes = Eyes {
            folders: outside.folders.clone(),
            github: outside.github.clone(),
        };
        let (head, unsure) = known.head(&eyes, work, around.pr.as_ref()).await;
        let criteria = match outside.script.criteria(&saved).await {
            Ok(criteria) => criteria,
            Err(why) => {
                return Ok(ProofPage {
                    criteria: None,
                    commit: head,
                    unread: vec![clean(&why)],
                });
            }
        };
        let [findings, notes] = self.notes_for_proofs(id).await?;
        let findings = Findings::of(&findings, work);
        let review = findings.review();
        let answers = review.iter().flat_map(|review| &review.criteria);
        let proposals: Vec<Proposal> = answers.map(|answer| answer.proposal.clone()).collect();
        let wanted = Wanted {
            work,
            head: head.clone(),
            pr: around.pr.as_ref(),
            criteria: CriterionId::of_all(&criteria),
            proposals,
            runs: &notes,
        };
        let Look {
            facts,
            problems,
            proofs,
        } = known.look(&eyes, &wanted).await;

        let planned = Planned::of(&notes, &criteria);
        let is_lost = review.is_none() && !findings.is_review_whole;
        let nobody_knows = is_lost.then(|| NO_REVIEW.to_string()).or(unsure);
        let proofs = proofs.into_iter().zip(&criteria);
        let proofs = proofs.map(|(mut proof, text)| {
            let targets = shown_by(&proof, &wanted.proposals, &facts);
            let told = findings.told(&proof.criterion);
            let check = planned.beside(&saved, &proof.criterion, &targets, told);
            if nobody_knows.is_some() {
                proof.state = ProofState::Missing(Why::NotRead);
            }
            let known = || doubt(&proof, &facts, &problems);
            let doubt = nobody_knows.clone().or_else(known);
            seen(proof, text, doubt, check, review, &facts, &work.repo)
        });
        Ok(ProofPage {
            criteria: Some(proofs.collect()),
            commit: head,
            unread: (!findings.is_review_whole)
                .then(|| NO_REVIEW.into())
                .into_iter()
                .chain(planned.problem())
                .collect(),
        })
    }

    /// The file that shows that this criterion is met, as the reviewer has read it. An error
    /// is for the user.
    pub async fn proof_file(
        &self,
        id: WorkId,
        criterion: &CriterionId,
    ) -> Result<ProofFile, String> {
        let saved = self.saved(id)?;
        let [findings, _] = self.notes_for_proofs(id).await?;
        let findings = Findings::of(&findings, &saved.work);
        let mut answers = findings.review().into_iter().flat_map(|it| &it.criteria);
        let answer = answers.find(|answer| answer.proposal.criterion == *criterion);
        let proposal = &answer.ok_or(NO_PROOF)?.proposal;
        let (Target::Test { path, .. } | Target::Change { path, .. }) =
            proposal.target.as_ref().ok_or(NO_PROOF)?
        else {
            return Err(NO_PROOF.into());
        };
        let folders = &self.hub.outside.folders;
        let place = saved.work.place();
        let read = folders.text_at(&place, &proposal.commit, path);
        let read = timeout(LONGEST_READ, read).await;
        let text = read.unwrap_or_else(|_| Err(slow()));
        let text = text.map_err(|failure| unread(&failure))?;
        let (shown, commit) = (clean(path), proposal.commit.short());
        let text = match text {
            Some(Text::Whole(text)) => text,
            None => return Err(format!("The commit {commit} has no file {shown}.")),
            Some(Text::NotText(_)) => return Err(format!("{shown} is no text.")),
            Some(Text::Submodule(_)) => return Err(format!("{shown} is another repo.")),
            Some(Text::TooLarge(_) | Text::Link(_)) => {
                return Err(format!(
                    "{shown} can't be shown. It is too large, or a link that leads elsewhere."
                ));
            }
        };
        let proposal = proposal.clone();
        let file = spawn_blocking(move || file(&proposal, &text)).await;
        file.map_err(|_| NO_PROOF.to_string())?
            .ok_or_else(|| NO_PROOF.into())
    }

    pub(in crate::engine) fn place_of(&self, id: WorkId) -> Result<WorkPlace, String> {
        Ok(self.saved(id)?.work.place())
    }

    pub(super) fn saved(&self, id: WorkId) -> Result<SavedWork, String> {
        let mut states = self.states().into_iter();
        let state = states.find(|state| state.saved.work.id == id);
        Ok(state.ok_or(GONE)?.saved)
    }

    /// What reviews have found, and what our tests said.
    async fn notes_for_proofs(&self, id: WorkId) -> Result<[Loaded<Note>; 2], String> {
        let book = &self.hub.outside.book;
        let findings = book.notes(NoteKind::Finding, id).await;
        let proofs = book.notes(NoteKind::Proof, id).await;
        let [findings, proofs] =
            [findings, proofs].map(|notes| notes.map_err(|error| error.to_string()));
        Ok([findings?, proofs?])
    }
}

/// The newest commit of the work that we know, and the one on GitHub if it is none of ours.
fn heads<'a>(work: &'a Work, pr: Option<&'a Pr>) -> (Option<&'a Sha>, Option<&'a Sha>) {
    let ours = [work.head.as_ref(), work.pushed.as_ref()];
    let theirs = pr.map(|pr| &pr.head);
    let theirs = theirs.filter(|head| !head.0.is_empty() && !ours.contains(&Some(head)));
    (ours[0].or(ours[1]), theirs)
}

/// `None` as long as there may be some that nobody has read.
fn checks(head: Option<&Sha>, pr: Option<&Pr>) -> Option<HeadChecks> {
    let pr = pr.filter(|pr| Some(&pr.head) == head && !pr.clean.hides_checks())?;
    Some(HeadChecks {
        commit: pr.head.clone(),
        all: pr.checks.clone(),
    })
}

/// Whether it only lacks a run in which the test passed.
fn lacks_run(proof: &Proof, facts: &ProofFacts) -> bool {
    let is_open = matches!(
        proof.state,
        ProofState::Missing(Why::NotSeen | Why::NotRead | Why::SeveralTests | Why::Skipped)
    );
    let (Some(tests), Some(Target::Test { path, name })) = (&facts.tests, &proof.target) else {
        return false;
    };
    let name = tests.own_name(path, name);
    let mut found = tests.found.iter().filter(|test| !test.is_skipped);
    is_open && found.any(|test| test.path == *path && test.name == name)
}

/// All that can be told about these proofs now, for a text that nobody reads again soon. So it
/// waits for what GitHub or the disk will have in a moment, but not past `end`.
pub(super) async fn proofs_for_text(eyes: &Eyes, wanted: &Wanted<'_>, end: Instant) -> Vec<Proof> {
    let mut known = Known::default();
    let mut last = None;
    let mut unread = 0;
    loop {
        let Ok(look) = timeout_at(end, known.look(eyes, wanted)).await else {
            return last.unwrap_or_else(|| known.proofs_without_ci(wanted));
        };
        unread += u32::from(look.problems.commit.is_some());
        let waits_for_commit = look.problems.commit.is_some() && unread < TRIES;
        if !(waits_for_commit || known.waits_for_logs) {
            return look.proofs;
        }
        last = Some(look.proofs);
        sleep_until(end.min(Instant::now() + PAUSE)).await;
    }
}

impl Known {
    /// Compares the proposals with all that can be read now.
    async fn look(&mut self, eyes: &Eyes, wanted: &Wanted<'_>) -> Look {
        let Wanted {
            head, proposals, ..
        } = wanted;
        self.is_about(head.as_ref(), proposals);
        let mut problems = self.read_commit(eyes, &wanted.work.place()).await;
        let mut facts = self.facts(wanted);
        facts.has_all_runs = self.add_own_run(&mut facts, wanted.runs, &mut problems);
        let is_shown = proofs(proposals, &facts);
        let is_shown = !is_shown.iter().any(|proof| lacks_run(proof, &facts));
        self.add_ci(eyes, &wanted.work.repo, is_shown, &mut facts, &mut problems)
            .await;
        Look {
            proofs: proofs(proposals, &facts),
            facts,
            problems,
        }
    }

    /// What is known without any run of the tests.
    fn facts(&self, wanted: &Wanted<'_>) -> ProofFacts {
        let commit = self.commit.as_ref();
        ProofFacts {
            head: wanted.head.clone().unwrap_or_else(|| Sha(String::new())),
            criteria: wanted.criteria.clone(),
            tests: commit.map(|commit| commit.tests.clone()),
            runs: Vec::new(),
            has_all_runs: false,
            has_unread_failure: false,
            changes: commit.map(|commit| commit.changes.clone()),
            checks: checks(wanted.head.as_ref(), wanted.pr),
        }
    }

    /// As if no log of CI could be read. Each can have a test that failed.
    fn proofs_without_ci(&self, wanted: &Wanted<'_>) -> Vec<Proof> {
        let facts = ProofFacts {
            has_unread_failure: true,
            ..self.facts(wanted)
        };
        proofs(&wanted.proposals, &facts)
    }

    /// The commit that proofs have to be about, and why that isn't sure. Of a commit of
    /// somebody else, nobody has proven anything yet. But GitHub can still show the one from
    /// before our last push.
    async fn head(
        &mut self,
        eyes: &Eyes,
        work: &Work,
        pr: Option<&Pr>,
    ) -> (Option<Sha>, Option<String>) {
        let (ours, theirs) = heads(work, pr);
        let (Some(ours), Some(theirs)) = (ours, theirs) else {
            return (theirs.or(ours).cloned(), None);
        };
        let known = self.older.as_ref();
        let known = known.filter(|(old, new, _)| old == theirs && new == ours);
        let is_older = if let Some((.., is_older)) = known {
            Ok(*is_older)
        } else {
            let place = work.place();
            let asked = eyes.folders.is_before(&place, theirs, ours);
            let asked = timeout(LONGEST_READ, asked).await;
            asked.unwrap_or_else(|_| Err(slow()))
        };
        match is_older {
            Ok(is_older) => {
                self.older = Some((theirs.clone(), ours.clone(), is_older));
                let head = if is_older { ours } else { theirs };
                (Some(head.clone()), None)
            }
            Err(failure) => {
                let why = clean(&failure.why);
                let why = format!("Nobody can tell which one is the newest commit: {why}.");
                (Some(theirs.clone()), Some(why))
            }
        }
    }

    fn is_about(&mut self, head: Option<&Sha>, proposals: &[Proposal]) {
        if self.head.as_ref() != head || self.proposals != proposals {
            *self = Self {
                older: self.older.take(),
                head: head.cloned(),
                proposals: proposals.to_vec(),
                ..Self::default()
            };
        }
    }

    /// The targets that the commit has to show.
    fn targets(&self) -> Vec<&Target> {
        let is_open =
            |it: &&Proposal| it.answer == Answer::Met && Some(&it.commit) == self.head.as_ref();
        let proposals = self.proposals.iter().filter(is_open);
        proposals.filter_map(|it| it.target.as_ref()).collect()
    }

    /// Waits for what the commit says. The reading goes on when nobody waits any more, so
    /// that a later look finds more. What fails is tried again then.
    async fn read_commit(&mut self, eyes: &Eyes, place: &WorkPlace) -> Problems {
        let mut problems = Problems::default();
        let targets = self.targets();
        if self.commit.is_some() || targets.iter().all(|it| matches!(it, Target::Check { .. })) {
            return problems;
        }
        let Some(head) = self.head.clone() else {
            return problems;
        };
        let reading = self.reading.get_or_insert_with(|| {
            let (eyes, place) = (eyes.clone(), place.clone());
            let read = read_commit(eyes, place, head, self.proposals.clone());
            AbortOnDropHandle::new(tokio::spawn(read))
        });
        let read = timeout(LONGEST_READ, reading).await;
        let read = match read {
            Err(_) => Err(STILL_READS.into()),
            Ok(read) => {
                self.reading = None;
                read.unwrap_or_else(|_| Err(MISTAKE.into()))
            }
        };
        match read {
            Ok(commit) => self.commit = Some(commit),
            Err(why) => problems.commit = Some(why),
        }
        problems
    }

    /// What our own tests say about these files. Returns whether all that they said is
    /// known.
    fn add_own_run(
        &self,
        facts: &mut ProofFacts,
        notes: &Loaded<Note>,
        problems: &mut Problems,
    ) -> bool {
        let Some(commit) = &self.commit else {
            return false;
        };
        let (has_passed, tests, is_whole, has_dots) = match named(notes, &commit.tree) {
            Named::Ran {
                has_passed,
                tests,
                is_whole,
                has_dots,
            } => (has_passed, tests, is_whole, has_dots),
            other => {
                let why = match other {
                    Named::NoCommand => NO_COMMAND,
                    Named::Unread => RUN_LOST,
                    Named::NotRun | Named::Ran { .. } => NOT_RUN,
                };
                problems.add_run(why);
                return other != Named::Unread;
            }
        };
        let mut results = test_results(&tests, &commit.tests);
        if has_passed {
            let why = if is_whole { NOT_NAMED } else { NOT_ALL_NAMED };
            problems.add_run(why);
            problems.has_dots = has_dots;
        } else {
            problems.add(NOT_PASSED);
            // The others say nothing, since the run may have ended early.
            results.retain(|result| result.end == TestEnd::Failed);
            if results.is_empty() {
                return true;
            }
        }
        facts.runs.push(TestRun {
            commit: facts.head.clone(),
            by: RunBy::Us,
            is_whole: has_passed && is_whole,
            results,
        });
        true
    }

    /// Looks for the tests in the logs of CI, first in those of jobs that failed: they can
    /// speak against a proof. If our own run shows all of them, the others say nothing new.
    async fn add_ci(
        &mut self,
        eyes: &Eyes,
        repo: &str,
        is_shown: bool,
        facts: &mut ProofFacts,
        problems: &mut Problems,
    ) {
        self.waits_for_logs = false;
        let tests = self.commit.as_ref().map(|commit| commit.tests.clone());
        let Some(tests) = tests.filter(|tests| !tests.found.is_empty()) else {
            return;
        };
        let Some(checks) = &facts.checks else {
            problems.add(NO_CHECKS);
            facts.has_all_runs = false;
            return;
        };
        let all = newest(checks.all.clone());
        let mut jobs = Vec::new();
        for check in &all {
            let failure = How::of(check.state);
            match (check.run.zip(check.job), failure) {
                (Some((run, id)), _) if failure.is_some() || check.state == CheckState::Passed => {
                    jobs.push(Job {
                        run,
                        id,
                        ci: CiJob {
                            check: check.name.clone(),
                            job: Some(id),
                            url: check.url.clone(),
                        },
                        failure,
                    });
                }
                (None, Some(how)) => {
                    let about = how.about(&check.name);
                    let why = format!("{about}, and it has no log that cruisectl can read.");
                    problems.unread_failures.push(why);
                }
                _ => {}
            }
        }
        if let Some(open) = unfinished(&all) {
            problems.add(open);
            facts.has_all_runs = false;
        }
        jobs.retain(|job| !is_shown || job.failure.is_some());
        jobs.sort_by_key(|job| job.failure.is_none());
        let left_out = jobs.split_off(jobs.len().min(MOST_LOGS));
        if !left_out.is_empty() {
            problems.add_run(MORE_LOGS);
            facts.has_all_runs = false;
        }
        for job in left_out {
            if let Some(how) = job.failure {
                let about = how.about(&job.ci.check);
                let why = format!("{about}, and CI has more logs than cruisectl reads.");
                problems.unread_failures.push(why);
            }
        }
        self.read_logs(eyes, repo, &jobs, &tests).await;
        for job in jobs {
            self.add_job(job, facts, problems);
        }
        facts.has_unread_failure = !problems.unread_failures.is_empty();
    }

    /// Reads some that nobody has read to their end.
    async fn read_logs(&mut self, eyes: &Eyes, repo: &str, jobs: &[Job], tests: &HeadTests) {
        let is_new = |job: &&Job| self.logs.get(&job.id).is_none_or(|log| !log.is_final);
        let mut new: Vec<&Job> = jobs.iter().filter(is_new).collect();
        new.sort_by_key(|job| self.logs.get(&job.id).map_or(0, |log| log.failed));
        for job in new.into_iter().take(LOGS_AT_ONCE) {
            let (is_final, said) = read_log(eyes, repo, job, tests).await;
            let log = self.logs.entry(job.id).or_insert(ReadLog {
                failed: 0,
                is_final,
                said: None,
            });
            log.failed += u32::from(!is_final);
            log.is_final = is_final;
            log.said = said.or(log.said.take());
        }
        let is_open = |log: &ReadLog| !log.is_final && log.failed < TRIES;
        let is_open = |job: &Job| self.logs.get(&job.id).is_none_or(is_open);
        self.waits_for_logs = jobs.iter().any(is_open);
    }

    /// Adds what the log of this job says, and what nobody could read of it.
    fn add_job(&self, job: Job, facts: &mut ProofFacts, problems: &mut Problems) {
        let log = self.logs.get(&job.id);
        let said = log.and_then(|log| log.said.as_ref());
        let is_whole = said.is_some_and(|said| said.is_whole);
        let name = clean(&job.ci.check);
        if let Some(how) = job.failure {
            let about = how.about(&job.ci.check);
            let unread = match (log, said) {
                (None, _) => Some("cruisectl is still reading its log"),
                (_, None) => Some("its log can't be read"),
                _ if !is_whole => Some("not all of its log could be read"),
                _ => None,
            };
            if let Some(why) = unread {
                problems
                    .unread_failures
                    .push(format!("{about}, and {why}."));
            } else if how != How::Failed {
                problems.add(format!(
                    "{about}, so nobody knows how all of its tests end."
                ));
            } else if said.is_some_and(|said| !said.has_failure) {
                let why = "and its log doesn't clearly name a test that failed";
                problems.add(format!("{about}, {why}."));
            }
        } else {
            match (log, said) {
                (None, _) => problems.add_run(LOGS_COME),
                (_, None) => problems.add_run(format!("The log of {name} can't be read.")),
                _ if !is_whole => {
                    problems.add_run(format!("Not all of the log of {name} could be read."));
                }
                _ => {}
            }
        }
        let Some(said) = said else {
            facts.has_all_runs = false;
            return;
        };
        facts.runs.push(TestRun {
            commit: facts.head.clone(),
            by: RunBy::Ci(job.ci),
            // One that was stopped didn't run to its end.
            is_whole: is_whole && matches!(job.failure, None | Some(How::Failed)),
            results: said.results.clone(),
        });
    }
}

/// What CI hasn't told yet, for the user.
fn unfinished(checks: &[Check]) -> Option<String> {
    let runs = |check: &Check| matches!(check.state, CheckState::Waiting | CheckState::Running);
    if checks.iter().any(runs) {
        return Some(CI_RUNS.into());
    }
    let says = checks.iter().filter_map(|check| {
        let name = clean(&check.name);
        match check.state {
            CheckState::StartupFailure => Some(format!("The CI job \"{name}\" couldn't start.")),
            CheckState::Stale | CheckState::Other | CheckState::ActionRequired => {
                Some(format!("Nobody knows how the CI job \"{name}\" ended."))
            }
            _ => None,
        }
    });
    some_of(&says.collect::<Vec<_>>())
}

async fn read_commit(
    eyes: Eyes,
    place: WorkPlace,
    head: Sha,
    proposals: Vec<Proposal>,
) -> Result<Commit, String> {
    let changed = eyes.folders.changed(&place, &head).await;
    let changed = changed.map_err(|failure| unread(&failure))?;
    let tests = eyes.folders.tests_at(&place, &head, &proposals).await;
    let tests = tests.map_err(|failure| unread(&failure))?;
    let compare = move || {
        let paths = proposals.iter().filter_map(|it| match &it.target {
            Some(Target::Change { path, .. }) => Some(&**path),
            _ => None,
        });
        let paths: Vec<&str> = paths.collect();
        added_lines(&head, &changed.files, &paths)
    };
    let changes = spawn_blocking(compare).await;
    Ok(Commit {
        tree: changed.tree,
        changes: changes.map_err(|_| MISTAKE)?,
        tests,
    })
}

/// Whether another look would bring nothing new, and what the log says about these tests.
/// `None` if nobody can read it now.
async fn read_log(eyes: &Eyes, repo: &str, job: &Job, tests: &HeadTests) -> (bool, Option<Said>) {
    let subject = Subject::Log {
        repo: repo.into(),
        run: job.run,
        job: job.id,
        step: None,
    };
    let read = timeout(LOOK_LIMIT, eyes.github.look(&subject)).await;
    let Ok(Ok(Content::Log(log))) = read else {
        return (false, None);
    };
    let tests = tests.clone();
    let read = move || {
        let ran = tests_in(log.lines.iter().map(|line| line.text.as_str()));
        // Just after the end of a job, GitHub often has none yet.
        let is_ready = log.is_final() || !log.lines.is_empty();
        let said = is_ready.then(|| Said {
            is_whole: log.missing.is_none() && log.before == Some(0) && !ran.is_cut,
            has_failure: ran.tests.iter().any(Written::is_failure),
            results: test_results(&ran.tests, &tests),
        });
        (log.is_final(), said)
    };
    spawn_blocking(read).await.unwrap_or((false, None))
}

/// Why nobody can tell more about a proof, or what stands against one that holds, for the
/// user.
fn doubt(proof: &Proof, facts: &ProofFacts, problems: &Problems) -> Option<String> {
    if matches!(proof.state, ProofState::Holds { .. }) {
        let is_test = matches!(proof.target, Some(Target::Test { .. }));
        return some_of(&problems.beside).filter(|_| is_test);
    }
    let ProofState::Missing(Why::NotRead | Why::NotSeen | Why::SeveralTests) = proof.state else {
        return None;
    };
    match proof.target.as_ref()? {
        Target::Change { path, .. } => {
            let path = clean(path);
            let known = problems.commit.clone();
            Some(
                known.unwrap_or_else(|| format!("{path} is too large or has no lines to compare.")),
            )
        }
        Target::Check { .. } => Some(NO_CHECKS.into()),
        Target::Test { path, name } => {
            if let Some(why) = &problems.commit {
                return Some(why.clone());
            }
            let tests = facts.tests.as_ref();
            let name = tests.map_or(name.as_str(), |tests| tests.own_name(path, name));
            let unread = facts.tests.iter().flat_map(|tests| &tests.unread);
            let mut unread = unread.filter(|it| it.name == name);
            if let Some(it) = unread.clone().find(|it| it.path == *path) {
                return Some(format!("In {}: {}.", clean(path), clean(it.why)));
            }
            if proof.state == ProofState::Missing(Why::SeveralTests) {
                let found = facts.tests.iter().flat_map(|tests| &tests.found);
                let mut found = found.filter(|it| it.name == name && it.path != *path);
                let other = found.next().map(|it| &it.path);
                let other = other.or_else(|| unread.next().map(|it| &it.path))?;
                return Some(format!("{} may have it too.", clean(other)));
            }
            // Our own run may have seen it, so nothing else is the reason then.
            some_of(&problems.unread_failures).or_else(|| {
                let has_dots = problems.has_dots && is_python(path);
                let runs = problems.runs.iter().map(String::as_str);
                let runs: Vec<_> = runs.chain(has_dots.then_some(ONLY_DOTS)).collect();
                Some(runs.join(" ")).filter(|text| !text.is_empty())
            })
        }
    }
}

fn is_python(path: &str) -> bool {
    Path::new(path).extension().is_some_and(|it| it == "py")
}

/// What to compare with the planned check: the target of this proof, and those that show the
/// criterion too, since the story can have it twice. If the reviewer doesn't say that it is met,
/// the target is the place of the fault and no proof.
fn shown_by<'a>(
    proof: &'a Proof,
    proposals: &'a [Proposal],
    facts: &ProofFacts,
) -> Vec<&'a Target> {
    let others = match &proof.state {
        ProofState::Old | ProofState::Missing(Why::NotMet | Why::Unsure) => return Vec::new(),
        ProofState::Missing(_) => &[],
        ProofState::Holds { .. } => proposals,
    };
    let others = others.iter().filter(|it| it.criterion == proof.criterion);
    let others = others.filter(|it| verify(it, facts).holds());
    let others = others.filter_map(|it| it.target.as_ref());
    proof.target.iter().chain(others).collect()
}

fn seen(
    proof: Proof,
    text: &str,
    doubt: Option<String>,
    check: Option<SeenCheck>,
    review: Option<&ReviewAnswer>,
    facts: &ProofFacts,
    repo: &str,
) -> SeenProof {
    let findings = review.into_iter().flat_map(|review| &review.findings);
    let findings = findings.filter(|one| one.criterion.as_ref() == Some(&proof.criterion));
    let mut disputes: Vec<SeenDispute> = findings.map(settlement).collect();
    for words in proof.disputes {
        let words = clean(&words);
        if !disputes.iter().any(|known| known.words == words) {
            disputes.push(SeenDispute {
                words,
                is_settled: false,
                how: STILL_OPEN.into(),
                reason: None,
            });
        }
    }
    let mut answers = review.into_iter().flat_map(|review| &review.criteria);
    let answer = answers.find(|answer| answer.proposal.criterion == proof.criterion);
    let words = answer.and_then(|answer| answer.words.as_ref());
    SeenProof {
        opens: opens(proof.target.as_ref(), facts, repo),
        criterion: proof.criterion,
        text: clean(text),
        target: proof.target.map(safe_target),
        state: safe_state(proof.state),
        words: words.map(|words| clean(words.as_str())),
        doubt,
        disputes,
        check,
    }
}

fn safe_target(target: Target) -> Target {
    match target {
        Target::Test { path, name } => Target::Test {
            path: clean(&path),
            name: clean(&name),
        },
        Target::Change { path, line } => Target::Change {
            path: clean(&path),
            line,
        },
        Target::Check { name } => Target::Check { name: clean(&name) },
    }
}

fn safe_state(state: ProofState) -> ProofState {
    use crate::domain::proof::Seen;
    let safe = |ci: CiJob| CiJob {
        check: clean(&ci.check),
        job: ci.job,
        url: ci.url.map(|url| clean(&url)),
    };
    match state {
        ProofState::Holds { where_seen } => ProofState::Holds {
            where_seen: match where_seen {
                Seen::Check(ci) => Seen::Check(safe(ci)),
                Seen::Test {
                    line,
                    by: RunBy::Ci(ci),
                } => Seen::Test {
                    line,
                    by: RunBy::Ci(safe(ci)),
                },
                other => other,
            },
        },
        other => other,
    }
}

fn opens(target: Option<&Target>, facts: &ProofFacts, repo: &str) -> Option<Opens> {
    let Target::Check { name } = target? else {
        return Some(Opens::File);
    };
    let checks = newest(facts.checks.as_ref()?.all.clone());
    let named = checks.iter().filter(|check| check.name == *name);
    // Of several, the one that the state is about: see `verify`.
    let check = named.min_by_key(|check| match check.state {
        CheckState::Failed
        | CheckState::TimedOut
        | CheckState::Cancelled
        | CheckState::ActionRequired
        | CheckState::StartupFailure => 0,
        CheckState::Skipped | CheckState::Neutral => 1,
        CheckState::Passed => 3,
        _ => 2,
    })?;
    let ((run, job), url) = (check.run.zip(check.job)?, &check.url);
    Some(Opens::Log {
        repo: repo.into(),
        run,
        job,
        url: url.as_ref().map(|url| clean(url)),
    })
}

const STILL_OPEN: &str = "It is still open.";

/// How far the user, the writer and the reviewer are with a finding. The word of the user
/// counts most.
fn settlement(finding: &AiFinding) -> SeenDispute {
    let (is_settled, how, reason) = match (&finding.decision, &finding.state) {
        (Some(Decision::Rejects(reason)), _) => (true, "You rejected it.".into(), Some(reason)),
        (_, FindingState::Gone { fixed }) => {
            let fixed = fixed.as_ref();
            let fixed = fixed.map(|commit| format!("Fixed in {}. ", commit.short()));
            let fixed = fixed.unwrap_or_default();
            let how = format!("{fixed}The reviewing agent doesn't see it any more.");
            (true, how, None)
        }
        (_, FindingState::Fixed(commit)) => {
            let commit = commit.short();
            let how = format!(
                "The agent that wrote the change says that {commit} fixes it. Nobody has checked \
                 that yet."
            );
            (false, how, None)
        }
        (Some(Decision::Wants), _) => (false, "You want it fixed.".into(), None),
        (None, FindingState::Open) => (false, STILL_OPEN.into(), None),
        (None, FindingState::Rejected { reason, reply }) => {
            let (is_settled, reviewer) = match reply {
                Reply::Agrees => (true, "and the reviewing one agrees"),
                Reply::No => (false, "but the reviewing one still sees it"),
                Reply::NotYet => (false, "and the reviewing one hasn't answered yet"),
            };
            let how = format!("The agent that wrote the change rejected it, {reviewer}.");
            (is_settled, how, Some(reason))
        }
    };
    SeenDispute {
        words: clean(finding.words.as_str()),
        is_settled,
        how,
        reason: reason.map(|reason| clean(reason.as_str())),
    }
}

/// `None` if the proposal is about no file.
fn file(proposal: &Proposal, text: &str) -> Option<ProofFile> {
    let (path, line) = match proposal.target.as_ref()? {
        Target::Change { path, line } => (path, Some(*line)),
        Target::Test { path, name } => {
            let paths = [path.clone()];
            let proposals = std::slice::from_ref(proposal);
            let mut wanted = WantedFiles::new(&proposal.commit, proposals, &paths);
            wanted.read(path, &Text::Whole(text.into()));
            (path, wanted.done().line_of(path, name))
        }
        Target::Check { .. } => return None,
    };
    let count = text.lines().count();
    let number = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
    let line = line.filter(|line| (1..=number(count)).contains(line));
    let at = line.map_or(0, |line| usize::try_from(line).unwrap_or(0));
    let last = count.saturating_sub(MOST_LINES);
    let before = at.saturating_sub(MOST_LINES / 2).min(last);
    let lines = text.lines().skip(before).take(MOST_LINES).map(shown);
    let lines: Vec<String> = lines.collect();
    Some(ProofFile {
        path: clean(path),
        commit: proposal.commit.clone(),
        line,
        before: number(before),
        after: number(count - before - lines.len()),
        lines,
    })
}

/// A line that is safe to show. A very long one is cut.
fn shown(line: &str) -> String {
    match line.char_indices().nth(Row::MOST) {
        Some((end, _)) => format!("{}…", clean_code(&line[..end])),
        None => clean_code(line),
    }
}

fn slow() -> Failure {
    Failure {
        why: "the disk takes too long".into(),
        again: true,
    }
}

fn unread(failure: &Failure) -> String {
    let why = clean(&failure.why);
    format!("Nobody could look into the commit: {why}.")
}

#[cfg(test)]
mod log_tests;
#[cfg(test)]
mod tests;
