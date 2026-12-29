//! Which runs belong to a pull request, and which of them still count.

use std::cell::OnceCell;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use jiff::Timestamp;

use super::{Check, CheckState, Gap, Job, Need, Pr, Run, RunState, Snapshot, newest};

/// Repo, series and branch.
type Series<'a> = (&'a str, &'a str, &'a str);
/// When a run started, its ID, and whether it passed or failed.
type End = (Timestamp, u64, bool);

/// The runs of a snapshot, prepared for many questions about them. That takes a while, and
/// often there is no question at all, so the first one does it.
pub struct RunIndex<'a> {
    runs: &'a [Run],
    sorted: OnceCell<Sorted>,
}

/// Places in the list of runs, each time in another order. With references instead, the cell
/// would tie the lifetime of all that has an index.
struct Sorted {
    /// Only the runs that name a pull request.
    by_pr: Vec<usize>,
    /// Only the others.
    by_branch: Vec<usize>,
    siblings: Vec<usize>,
}

impl Sorted {
    fn new(runs: &[Run]) -> Self {
        let (mut by_pr, mut by_branch): (Vec<_>, Vec<_>) =
            (0..runs.len()).partition(|place| runs[*place].pr.is_some());
        let mut siblings: Vec<_> = (0..runs.len()).collect();
        by_pr.sort_by_key(|place| &runs[*place].pr);
        by_branch.sort_by_key(|place| branch(&runs[*place]));
        siblings.sort_by_key(|place| series(&runs[*place]));
        Self {
            by_pr,
            by_branch,
            siblings,
        }
    }
}

impl<'a> RunIndex<'a> {
    pub fn new(s: &'a Snapshot) -> Self {
        Self {
            runs: &s.runs,
            sorted: OnceCell::new(),
        }
    }

    fn sorted(&self) -> &Sorted {
        self.sorted.get_or_init(|| Sorted::new(self.runs))
    }

