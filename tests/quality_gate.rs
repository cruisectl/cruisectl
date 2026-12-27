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
