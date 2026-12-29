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

/// Whether the gate lets a job be skipped only in a pull request, and only those that
/// don't run there. Anywhere else, a skipped job would mean that nobody has tested.
fn only_pull_requests_skip(workflow: &str) -> bool {
    let (_, jobs) = workflow.split_once("\njobs:\n").expect("a list of jobs");
    let (mut job, mut left_out) = ("", BTreeSet::new());
    for line in jobs.lines() {
        if let Some(name) = line.strip_prefix("  ").and_then(|x| x.strip_suffix(':')) {
            job = name;
        }
        let condition = line.strip_prefix("    if: ").unwrap_or_default();
        if condition.contains("github.event_name") {
            assert!(condition.ends_with("github.event_name != 'pull_request'"));
            left_out.insert(job);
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
    allowed.collect::<BTreeSet<_>>() == left_out
        && script.contains("EVENT: ${{ github.event_name }}")
        && script.contains("jq -e --arg event \"$EVENT\" '")
        && script.contains(concat!(
            "| to_entries | all( .value.result == \"success\" ",
            "or ($event == \"pull_request\" and .value.result == \"skipped\" ",
            "and (.key | IN($queue_only[]))) ) ' <<< \"$NEEDS\"",
        ))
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
fn a_job_is_skipped_only_in_a_pull_request() {
    assert!(only_pull_requests_skip(WORKFLOW));
}

#[test]
fn another_way_past_the_gate_is_noticed() {
    let condition = "\n    if: github.event_name != 'pull_request'\n";
    for (from, to) in [
        // The gate lets more jobs be skipped, or fewer.
        ("[\"doc-tests\", ", "[\"format\", \"doc-tests\", "),
        ("[\"doc-tests\", ", "["),
        // A job runs in pull requests again, or one more doesn't.
        (condition, "\n"),
        (
            "    name: Format\n",
            &format!("    name: Format{condition}"),
        ),
        // The event or the result no longer counts.
        ("$event == \"pull_request\"", "true"),
        ("EVENT: ${{ github.event_name }}", "EVENT: pull_request"),
        (".value.result == \"skipped\"", "true"),
        ("(.key | IN($queue_only[]))", "true"),
    ] {
        let workflow = WORKFLOW.replacen(from, to, 1);

        assert_ne!(workflow, WORKFLOW, "{from}");
        assert!(!only_pull_requests_skip(&workflow), "{from}");
    }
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