    /// The runs that `compare` finds equal, in the order of the snapshot. The places have to
    /// be sorted by the same.
    fn equal(
        &self,
        places: &[usize],
        compare: impl Fn(&Run) -> Ordering,
    ) -> impl Iterator<Item = &'a Run> {
        let start = places.partition_point(|place| compare(&self.runs[*place]).is_lt());
        let end = places.partition_point(|place| compare(&self.runs[*place]).is_le());
        places[start..end].iter().map(|place| &self.runs[*place])
    }

    /// The runs of a pull request, replaced ones included. A run belongs to the
    /// pull request that it names, or else to the one with its branch. The branch
    /// can go on after a pull request has ended, which is not about it any more.
    pub fn runs_of(&self, pr: &Pr) -> impl Iterator<Item = &'a Run> {
        let sorted = self.sorted();
        let named = self.equal(&sorted.by_pr, |run| run.pr.as_ref().cmp(&Some(&pr.id)));
        let own = (pr.id.repo.as_str(), pr.branch.as_str());
        let others = self.equal(&sorted.by_branch, move |run| branch(run).cmp(&own));
        let end = pr.state.ended();
        let is_later = move |run: &Run| end.is_some_and(|end| run.at > end) && run.head != pr.head;
        named.chain(others.filter(move |run| !is_later(run)))
    }

    /// Whether a newer run of the same workflow on the same branch replaces this
    /// one. A failure is only replaced by a newer pass or failure, so it counts
    /// until the workflow has come to an end again. A run keeps its ID when it is
    /// started again, so an older one never replaces a newer one: it is about an
    /// older commit.
    pub fn is_superseded(&self, run: &Run) -> bool {
        let own = series(run);
        let mut siblings = self.equal(&self.sorted().siblings, |other| series(other).cmp(&own));
        siblings.any(|new| replaces(new, run))
    }

    /// The runs of a pull request: those that count, and those that were replaced.
    /// Only its own can replace each other, since another one can have the same
    /// branch, and the branch can go on after the end.
    pub fn sorted_runs_of(&self, pr: &Pr) -> (Vec<&'a Run>, Vec<&'a Run>) {
        let runs: Vec<&Run> = self.runs_of(pr).collect();
        let is_replaced = |run: &&Run| {
            let mut own = runs.iter().filter(|new| series(new) == series(run));
            own.any(|new| replaces(new, run)) || is_replaced_by_check(pr, run, &runs)
        };
        let (replaced, current) = runs.iter().partition(|run| is_replaced(run));
        (current, replaced)
    }

    /// The checks of a pull request that belong to none of its known runs. Only the
    /// newest runs of a repo are read, and other services have none.
    pub fn other_checks(&self, pr: &Pr) -> Vec<Check> {
        self.others_of(pr, newest(pr.checks.clone()))
    }

    fn others_of(&self, pr: &Pr, mut checks: Vec<Check>) -> Vec<Check> {
        let known = self.known_ids(pr);
        checks.retain(|check| !is_of_known_run(check, &known));
        checks
    }

    fn known_ids(&self, pr: &Pr) -> HashSet<u64> {
        self.runs_of(pr).map(|run| run.id).collect()
    }

    /// The state of each job of a pull request that counts, and of its other checks,
    /// with the time of its run. Whoever says how the checks stand asks here, so that
    /// no two places disagree.
    pub fn check_states(&self, pr: &Pr) -> Vec<(RunState, Option<Timestamp>)> {
        self.states(pr, |_| true)
    }

    /// Only of its newest commit. The failure of an older one counts elsewhere until the same
    /// workflow has ended again.
    pub fn newest_check_states(&self, pr: &Pr) -> Vec<(RunState, Option<Timestamp>)> {
        self.states(pr, |run| run.head == pr.head)
    }

    /// The same with their names, for whoever has to say which of them it is.
    pub fn newest_checks(&self, pr: &Pr) -> Vec<CountedCheck> {
        let checks = newest(pr.checks.clone());
        let all = self.counted(pr, &checks, |run| run.head == pr.head);
        all.into_iter()
            .map(|(one, _)| one.with_name(&checks))
            .collect()
    }

    fn states(&self, pr: &Pr, counts: impl Fn(&Run) -> bool) -> Vec<(RunState, Option<Timestamp>)> {
        let checks = newest(pr.checks.clone());
        let all = self.counted(pr, &checks, counts).into_iter();
        all.map(|(one, state)| (state, one.at())).collect()
    }

    fn counted<'b>(
        &self,
        pr: &Pr,
        checks: &'b [Check],
        counts: impl Fn(&Run) -> bool,
    ) -> Vec<(Counted<'b>, RunState)>
    where
        'a: 'b,
    {
        let (runs, _) = self.sorted_runs_of(pr);
        let runs = runs.into_iter().filter(|run| counts(run));
        let of_runs = runs.flat_map(|run| {
            let jobs = run.known_jobs().iter();
            let jobs = jobs.map(|job| (Counted::Job(run, job), job.state));
            let mut all: Vec<_> = jobs.collect();
            // Many jobs are only read once somebody looks at their run. What counts
            // must not depend on that, and the pull request names them too.
            if all.is_empty() {
                let own = checks.iter().filter(|check| is_job_of(check, run));
                let own = own.map(|check| (Counted::JobOf(run, check), check.state.into()));
                all = own.collect();
            }
            // The run counts as a job itself if none of them says how it stands. Jobs
            // are only listed once they exist.
            if !all.iter().any(|(_, job)| is_told_by(run.state, *job)) {
                all.push((Counted::Run(run), run.state));
            }
            all
        });
        let known = self.known_ids(pr);
        let others = checks.iter();
        let others = others.filter(|check| !is_of_known_run(check, &known));
        let others = others.map(|check| (Counted::Other(check), check.state.into()));
        of_runs.chain(others).collect()
    }

    pub fn has_failed_checks(&self, pr: &Pr) -> bool {
        let states = self.check_states(pr);
        states.iter().any(|(state, _)| state.has_failed())
    }
}

/// A job or another check that counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountedCheck {
    /// That of the workflow, if none of its jobs says how it stands.
    pub name: String,
    pub workflow: Option<String>,
    pub state: RunState,
    pub need: Need,
    /// When it or its run started.
    pub at: Option<Timestamp>,
    /// Only a run that the snapshot has.
    pub run: Option<u64>,
    pub job: Option<u64>,
    /// Its page, if it is of no such run.
    pub url: Option<String>,
}

