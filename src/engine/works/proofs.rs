//! What shows that each criterion of a story is met, for somebody who looks at it.
//!
//! The reviewer only proposes. What a proof is compared with comes from the commit, from
//! our own tests and from GitHub, and nothing of it is saved: a look later compares anew.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::Mutex as TurnMutex;
use tokio::task::spawn_blocking;
use tokio::time::timeout;
use tokio_util::task::AbortOnDropHandle;

use super::findings::Findings;
use super::outside::{Failure, Outside};
use super::test_run::{Named, named};
use super::{GONE, Works};
use crate::agent::tests_in;
use crate::clean::{clean, clean_code};
use crate::domain::proof::{
    Answer, CiJob, CriterionId, HeadChecks, HeadTests, Opens, Proof, ProofFacts, ProofFile,
    ProofPage, ProofState, Proposal, RunBy, SeenDispute, SeenProof, Target, TestEnd, TestResult,
    TestRun, WantedFiles, Why, added_lines, proofs, test_results,
};
use crate::domain::review::{AiFinding, Decision, FindingState, Reply, ReviewAnswer};
use crate::domain::weakened::Text;
use crate::domain::work::{Tree, Work, WorkId, WorkPlace};
use crate::domain::{Changes, Check, CheckState, Content, Pr, Row, Sha, Subject, newest};
use crate::ports::LOOK_LIMIT;
use crate::store::{Loaded, Note, NoteKind, SavedWork};

/// A large repo takes its time, and somebody waits.
const LONGEST_READ: Duration = Duration::from_secs(30);
/// So many logs are read for one look. The next look reads more.
const LOGS_AT_ONCE: usize = 3;
/// Of one commit. Each can have megabytes.
const MOST_LOGS: usize = 12;
/// A file of a proof has at most so many lines here, those around the proof.
const MOST_LINES: usize = 20_000;

const NO_STORY: &str =
    "The story isn't on this board now, so nobody knows its acceptance criteria.";
const NO_REVIEW: &str = "Some of what the review has said can't be read any more.";
const NO_PROOF: &str = "Nobody knows any more where this proof is.";
const NO_CHECKS: &str = "cruisectl hasn't read all checks of this commit.";
const NOT_NAMED: &str = "The tests passed here, but their output doesn't name this one.";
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

/// What the engine knows without asking anybody.
#[derive(Clone, Default)]
pub struct Around {
    /// The criteria that the story has now, if it is known.
    pub criteria: Option<Vec<String>>,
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
    reading: Option<AbortOnDropHandle<Result<Commit, String>>>,
    commit: Option<Commit>,
    logs: HashMap<u64, ReadLog>,
}

/// What a commit says about the proposals.
struct Commit {
    tree: Tree,
    changes: Changes,
    tests: HeadTests,
}

struct ReadLog {
    /// How often nobody could read it.
    failed: u32,
    /// Whether all of it was read, and what it says. `None` if nobody could.
    said: Option<(bool, Vec<TestResult>)>,
}

/// What couldn't be read, each in a whole sentence.
#[derive(Default)]
struct Problems {
    commit: Option<String>,
    /// About the runs of the tests, here and in CI.
    runs: Vec<String>,
}

/// A job of CI that is over.
struct Job {
    run: u64,
    id: u64,
    ci: CiJob,
}

