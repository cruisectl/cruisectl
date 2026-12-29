//! `Quality gate` only knows the jobs it lists, so one that is missing there
//! could fail without blocking a merge.

use std::collections::BTreeSet;

const WORKFLOW: &str = include_str!("../.github/workflows/ci.yml");
const PLAIN_TESTS: &str = include_str!("../.github/workflows/plain-tests.yml");
const PR_TITLE: &str = include_str!("../.github/workflows/pr-title.yml");
const GATE: &str = "quality-gate";

/// The names of all jobs, and of those that the gate waits for.
fn jobs(workflow: &str) -> (BTreeSet<&str>, BTreeSet<&str>) {
    let (_, jobs) = workflow.split_once("\njobs:\n").expect("a list of jobs");
    let names = jobs.lines().filter_map(|line| {
        let name = line.strip_prefix("  ")?.strip_suffix(':')?;
        (!name.starts_with([' ', '#'])).then_some(name)
    });
    let (_, gate) = jobs
        .split_once(&format!("  {GATE}:\n"))
        .expect("the combined job");
    let (_, needs) = gate.split_once("    needs:\n").expect("its needs");
    let needs = needs
        .lines()
        .map_while(|line| line.strip_prefix("      - "));
    (names.collect(), needs.collect())
}

/// Asks whether the merge queue has tested the commit on `main` already.
const LOOK: &str = "already-tested";

/// Whether the gate lets a job be skipped only where another run tests the same: in a pull
/// request, and on `main` after the queue. Anywhere else, a skipped job would mean that
/// nobody has tested. Each job says by itself when it is left out, and the gate has to know
/// the same ones.
fn skips_only_what_the_queue_tests(workflow: &str) -> bool {
    let (_, jobs) = workflow.split_once("\njobs:\n").expect("a list of jobs");
    let (mut job, mut left_out, mut looks) = ("", BTreeSet::new(), false);
    for line in jobs.lines() {
        if let Some(name) = line.strip_prefix("  ").and_then(|x| x.strip_suffix(':')) {
            job = name;
        }
        let condition = line.strip_prefix("    if: ").unwrap_or_default();
        match condition {
            "" | "always()" => {}
            "github.event_name == 'push'" if job == LOOK => looks = true,
            _ => {
                let in_queue = condition.strip_prefix("github.event_name != 'pull_request' && ");
                let Some(rest) = in_queue else { return false };
                // Without one of these, the job would be skipped together with the look.
                let after = ["always() && ", "!cancelled() && "];
                let mut rest = after.iter().filter_map(|x| rest.strip_prefix(x));
                if rest.next() != Some("needs.already-tested.outputs.passed != 'true'") {
                    return false;
                }
                left_out.insert(job);
            }
        }
    }
    let (_, gate) = jobs
        .split_once(&format!("  {GATE}:\n"))
        .expect("the combined job");
    let mut lines = gate.lines().map(str::trim);
    let allowed = lines.find_map(|line| line.strip_suffix(" as $queue_only"));
    let allowed = allowed.map(|list| list.trim_matches(['[', ']']).split(", "));
    let allowed = allowed
        .into_iter()
        .flatten()
        .map(|name| name.trim_matches('"'));
    let words: Vec<_> = gate.split_whitespace().collect();
    let script = words.join(" ");
    looks
        && allowed.collect::<BTreeSet<_>>() == left_out
        && script.contains("EVENT: ${{ github.event_name }}")
        && script.contains("PASSED: ${{ needs.already-tested.outputs.passed }}")
        && script.contains("jq -e --arg event \"$EVENT\" --arg passed \"$PASSED\" '")
        && script.contains(concat!(
            "| ($event == \"pull_request\" or ($event == \"push\" and $passed == \"true\")) ",
            "as $tested_elsewhere ",
            "| to_entries | all( .value.result == \"success\" ",
            "or (.value.result == \"skipped\" and ",
            "if .key == \"already-tested\" then $event != \"push\" ",
            "else $tested_elsewhere and (.key | IN($queue_only[])) end) ) ' <<< \"$NEEDS\"",
        ))
}

/// Whether only a green gate of the queue for this very commit counts as tested. Without
/// an answer, the step ends without a word and without a red job, and all tests run.
fn looks_for_this_commit(workflow: &str) -> bool {
    let (_, jobs) = workflow.split_once("\njobs:\n").expect("a list of jobs");
    let (_, job) = jobs
        .split_once(&format!("  {LOOK}:\n"))
        .expect("the job that looks");
    let (job, _) = job.split_once("\n\n").expect("the next job");
    let lines: Vec<_> = job.lines().map(str::trim).collect();
    [
        "passed: ${{ steps.look.outputs.passed }}",
        "id: look",
        "timeout-minutes: 1",
        "continue-on-error: true",
        "ACTIONS: repos/${{ github.repository }}/actions",
        "passed=false",
        "of_queue=\"$ACTIONS/workflows/ci.yml/runs?event=merge_group&head_sha=$GITHUB_SHA\"",
        "runs=$(gh api \"$of_queue\" --jq '.workflow_runs[].id') || runs=",
        "gate='.jobs[] | select(.name == \"Quality gate\") | .conclusion'",
        "result=$(gh api \"$ACTIONS/runs/$run/jobs?per_page=100\" --jq \"$gate\") || result=",
        "if [ \"$result\" = success ]; then passed=true; fi",
        "echo \"passed=$passed\" >> \"$GITHUB_OUTPUT\"",
    ]
    .iter()
    .all(|line| lines.contains(line))
        // Nothing else says that it has passed.
        && job.matches("passed=").count() == 3
        && workflow.contains("\n    name: Quality gate\n")
}