/// Where it is known from that a check counts.
enum Counted<'b> {
    Job(&'b Run, &'b Job),
    /// A job of the run that only the pull request names.
    JobOf(&'b Run, &'b Check),
    /// No job says how the run stands.
    Run(&'b Run),
    Other(&'b Check),
}

impl Counted<'_> {
    fn at(&self) -> Option<Timestamp> {
        match self {
            Self::Job(run, _) | Self::JobOf(run, _) | Self::Run(run) => Some(run.at),
            Self::Other(check) => check.at,
        }
    }

    /// Only the `checks` of the pull request tell whether a merge needs it.
    fn with_name(&self, checks: &[Check]) -> CountedCheck {
        let of_run = |run: &Run, name: &str, state, need, job| CountedCheck {
            name: name.into(),
            workflow: Some(run.workflow.clone()),
            state,
            need,
            at: self.at(),
            run: Some(run.id),
            job,
            url: None,
        };
        match self {
            Self::Job(run, job) => {
                let same = checks.iter().find(|check| check.job == Some(job.id));
                let need = same.map_or(Need::Unknown, |check| check.need);
                of_run(run, &job.name, job.state, need, Some(job.id))
            }
            Self::JobOf(run, check) => {
                of_run(run, &check.name, check.state.into(), check.need, check.job)
            }
            Self::Run(run) => of_run(run, &run.workflow, run.state, Need::Unknown, None),
            Self::Other(check) => CountedCheck {
                name: check.name.clone(),
                workflow: check.workflow.clone(),
                state: check.state.into(),
                need: check.need,
                at: self.at(),
                run: None,
                job: check.job,
                url: check.url.clone(),
            },
        }
    }
}

fn is_of_known_run(check: &Check, known: &HashSet<u64>) -> bool {
    check.run.is_some_and(|run| known.contains(&run))
}

/// Whether the check is a job of the run, at the attempt that is known. GitHub doesn't
/// name the attempt of a check, so an earlier one is also known by its start.
fn is_job_of(check: &Check, run: &Run) -> bool {
    let is_of_attempt = check.attempt.is_none_or(|attempt| attempt == run.attempt);
    let is_since_its_start = check.at.is_none_or(|at| at >= run.at);
    check.run == Some(run.id) && is_of_attempt && is_since_its_start
}

/// Whether a job in the state `job` shows that its run is in the state `run`.
fn is_told_by(run: RunState, job: RunState) -> bool {
    match run {
        RunState::Passed | RunState::Neutral | RunState::Skipped => true,
        run if run.has_failed() => job.has_failed(),
        run if run.may_go_on() => job.may_go_on(),
        run => job == run,
    }
}

/// Whether a run of the same series replaces another one. A workflow can do something
/// else for each event, so on the same commit both count, as they do on GitHub.
fn replaces(new: &Run, run: &Run) -> bool {
    let is_finished = new.state == RunState::Passed || new.state.has_failed();
    let is_beside = new.head == run.head && new.event != run.event;
    !is_beside && is_outdone_by((new.at, new.id, is_finished), run)
}

fn is_outdone_by((at, id, is_finished): End, run: &Run) -> bool {
    let is_newer = at >= run.at && id > run.id;
    is_newer && (is_finished || !run.state.has_failed())
}

/// The same by a run that isn't `known`, as only the newest ones are read. The checks
/// of the newest commit still tell how it went.
fn is_replaced_by_check(pr: &Pr, run: &Run, known: &[&Run]) -> bool {
    if run.head == pr.head {
        return false;
    }
    let mut later: HashMap<u64, Vec<&Check>> = HashMap::new();
    for check in &pr.checks {
        let is_same_workflow = check
            .workflow_id
            .is_some_and(|x| x.to_string() == run.series);
        let id = check.run.filter(|id| known.iter().all(|run| run.id != *id));
        if let Some(id) = id.filter(|_| is_same_workflow) {
            later.entry(id).or_default().push(check);
        }
    }
    // A job that nobody has seen may still go on.
    let is_cut = |gap: &Gap| matches!(gap, Gap::MoreThanWeRead(_));
    let is_cut = pr.clean.gaps().iter().any(is_cut);
    later.into_iter().any(|(id, checks)| {
        let at = checks.iter().filter_map(|check| check.at).max();
        let is_finished = !is_cut && has_result(&checks);
        at.is_some_and(|at| is_outdone_by((at, id, is_finished), run))
    })
}