impl Works {
    /// The proof for each criterion of a work, as far as somebody can tell now. An error is
    /// for the user.
    pub async fn proofs(&self, id: WorkId, around: Around) -> Result<ProofPage, String> {
        let saved = self.saved(id)?;
        let work = &saved.work;
        let head = head(work, around.pr.as_ref());
        let Some(criteria) = &around.criteria else {
            return Ok(ProofPage {
                criteria: None,
                commit: head,
                unread: vec![NO_STORY.into()],
            });
        };
        let [findings, notes] = self.notes_for_proofs(id).await?;
        let findings = Findings::of(&findings, work);
        let review = findings.review();
        let answers = review.iter().flat_map(|review| &review.criteria);
        let proposals: Vec<Proposal> = answers.map(|answer| answer.proposal.clone()).collect();
        let works = self.states().into_iter().map(|state| state.saved.work.id);
        let known = self.proofs.of(id, &works.collect());
        let mut known = known.lock().await;
        known.is_about(head.as_ref(), &proposals);
        let mut facts = ProofFacts {
            head: head.clone().unwrap_or_else(|| Sha(String::new())),
            criteria: criteria.iter().map(|text| CriterionId::of(text)).collect(),
            tests: None,
            runs: Vec::new(),
            has_all_runs: false,
            changes: None,
            checks: checks(head.as_ref(), around.pr.as_ref()),
        };
        let outside = &self.hub.outside;
        let mut problems = known.read_commit(outside, &work.place()).await;
        if let Some(commit) = &known.commit {
            facts.tests = Some(commit.tests.clone());
            facts.changes = Some(commit.changes.clone());
        }
        facts.has_all_runs = known.add_own_run(&mut facts, &notes, &mut problems);
        let is_shown = proofs(&proposals, &facts);
        let is_shown = !is_shown.iter().any(|proof| lacks_run(proof, &facts));
        known
            .add_ci(outside, &work.repo, is_shown, &mut facts, &mut problems)
            .await;

        let is_lost = review.is_none() && !findings.is_complete;
        let proofs = proofs(&proposals, &facts).into_iter().zip(criteria);
        let proofs = proofs.map(|(mut proof, text)| {
            if is_lost {
                proof.state = ProofState::Missing(Why::NotRead);
            }
            let doubt = if is_lost {
                Some(NO_REVIEW.into())
            } else {
                doubt(&proof, &facts, &problems)
            };
            seen(proof, text, doubt, review, &facts, &work.repo)
        });
        Ok(ProofPage {
            criteria: Some(proofs.collect()),
            commit: head,
            unread: (!findings.is_complete)
                .then(|| NO_REVIEW.into())
                .into_iter()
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
        let (shown, commit) = (clean(path), short(&proposal.commit));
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

    fn saved(&self, id: WorkId) -> Result<SavedWork, String> {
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

/// The commit that proofs have to be about. Of a commit on GitHub that isn't from here,
/// nobody has proven anything yet.
fn head(work: &Work, pr: Option<&Pr>) -> Option<Sha> {
    let ours = [work.head.as_ref(), work.pushed.as_ref()];
    let theirs = pr.map(|pr| &pr.head);
    let theirs = theirs.filter(|head| !head.0.is_empty() && !ours.contains(&Some(head)));
    theirs.or(ours[0]).or(ours[1]).cloned()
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
    let found = facts.tests.iter().flat_map(|tests| &tests.found);
    let mut found = found.filter(|test| !test.is_skipped);
    is_open
        && matches!(&proof.target, Some(Target::Test { path, name })
            if found.any(|test| test.path == *path && test.name == *name))
}

impl Known {
    fn is_about(&mut self, head: Option<&Sha>, proposals: &[Proposal]) {
        if self.head.as_ref() != head || self.proposals != proposals {
            *self = Self {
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
    async fn read_commit(&mut self, outside: &Outside, place: &WorkPlace) -> Problems {
        let mut problems = Problems::default();
        let targets = self.targets();
        if self.commit.is_some() || targets.iter().all(|it| matches!(it, Target::Check { .. })) {
            return problems;
        }
        let Some(head) = self.head.clone() else {
            return problems;
        };
        let reading = self.reading.get_or_insert_with(|| {
            let (outside, place) = (outside.clone(), place.clone());
            let read = read_commit(outside, place, head, self.proposals.clone());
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
        let (names, skipped) = match named(notes, &commit.tree) {
            Named::Passed { names, skipped } => (names, skipped),
            other => {
                problems.runs.push(
                    match other {
                        Named::Failed => NOT_PASSED,
                        Named::NoCommand => NO_COMMAND,
                        Named::Unread => RUN_LOST,
                        Named::NotRun | Named::Passed { .. } => NOT_RUN,
                    }
                    .into(),
                );
                return other != Named::Unread;
            }
        };
        let is_whole = skipped.is_some();
        problems
            .runs
            .push(if is_whole { NOT_NAMED } else { NOT_ALL_NAMED }.into());
        let passed = names.iter().map(|name| (&**name, TestEnd::Passed));
        let skipped = skipped.iter().flatten();
        let skipped = skipped.map(|name| (&**name, TestEnd::Skipped));
        facts.runs.push(TestRun {
            commit: facts.head.clone(),
            by: RunBy::Us,
            is_whole,
            results: test_results(passed.chain(skipped), &commit.tests),
        });
        true
    }

    /// Looks for the tests in the logs of CI. If our own run shows all of them, only those
    /// of failed jobs are read, which could speak against it.
    async fn add_ci(
        &mut self,
        outside: &Outside,
        repo: &str,
        is_shown: bool,
        facts: &mut ProofFacts,
        problems: &mut Problems,
    ) {
        let tests = self.commit.as_ref().map(|commit| commit.tests.clone());
        let Some(tests) = tests.filter(|tests| !tests.found.is_empty()) else {
            return;
        };
        let Some(checks) = &facts.checks else {
            problems.runs.push(NO_CHECKS.into());
            facts.has_all_runs = false;
            return;
        };
        let all = newest(checks.all.clone());
        let runs = |check: &Check| matches!(check.state, CheckState::Waiting | CheckState::Running);
        if all.iter().any(runs) {
            problems.runs.push(CI_RUNS.into());
            facts.has_all_runs = false;
        }
        let mut jobs: Vec<Job> = all
            .iter()
            .filter_map(|check| job(check, is_shown))
            .collect();
        if jobs.len() > MOST_LOGS {
            jobs.truncate(MOST_LOGS);
            problems.runs.push(MORE_LOGS.into());
            facts.has_all_runs = false;
        }
        let is_new = |job: &&Job| self.logs.get(&job.id).is_none_or(|log| log.said.is_none());
        let mut new: Vec<&Job> = jobs.iter().filter(is_new).collect();
        new.sort_by_key(|job| self.logs.get(&job.id).map_or(0, |log| log.failed));
        for job in new.into_iter().take(LOGS_AT_ONCE) {
            let said = read_log(outside, repo, job, &tests).await;
            let log = self.logs.entry(job.id).or_insert(ReadLog {
                failed: 0,
                said: None,
            });
            log.failed += u32::from(said.is_none());
            log.said = said;
        }
        let mut is_coming = false;
        for job in jobs {
            let name = clean(&job.ci.check);
            match self.logs.get(&job.id) {
                Some(ReadLog {
                    said: Some((is_whole, results)),
                    ..
                }) => {
                    if !is_whole {
                        let note = format!("Not all of the log of {name} could be read.");
                        problems.runs.push(note);
                    }
                    facts.runs.push(TestRun {
                        commit: facts.head.clone(),
                        by: RunBy::Ci(job.ci),
                        is_whole: *is_whole,
                        results: results.clone(),
                    });
                }
                Some(_) => {
                    problems
                        .runs
                        .push(format!("The log of {name} can't be read."));
                    facts.has_all_runs = false;
                }
                None => {
                    is_coming = true;
                    facts.has_all_runs = false;
                }
            }
        }
        problems.runs.extend(is_coming.then(|| LOGS_COME.into()));
    }
}

async fn read_commit(
    outside: Outside,
    place: WorkPlace,
    head: Sha,
    proposals: Vec<Proposal>,
) -> Result<Commit, String> {
    let changed = outside.folders.changed(&place, &head).await;
    let changed = changed.map_err(|failure| unread(&failure))?;
    let tests = outside.folders.tests_at(&place, &head, &proposals).await;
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

/// The job whose log can name tests. If it `only` matters what failed, the others have
/// nothing to say.
fn job(check: &Check, only_failed: bool) -> Option<Job> {
    let is_wanted = match check.state {
        CheckState::Passed => !only_failed,
        CheckState::Failed | CheckState::TimedOut => true,
        _ => false,
    };
    let (run, id) = check.run.zip(check.job).filter(|_| is_wanted)?;
    Some(Job {
        run,
        id,
        ci: CiJob {
            check: check.name.clone(),
            job: Some(id),
            url: check.url.clone(),
        },
    })
}

/// Whether all of a log was read, and what it says about these tests. `None` if nobody can
/// read it now.
async fn read_log(
    outside: &Outside,
    repo: &str,
    job: &Job,
    tests: &HeadTests,
) -> Option<(bool, Vec<TestResult>)> {
    let subject = Subject::Log {
        repo: repo.into(),
        run: job.run,
        job: job.id,
        step: None,
    };
    let read = timeout(LOOK_LIMIT, outside.github.look(&subject)).await;
    let Ok(Ok(Content::Log(log))) = read else {
        return None;
    };
    let tests = tests.clone();
    let read = move || {
        let ran = tests_in(log.lines.iter().map(|line| line.text.as_str()));
        let is_whole = log.missing.is_none() && log.before == Some(0) && !ran.is_cut;
        let all = [
            (&ran.passed, TestEnd::Passed),
            (&ran.failed, TestEnd::Failed),
            (&ran.skipped, TestEnd::Skipped),
        ];
        let all = all.into_iter();
        let all = all.flat_map(|(names, end)| names.iter().map(move |name| (&**name, end)));
        (is_whole, test_results(all, &tests))
    };
    spawn_blocking(read).await.ok()
}

/// Why nobody can tell more about a proof, for the user.
fn doubt(proof: &Proof, facts: &ProofFacts, problems: &Problems) -> Option<String> {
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
            let unread = facts.tests.iter().flat_map(|tests| &tests.unread);
            let mut unread = unread.filter(|it| it.name == *name);
            if let Some(it) = unread.clone().find(|it| it.path == *path) {
                return Some(format!("In {}: {}.", clean(path), clean(it.why)));
            }
            if proof.state == ProofState::Missing(Why::SeveralTests) {
                let found = facts.tests.iter().flat_map(|tests| &tests.found);
                let mut found = found.filter(|it| it.name == *name && it.path != *path);
                let other = found.next().map(|it| &it.path);
                let other = other.or_else(|| unread.next().map(|it| &it.path))?;
                return Some(format!("{} may have it too.", clean(other)));
            }
            Some(problems.runs.join(" ")).filter(|text| !text.is_empty())
        }
    }
}

fn seen(
    proof: Proof,
    text: &str,
    doubt: Option<String>,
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
    let mut jobs = named.filter_map(|check| Some((check.run?, check.job?, &check.url)));
    let (run, job, url) = jobs.next()?;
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
            let fixed = fixed.map(|commit| format!("Fixed in {}. ", short(commit)));
            let fixed = fixed.unwrap_or_default();
            let how = format!("{fixed}The reviewing agent doesn't see it any more.");
            (true, how, None)
        }
        (_, FindingState::Fixed(commit)) => {
            let commit = short(commit);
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
        Target::Test { path, .. } => {
            let paths = [path.clone()];
            let proposals = std::slice::from_ref(proposal);
            let mut wanted = WantedFiles::new(&proposal.commit, proposals, &paths);
            wanted.read(path, &Text::Whole(text.into()));
            let tests = wanted.done().found;
            (path, tests.first().map(|test| test.line))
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

fn short(commit: &Sha) -> String {
    clean(&commit.0).chars().take(7).collect()
}

#[cfg(test)]
mod tests;
