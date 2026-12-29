//! `Quality gate` only knows the jobs it lists, so one that is missing there
//! could fail without blocking a merge.

use std::collections::BTreeSet;

const WORKFLOW: &str = include_str!("../.github/workflows/ci.yml");
const PLAIN_TESTS: &str = include_str!("../.github/workflows/plain-tests.yml");
const PR_TITLE: &str = include_str!("../.github/workflows/pr-title.yml");
const GATE: &str = "quality-gate";
/// The only job that the gate doesn't wait for.
const REPORT: &str = "sonarqube";
/// When it runs: only if somebody switched it on, and never in the queue.
const REPORT_RUNS_IF: &str = "\
    if: >-
      vars.SONARQUBE_CLOUD == 'on' && (
        github.event_name == 'push' || (
          github.event_name == 'pull_request' &&
          github.event.pull_request.head.repo.full_name == github.repository &&
          github.event.pull_request.user.login != 'dependabot[bot]'
        )
      )
";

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

/// The lines of one job.
fn job<'a>(workflow: &'a str, name: &str) -> &'a str {
    let (_, rest) = workflow
        .split_once(&format!("\n  {name}:\n"))
        .expect("the job");
    let lines = rest.split_inclusive('\n');
    let length = lines
        .take_while(|line| *line == "\n" || line.starts_with("    "))
        .map(str::len)
        .sum();
    &rest[..length]
}

/// Whether the report can neither stop a merge nor turn a run red.
fn only_reports(workflow: &str) -> bool {
    let report = job(workflow, REPORT);
    let somebody_waits = workflow.lines().any(|line| {
        let line = line.trim();
        line == format!("- {REPORT}") || (line.starts_with("needs:") && line.contains(REPORT))
    });
    report.contains(REPORT_RUNS_IF)
        && report.contains("\n    continue-on-error: true\n")
        && !somebody_waits
}

/// Whether the coverage is written for the report without a risk for `Coverage`,
/// which the gate does wait for.
fn coverage_is_safe_from_the_report(workflow: &str) -> bool {
    let steps: Vec<_> = job(workflow, "coverage-report")
        .split("\n      - ")
        .filter(|step| step.contains("coverage-lines"))
        .collect();
    let [write, hand_over] = steps[..] else {
        return false;
    };
    let cannot_fail = |step: &str| {
        step.contains("\n        continue-on-error: true\n")
            && step.contains("\n        timeout-minutes: ")
    };
    cannot_fail(write)
        && cannot_fail(hand_over)
        && write.contains(
            "\n        if: vars.SONARQUBE_CLOUD == 'on' && github.event_name != 'merge_group'\n",
        )
        && hand_over.contains("\n        if: steps.lines.outcome == 'success'\n")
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
    assert!(names.remove(REPORT));
    assert!(names.contains("tests"), "{names:?}");
    assert_eq!(needs, names);
}

#[test]
fn the_report_can_not_stop_a_merge() {
    assert!(only_reports(WORKFLOW));
    assert!(coverage_is_safe_from_the_report(WORKFLOW));
}

#[test]
fn a_report_that_could_stop_a_merge_is_noticed() {
    let report = job(WORKFLOW, REPORT);
    for (right, wrong) in [
        ("vars.SONARQUBE_CLOUD == 'on' && (", "("),
        ("github.event_name == 'push' ||", "true ||"),
        ("\n    continue-on-error: true\n", "\n"),
    ] {
        let workflow = WORKFLOW.replace(report, &report.replace(right, wrong));

        assert_ne!(workflow, WORKFLOW, "{right}");
        assert!(!only_reports(&workflow), "{right}");
    }
    for (right, wrong) in [
        ("      - codeql\n", "      - codeql\n      - sonarqube\n"),
        (
            "needs: [coverage, doc-tests]",
            "needs: [coverage, sonarqube]",
        ),
    ] {
        let workflow = WORKFLOW.replace(right, wrong);

        assert_ne!(workflow, WORKFLOW, "{right}");
        assert!(!only_reports(&workflow), "{right}");
    }
}

#[test]
fn a_risk_of_the_report_for_the_coverage_is_noticed() {
    let coverage = job(WORKFLOW, "coverage-report");
    for right in [
        "        continue-on-error: true\n",
        "        timeout-minutes: 2\n",
        " && github.event_name != 'merge_group'",
        "        if: steps.lines.outcome == 'success'\n",
    ] {
        for (place, _) in coverage.match_indices(right) {
            let mut without = coverage.to_owned();
            without.replace_range(place..place + right.len(), "");
            let workflow = WORKFLOW.replace(coverage, &without);

            assert!(!coverage_is_safe_from_the_report(&workflow), "{right}");
        }
    }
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