/// Whether the run of these checks has passed or failed. One that was cancelled or
/// skipped tells nothing.
fn has_result(checks: &[&Check]) -> bool {
    use CheckState::{Cancelled, Failed, Neutral, Passed, Skipped, StartupFailure, TimedOut};
    let has = |state| checks.iter().any(|check| check.state == state);
    let is_over = |check: &&Check| {
        let skipped = [Cancelled, Neutral, Skipped];
        let ended = [Failed, Passed, StartupFailure, TimedOut];
        skipped.contains(&check.state) || ended.contains(&check.state)
    };
    let has_failed = has(Failed) || has(TimedOut) || has(StartupFailure);
    checks.iter().all(is_over) && (has_failed || has(Passed) && !has(Cancelled))
}

/// Its repo too.
fn branch(run: &Run) -> (&str, &str) {
    (&run.repo, &run.branch)
}

fn series(run: &Run) -> Series<'_> {
    (&run.repo, &run.series, &run.branch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::checks::tests::check;
    use crate::domain::fixtures::*;
    use crate::domain::{Cleanliness, PrId, PrState, Sha};

    fn runs_of(pr: &Pr, runs: Vec<Run>) -> Vec<u64> {
        let s = Snapshot { runs, ..snapshot() };
        let index = RunIndex::new(&s);
        index.runs_of(pr).map(|run| run.id).collect()
    }

    #[test]
    fn a_run_belongs_to_the_pr_it_names_or_else_to_that_of_its_branch() {
        let on_branch = |id, pr| Run {
            branch: "feat/card-1".into(),
            pr,
            ..run(id, RunState::Passed)
        };
        let elsewhere = Run {
            repo: "shop/web".into(),
            ..on_branch(3, None)
        };
        let named = Run {
            pr: Some(pr_id(1)),
            ..run(4, RunState::Passed)
        };
        let runs = vec![
            on_branch(1, None),
            on_branch(2, Some(pr_id(2))),
            elsewhere,
            named,
        ];

        assert_eq!(runs_of(&pr(1), runs.clone()), [4, 1]);
        assert_eq!(runs_of(&pr(2), runs), [2]);
    }

    /// Runs of two repos, branches and series, in no order.
    #[test]
    fn the_index_finds_the_same_as_a_look_at_all_runs() {
        let repos = ["shop/pay", "shop/app"];
        let id = |repo: &str, number| PrId {
            repo: repo.into(),
            number,
        };
        let mixed = (0..48).map(|n| n * 29 % 48);
        let runs = mixed.map(|n: u64| {
            let is_odd = |half: u64| n / half % 2 == 1;
            let repo = repos[usize::from(is_odd(1))];
            let number = u32::try_from(n / 8 % 3).expect("a small number");
            Run {
                repo: repo.into(),
                branch: if is_odd(2) { "a" } else { "b" }.into(),
                series: if is_odd(4) { "1" } else { "2" }.into(),
                pr: (number > 0).then(|| id(repo, number)),
                at: at(i64::try_from(n / 24).expect("a small number")),
                ..run(n, RunState::Failed)
            }
        });
        let s = Snapshot {
            runs: runs.collect(),
            ..snapshot()
        };
        let index = RunIndex::new(&s);

        for run in &s.runs {
            let is_newer = |new: &Run| series(new) == series(run) && replaces(new, run);
            assert_eq!(index.is_superseded(run), s.runs.iter().any(is_newer));
        }
        for (repo, number, name) in repos
            .iter()
            .flat_map(|repo| [(repo, 1, "a"), (repo, 2, "b"), (repo, 3, "c")])
        {
            let pr = Pr {
                id: id(repo, number),
                branch: name.into(),
                ..pr(number)
            };
            let named = s.runs.iter().filter(|run| run.pr.as_ref() == Some(&pr.id));
            let others = s.runs.iter().filter(|run| run.pr.is_none());
            let others = others.filter(|run| branch(run) == (*repo, name));
            let all: Vec<_> = named.chain(others).collect();
            assert_eq!(all.is_empty(), number == 3, "{repo} {number}");
            assert_eq!(index.runs_of(&pr).collect::<Vec<_>>(), all);
        }
    }

    /// Such as `develop`, which goes into `main` again and again.
    #[test]
    fn later_runs_of_its_branch_are_not_of_a_pr_that_has_ended() {
        let of = |id, second, head: &str| Run {
            at: at(second),
            head: Sha(head.into()),
            branch: "feat/card-1".into(),
            ..run(id, RunState::Failed)
        };
        let named = Run {
            pr: Some(pr_id(1)),
            ..of(4, 9, "bbb")
        };
        // The third is its own, started once more.
        let runs = vec![of(1, 4, "aaa"), of(2, 6, "bbb"), of(3, 7, "aaa"), named];
        let with = |state| Pr {
            head: Sha("aaa".into()),
            state,
            ..pr(1)
        };

        for state in [PrState::Merged(at(5)), PrState::Closed(at(5))] {
            assert_eq!(runs_of(&with(state), runs.clone()), [4, 1, 3], "{state:?}");
        }
        assert_eq!(runs_of(&with(PrState::Open), runs), [4, 1, 2, 3]);
    }

    /// The runs of `pr`: those that count, and those that were replaced.
    fn sorted(pr: &Pr, runs: &[Run]) -> (Vec<u64>, Vec<u64>) {
        let runs = runs.to_vec();
        let s = Snapshot { runs, ..snapshot() };
        let (current, replaced) = RunIndex::new(&s).sorted_runs_of(pr);
        let ids = |runs: Vec<&Run>| runs.iter().map(|run| run.id).collect();
        (ids(current), ids(replaced))
    }

    #[test]
    fn only_the_runs_of_a_pr_replace_each_other() {
        let of = |id, second, pr| Run {
            at: at(second),
            branch: "feat/card-1".into(),
            head: Sha(format!("c{id}")),
            pr,
            ..run(id, RunState::Passed)
        };
        let own = || Some(pr_id(1));
        let runs = [of(1, 1, own()), of(2, 2, own()), of(3, 3, Some(pr_id(2)))];
        assert_eq!(sorted(&pr(1), &runs), (vec![2], vec![1]));

        let merged = Pr {
            state: PrState::Merged(at(5)),
            ..pr(1)
        };
        let runs = [of(1, 1, own()), of(4, 9, None)];
        assert_eq!(sorted(&merged, &runs), (vec![1], vec![]));
    }

    #[test]
    fn a_check_of_an_unknown_run_replaces_a_run_of_an_older_commit() {
        use CheckState::*;
        let old = |state| Run {
            at: at(5),
            head: Sha("aaa".into()),
            series: "7".into(),
            pr: Some(pr_id(1)),
            ..run(10, state)
        };
        let new = |state| Check {
            workflow_id: Some(7),
            run: Some(11),
            at: Some(at(6)),
            ..check("test", state)
        };
        let with = |checks: &[Check]| Pr {
            head: Sha("bbb".into()),
            checks: checks.to_vec(),
            ..pr(1)
        };
        let is_replaced = |pr: &Pr, run: Run| sorted(pr, &[run]).1 == [10];

        for (states, replaces_failure) in [
            (&[Passed][..], true),
            (&[Failed], true),
            (&[TimedOut, Cancelled], true),
            (&[StartupFailure], true),
            (&[Passed, Skipped, Neutral], true),
            (&[Passed, Running], false),
            (&[Failed, Waiting], false),
            (&[Passed, Cancelled], false),
            (&[Skipped], false),
        ] {
            let checks: Vec<_> = states.iter().map(|state| new(*state)).collect();
            let pr = with(&checks);
            let of_failure = is_replaced(&pr, old(RunState::Failed));
            assert_eq!(of_failure, replaces_failure, "{states:?}");
            assert!(is_replaced(&pr, old(RunState::Passed)), "{states:?}");
        }

        let passed = || new(Passed);
        let failure = || old(RunState::Failed);
        let others = [
            Check {
                workflow_id: Some(8),
                ..passed()
            },
            Check {
                workflow_id: None,
                ..passed()
            },
            Check {
                run: Some(9),
                ..passed()
            },
            Check {
                run: None,
                ..passed()
            },
            Check {
                at: Some(at(4)),
                ..passed()
            },
            Check {
                at: None,
                ..passed()
            },
        ];
        for other in others {
            assert!(
                !is_replaced(&with(std::slice::from_ref(&other)), failure()),
                "{other:?}"
            );
        }
        let of_head = Pr {
            head: Sha("aaa".into()),
            ..with(&[passed()])
        };
        assert!(!is_replaced(&of_head, failure()));
        let cut = Pr {
            clean: Cleanliness::Unknown(vec![Gap::MoreThanWeRead("checks".into())]),
            ..with(&[passed()])
        };
        assert!(!is_replaced(&cut, failure()), "a job may still run");
        // What is known about a run says more than its checks.
        let running = Run {
            at: at(6),
            id: 11,
            ..old(RunState::Running)
        };
        let sorted = sorted(&with(&[passed()]), &[failure(), running]);
        assert_eq!(sorted, (vec![10, 11], vec![]));
    }

    /// It can get another name, and that of another one.
    #[test]
    fn the_name_of_a_workflow_does_not_say_what_replaces_what() {
        let of = |id, state, workflow: &str, series: &str| Run {
            workflow: workflow.into(),
            series: series.into(),
            ..run(id, state)
        };
        let s = Snapshot {
            runs: vec![
                of(1, RunState::Failed, "Build", "7"),
                of(2, RunState::Failed, "CI", "8"),
                of(3, RunState::Passed, "CI", "7"),
            ],
            ..snapshot()
        };
        let index = RunIndex::new(&s);

        let replaced = [0, 1, 2].map(|run| index.is_superseded(&s.runs[run]));
        assert_eq!(replaced, [true, false, false]);
    }

    #[test]
    fn only_a_newer_end_replaces_a_failure() {
        use RunState::*;
        for (old, new, replaced) in [
            (Failed, Running, false),
            (Failed, Cancelled, false),
            (Failed, Passed, true),
            (Failed, Failed, true),
            (Failed, Skipped, false),
            (Failed, TimedOut, true),
            (TimedOut, ActionRequired, false),
            (StartupFailure, Passed, true),
            (Passed, Running, true),
            (Running, Queued, true),
        ] {
            let s = Snapshot {
                runs: vec![run(1, old), run(2, new)],
                ..snapshot()
            };
            let index = RunIndex::new(&s);

            assert_eq!(index.is_superseded(&s.runs[0]), replaced, "{old:?} {new:?}");
            assert!(!index.is_superseded(&s.runs[1]));
        }
    }

    /// Such as a workflow that runs for a push and for the pull request too. They can
    /// do different things, and GitHub counts both.
    #[test]
    fn a_pass_does_not_hide_the_failure_of_another_event_on_the_same_commit() {
        let of = |id, state, event: &str, head: &str| Run {
            event: event.into(),
            head: Sha(head.into()),
            pr: Some(pr_id(1)),
            ..run(id, state)
        };
        let failed = of(1, RunState::Failed, "push", "aaa");
        let passed = |event, head| of(2, RunState::Passed, event, head);
        let pr = Pr {
            head: Sha("aaa".into()),
            ..pr(1)
        };

        for (new, is_replaced) in [
            (passed("pull_request", "aaa"), false),
            // It can have other inputs.
            (passed("workflow_dispatch", "aaa"), false),
            (passed("schedule", "aaa"), false),
            (passed("push", "aaa"), true),
            (passed("pull_request", "bbb"), true),
            (passed("push", "bbb"), true),
        ] {
            let why = format!("{} at {}", new.event, new.head.0);
            let s = Snapshot {
                runs: vec![failed.clone(), new],
                ..snapshot()
            };
            let index = RunIndex::new(&s);
            assert_eq!(index.is_superseded(&s.runs[0]), is_replaced, "{why}");
            assert_eq!(index.has_failed_checks(&pr), !is_replaced, "{why}");
            assert_eq!(index.sorted_runs_of(&pr).1.len() == 1, is_replaced, "{why}");
        }
    }

    /// A run keeps its ID and its commit when it is started again.
    #[test]
    fn starting_an_older_run_again_says_nothing_about_a_newer_commit() {
        use RunState::*;
        let superseded = |older, newer| {
            let again = Run {
                attempt: 2,
                at: at(9),
                ..run(1, older)
            };
            let newer = Run {
                at: at(5),
                ..run(2, newer)
            };
            let s = Snapshot {
                runs: vec![newer, again],
                ..snapshot()
            };
            let index = RunIndex::new(&s);
            [&s.runs[0], &s.runs[1]].map(|run| index.is_superseded(run))
        };

        for (older, newer) in [
            (Passed, Failed),
            // The newer commit still counts, whatever becomes of the older one.
            (Passed, Passed),
            (Running, Passed),
            (Running, Running),
        ] {
            assert!(!superseded(older, newer)[0], "{older:?} {newer:?}");
        }
        // Such as going back to an older version, which didn't work.
        assert!(!superseded(Failed, Passed)[1]);
        assert!(!superseded(WaitingForApproval, Passed)[1]);
    }
}