/// Whether the tests are dealt out once, as parts 1, 2, 3 and so on. If a part
/// is there twice, another one is missing, and its tests never run.
fn runs_every_part_once(workflow: &str) -> bool {
    let mut lists = workflow.lines().filter_map(|line| {
        let list = line.trim().strip_prefix("part: [")?.strip_suffix(']')?;
        Some(list.split(", ").collect::<Vec<_>>())
    });
    let (Some(parts), None) = (lists.next(), lists.next()) else {
        return false;
    };
    let numbers = 1..=parts.len();
    numbers.map(|number| number.to_string()).eq(parts)
}

/// Whether the workflow also starts for GitHub's merge queue.
fn runs_in_the_queue(workflow: &str) -> bool {
    let (_, triggers) = workflow.split_once("\non:\n").expect("its triggers");
    triggers
        .lines()
        .take_while(|line| line.is_empty() || line.starts_with(' '))
        .any(|line| line == "  merge_group:")
}

/// The queue waits in vain for a required check that never starts.
#[test]
fn every_required_check_runs_in_the_queue_too() {
    assert!(runs_in_the_queue(WORKFLOW));
    assert!(runs_in_the_queue(PR_TITLE));
    assert!(!runs_in_the_queue(PLAIN_TESTS));
}

#[test]
fn the_quality_gate_waits_for_every_job() {
    let (mut names, needs) = jobs(WORKFLOW);

    assert!(names.remove(GATE));
    assert!(names.contains("tests"), "{names:?}");
    assert_eq!(needs, names);
}

#[test]
fn a_forgotten_job_is_noticed() {
    let workflow = WORKFLOW.replace("\n      - secrets\n", "\n");

    let (names, needs) = jobs(&workflow);

    assert!(names.contains("secrets"));
    assert!(!needs.contains("secrets"));
}

#[test]
fn a_job_is_skipped_only_if_the_queue_tests_the_same() {
    assert!(skips_only_what_the_queue_tests(WORKFLOW));
}

#[test]
fn only_a_green_run_of_the_queue_for_this_commit_counts() {
    assert!(looks_for_this_commit(WORKFLOW));
}

#[test]
fn a_look_at_something_else_is_noticed() {
    for (from, to) in [
        ("&head_sha=$GITHUB_SHA", ""),
        ("event=merge_group&", ""),
        ("workflows/ci.yml/runs", "runs"),
        ("passed=false", "passed=true"),
        ("\" = success ]", "\" != failure ]"),
        (
            "select(.name == \"Quality gate\")",
            "select(.name == \"Format\")",
        ),
        ("passed: ${{ steps.look.outputs.passed }}", "passed: 'true'"),
        (
            "          for run in",
            "          passed=true\n          for run in",
        ),
        ("    name: Quality gate\n", "    name: Gate\n"),
        // Without an answer, main would be red though all tests ran.
        (" || runs=\n", "\n"),
        (" || result=\n", "\n"),
        ("        timeout-minutes: 1\n", ""),
        ("        continue-on-error: true\n", ""),
    ] {
        let workflow = WORKFLOW.replacen(from, to, 1);

        assert_ne!(workflow, WORKFLOW, "{from}");
        assert!(!looks_for_this_commit(&workflow), "{from}");
    }
}

#[test]
fn another_way_past_the_gate_is_noticed() {
    let part = concat!(
        "    if: github.event_name != 'pull_request' && !cancelled() ",
        "&& needs.already-tested.outputs.passed != 'true'\n",
    );
    for (from, to) in [
        // The gate lets more jobs be skipped, or fewer.
        ("[\"doc-tests\", ", "[\"format\", \"doc-tests\", "),
        ("[\"doc-tests\", ", "["),
        // A job runs everywhere again, or one more doesn't.
        (part, ""),
        ("    name: Format\n", &format!("    name: Format\n{part}")),
        // A job that is skipped together with the look, so nobody tests in the queue.
        (" && !cancelled()", ""),
        // The look says something about the queue's own run.
        ("    if: github.event_name == 'push'\n", ""),
        // The event, the look or the result no longer counts.
        ("$event == \"pull_request\"", "true"),
        ("$event == \"push\"", "true"),
        ("$event != \"push\"", "true"),
        ("$passed == \"true\"", "true"),
        ("EVENT: ${{ github.event_name }}", "EVENT: pull_request"),
        (
            "PASSED: ${{ needs.already-tested.outputs.passed }}",
            "PASSED: true",
        ),
        (".value.result == \"skipped\"", "true"),
        ("(.key | IN($queue_only[]))", "true"),
    ] {
        let workflow = WORKFLOW.replacen(from, to, 1);

        assert_ne!(workflow, WORKFLOW, "{from}");
        assert!(!skips_only_what_the_queue_tests(&workflow), "{from}");
    }
}

/// `main` skips the coverage after the queue, and the queue can only use caches of `main`.
#[test]
fn main_still_fills_the_cache_of_the_coverage() {
    let (_, job) = PLAIN_TESTS
        .split_once("\n  coverage-cache:\n")
        .expect("the job that fills it");

    assert!(job.contains("\n          shared-key: coverage\n"));
    assert!(job.contains("\n        run: just coverage-build\n"));
    // The name of the job that uses it is a part of the cache's name.
    assert!(jobs(WORKFLOW).0.contains("coverage"));
}

#[test]
fn every_part_of_the_tests_runs_once() {
    assert!(runs_every_part_once(WORKFLOW));
    assert!(runs_every_part_once(PLAIN_TESTS));
}

#[test]
fn a_wrong_list_of_parts_is_noticed() {
    for wrong in ["[1, 1]", "[2, 1]", "[1, 3]", "[0, 1]", "[]"] {
        let workflow = PLAIN_TESTS.replace("[1, 2]", wrong);

        assert!(!runs_every_part_once(&workflow), "{wrong}");
    }
}
