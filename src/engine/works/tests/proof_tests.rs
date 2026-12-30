//! What shows that the criteria of a story are met, from the review to the page.

use serde_json::json;

use super::review_tests::{finding, finds_nothing, office_in, plan, review, says};
use super::*;
use crate::domain::proof::{
    CiJob, CriterionId, Opens, ProofPage, ProofState, RunBy, Seen, SeenProof, Target, Why,
};
use crate::domain::{Cleanliness, Gap, LineKind, LogLine, NoLog};
use crate::engine::works::Around;

const CODE: &str = "pub fn pay() {}\n#[test]\nfn pays() { assert!(pay()); }\n";
const VISA: &str = "Visa works";

pub(super) fn with_test() -> Plan {
    Plan {
        code: Some(CODE.into()),
        ..plan()
    }
}

/// What the engine knows of the story and of the pull request.
pub(super) fn around(stage: &Stage, id: WorkId, checks: Vec<Check>) -> Around {
    let work = stage.work(id);
    let pr = work.pr.clone().map(|id| Pr {
        head: work.pushed.clone().expect("a push"),
        checks,
        clean: Cleanliness::Unknown(vec![Gap::MergeStatePending]),
        ..fixtures::pr(id.number)
    });
    Around { pr }
}

pub(super) async fn page(stage: &Stage, id: WorkId, around: Around) -> ProofPage {
    stage.works.proofs(id, around).await.expect("a page")
}

pub(super) fn only(page: ProofPage) -> SeenProof {
    let criteria = page.criteria.expect("criteria");
    let [proof] = <[SeenProof; 1]>::try_from(criteria).expect("one");
    proof
}

/// A clean work, whose reviewer says that the test `pays` shows the only criterion.
pub(super) async fn clean(plan: Plan) -> (Stage, WorkId) {
    let (stage, id) = office_in(plan, [finds_nothing()]).await;
    stage.until_phase(id, Phase::Clean).await;
    let mut truth = stage.world.truth();
    // What was read for the text of the pull request says nothing about the page.
    truth.looked.clear();
    truth.test_looks = 0;
    drop(truth);
    (stage, id)
}

pub(super) async fn look(stage: &Stage, id: WorkId, checks: Vec<Check>) -> SeenProof {
    only(page(stage, id, around(stage, id, checks)).await)
}

pub(super) fn seen_by(by: RunBy) -> ProofState {
    let where_seen = Seen::Test { line: 3, by };
    ProofState::Holds { where_seen }
}

/// A job with this name, whose log is under this number.
pub(super) fn job(name: &str, state: CheckState, number: u64) -> Check {
    Check {
        name: name.into(),
        workflow: None,
        workflow_id: None,
        event: None,
        pr: None,
        app: None,
        run: Some(70 + number),
        attempt: None,
        state,
        need: crate::domain::Need::Unknown,
        job: Some(number),
        url: None,
        at: None,
    }
}

pub(super) fn log(lines: &[&str]) -> Log {
    let line = |text: &&str| LogLine {
        at: None,
        kind: LineKind::Plain,
        text: (*text).into(),
    };
    Log {
        lines: lines.iter().map(line).collect(),
        before: Some(0),
        missing: None,
    }
}

pub(super) fn logs_read(stage: &Stage) -> usize {
    let truth = stage.world.truth();
    let logs = truth.looked.iter();
    logs.filter(|at| matches!(at, Subject::Log { .. })).count()
}

#[tokio::test(start_paused = true)]
async fn a_test_that_passed_here_shows_the_criterion() {
    let (stage, id) = clean(with_test()).await;

    let page = page(&stage, id, around(&stage, id, Vec::new())).await;

    assert_eq!(page.commit, stage.work(id).head);
    assert_eq!(page.unread, Vec::<String>::new());
    let proof = only(page);
    assert_eq!(proof.state, seen_by(RunBy::Us));
    assert_eq!(proof.criterion, CriterionId::of(VISA));
    assert_eq!(proof.text, VISA);
    assert_eq!(proof.words.as_deref(), Some("The form takes one"));
    assert_eq!((proof.doubt, proof.opens), (None, Some(Opens::File)));
}

#[tokio::test(start_paused = true)]
async fn a_made_up_test_is_no_proof() {
    let code = "pub fn pays() {}\n".to_owned();
    let (stage, id) = clean(Plan {
        code: Some(code),
        ..plan()
    })
    .await;

    let proof = look(&stage, id, Vec::new()).await;

    assert_eq!(proof.state, ProofState::Missing(Why::NotThere));
}

#[tokio::test(start_paused = true)]
async fn a_skipped_test_is_no_proof() {
    let code = CODE.replace("#[test]", "#[test] #[ignore]");
    let (stage, id) = clean(Plan {
        code: Some(code),
        ..plan()
    })
    .await;

    let proof = look(&stage, id, Vec::new()).await;

    assert_eq!(proof.state, ProofState::Missing(Why::Skipped));
}

/// Another test with this name can be among those that were left out.
#[tokio::test(start_paused = true)]
async fn a_run_whose_skipped_tests_are_unknown_proves_nothing() {
    let (stage, id) = clean(with_test()).await;
    stage
        .damage(r#"UPDATE proofs SET json = replace(json, '"is_whole":true', '"is_whole":false')"#);

    let proof = look(&stage, id, Vec::new()).await;

    assert_eq!(proof.state, ProofState::Missing(Why::NotRead));
    let doubt = proof.doubt.expect("a reason");
    assert!(doubt.contains("not all of their names"), "{doubt}");
}

/// Everything is green, and still nobody saw this test pass.
#[tokio::test(start_paused = true)]
async fn green_without_names_is_not_seen() {
    let (stage, id) = clean(with_test()).await;
    stage.damage(r#"UPDATE proofs SET json = replace(json, '"pays"', '"paid"')"#);
    let build = || vec![job("build", CheckState::Passed, 1)];
    stage
        .world
        .truth()
        .plan
        .logs
        .insert(1, log(&["All is well"]));

    let proof = look(&stage, id, build()).await;

    assert_eq!(proof.state, ProofState::Missing(Why::NotSeen));
    let doubt = proof.doubt.expect("a reason");
    assert!(doubt.contains("doesn't say that this one did"), "{doubt}");
}

#[tokio::test(start_paused = true)]
async fn a_test_that_only_ci_names_was_seen_there() {
    let plan = Plan {
        has_no_tests: true,
        ..with_test()
    };
    let (stage, id) = clean(plan).await;
    let lines = ["running 1 test", "test tests::pays ... ok"];
    stage.world.truth().plan.logs.insert(1, log(&lines));

    let proof = look(&stage, id, vec![job("build", CheckState::Passed, 1)]).await;

    let ci = CiJob {
        check: "build".into(),
        job: Some(1),
        url: None,
    };
    assert_eq!(proof.state, seen_by(RunBy::Ci(ci)));
    look(&stage, id, vec![job("build", CheckState::Passed, 1)]).await;
    assert_eq!(logs_read(&stage), 1, "once is enough");
}

/// Our own run says nothing about another computer.
#[tokio::test(start_paused = true)]
async fn a_test_that_failed_in_ci_is_no_proof() {
    let (stage, id) = clean(with_test()).await;
    stage.world.truth().plan.logs = BTreeMap::from([
        (1, log(&["test tests::pays ... ok"])),
        (2, log(&["test tests::pays ... FAILED"])),
    ]);
    let checks = vec![
        job("build", CheckState::Passed, 1),
        job("old system", CheckState::Failed, 2),
    ];

    let proof = look(&stage, id, checks).await;

    assert_eq!(proof.state, ProofState::Missing(Why::Failed));
    assert_eq!(logs_read(&stage), 1, "the green one says nothing new");
}

/// What a run that isn't over, a cut log or one log too many could say has to stay open.
#[tokio::test(start_paused = true)]
async fn what_ci_has_not_said_yet_leaves_it_open() {
    let plan = Plan {
        has_no_tests: true,
        ..with_test()
    };
    let named = log(&["test pays ... ok"]);
    let cut = Log {
        before: None,
        ..named.clone()
    };
    let silent = || log(&["Hello"]);
    // More tests than anybody remembers. One of the others can have failed.
    let others = (0..100_001).map(|n| format!("test other_{n} ... ok"));
    let lines: Vec<String> = ["test pays ... ok".into()]
        .into_iter()
        .chain(others)
        .collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let full = log(&lines);
    let green = |number: u64| job(&format!("job {number:02}"), CheckState::Passed, number);
    let running = || job("slow", CheckState::Running, 50);
    let few = || vec![green(1)];
    let many = || (1..=13).map(green).collect::<Vec<_>>();
    for (first, checks, says) in [
        (
            silent(),
            [few(), vec![running()]].concat(),
            "CI still runs.",
        ),
        (cut, few(), "Not all of the log of job 01"),
        (full, few(), "Not all of the log of job 01"),
        (silent(), many(), "more logs than cruisectl reads"),
    ] {
        let (stage, id) = clean(plan.clone()).await;
        for number in 1..=13 {
            stage.world.truth().plan.logs.insert(number, silent());
        }
        stage.world.truth().plan.logs.insert(1, first);
        let mut proof = look(&stage, id, checks.clone()).await;
        for _ in 0..4 {
            proof = look(&stage, id, checks.clone()).await;
        }
        assert_eq!(proof.state, ProofState::Missing(Why::NotRead), "{says}");
        let doubt = proof.doubt.expect("a reason");
        assert!(doubt.contains(says), "{doubt}");
        assert!(logs_read(&stage) <= 12);
    }
}

/// Nearly all of them pass, and each could have stood where a run was cut.
#[tokio::test(start_paused = true)]
async fn a_test_of_a_large_repo_is_a_proof_wherever_it_stands() {
    let others: Vec<String> = (0..20_000)
        .map(|n| format!("test other_{n} ... ok"))
        .collect();
    for at in [0, 10_000, 20_000] {
        for (end, state) in [
            ("ok", seen_by(RunBy::Us)),
            ("ignored", ProofState::Missing(Why::Skipped)),
            ("FAILED", ProofState::Missing(Why::Failed)),
        ] {
            let mut lines = others.clone();
            lines.insert(at, format!("test pays ... {end}"));
            let plan = Plan {
                test_lines: Some(lines),
                ..with_test()
            };
            let (stage, id) = clean(plan).await;

            let proof = look(&stage, id, Vec::new()).await;

            assert_eq!(proof.state, state, "{end} at {at}");
        }
    }
}

/// Of a long log, only the end is read. So a large repo needs our own run.
#[tokio::test(start_paused = true)]
async fn a_long_log_of_ci_proves_nothing_but_our_own_run_does() {
    for (has_no_tests, state) in [
        (true, ProofState::Missing(Why::NotRead)),
        (false, seen_by(RunBy::Us)),
    ] {
        let end_of_log = Log {
            before: None,
            missing: Some(NoLog::TooLarge),
            ..log(&["test pays ... ok"])
        };
        let plan = Plan {
            has_no_tests,
            logs: BTreeMap::from([(1, end_of_log)]),
            ..with_test()
        };
        let (stage, id) = clean(plan).await;

        let proof = look(&stage, id, vec![job("build", CheckState::Passed, 1)]).await;

        assert_eq!(proof.state, state);
    }
}

/// What isn't here yet must not look as if CI had said nothing.
#[tokio::test(start_paused = true)]
async fn logs_that_nobody_has_read_leave_it_open() {
    let plan = Plan {
        has_no_tests: true,
        ..with_test()
    };
    let (stage, id) = clean(plan).await;
    for number in 1..=4 {
        stage
            .world
            .truth()
            .plan
            .logs
            .insert(number, log(&["Hello"]));
    }
    let checks = || -> Vec<Check> {
        let job = |number| job(&format!("job {number}"), CheckState::Passed, number);
        (1..=5).map(job).collect()
    };
    let not_read = ProofState::Missing(Why::NotRead);

    // Three at once.
    let first = look(&stage, id, checks()).await;
    assert_eq!(first.state, not_read);
    let doubt = first.doubt.expect("a reason");
    assert!(doubt.contains("still reading the logs"), "{doubt}");

    // Nobody can read the last one.
    let second = look(&stage, id, checks()).await;
    assert_eq!((second.state, logs_read(&stage)), (not_read.clone(), 5));
    let doubt = second.doubt.expect("a reason");
    assert!(doubt.contains("log of job 5 can't be read"), "{doubt}");

    // GitHub lets us read it now.
    let line = log(&["test pays ... ok"]);
    stage.world.truth().plan.logs.insert(5, line);
    let third = look(&stage, id, checks()).await;
    assert!(third.holds());

    let mut cut = around(&stage, id, checks());
    let pr = cut.pr.as_mut().expect("a pull request");
    pr.clean = Cleanliness::Unknown(vec![Gap::ChecksNotReadable]);
    let page = page(&stage, id, cut).await;
    assert_eq!(only(page).state, not_read, "the checks aren't known");
}

#[tokio::test(start_paused = true)]
async fn a_new_commit_makes_proofs_old() {
    let (stage, id) = clean(with_test()).await;
    let mut around = around(&stage, id, Vec::new());
    around.pr.as_mut().expect("a pull request").head = Sha("of a colleague".into());

    let page = page(&stage, id, around).await;

    assert_eq!(page.commit, Some(Sha("of a colleague".into())));
    let proof = only(page);
    assert_eq!(proof.state, ProofState::Old);
    // What was reviewed can still be read.
    assert_eq!(proof.opens, Some(Opens::File));
}

#[tokio::test(start_paused = true)]
async fn a_changed_criterion_loses_its_proof() {
    let (stage, id) = clean(with_test()).await;
    let team = stage.team.as_ref().expect("a team");
    team.change_story(|story| {
        story.criteria = vec!["Visa and Amex work".into(), " Visa \n works ".into()];
    });

    let page = page(&stage, id, around(&stage, id, Vec::new())).await;

    let states: Vec<_> = page
        .criteria
        .into_iter()
        .flatten()
        .map(|it| it.state)
        .collect();
    let nobody = ProofState::Missing(Why::NotReviewed);
    assert_eq!(states, [nobody, seen_by(RunBy::Us)]);
}

/// Without the story, no criteria isn't the same as none.
#[tokio::test(start_paused = true)]
async fn without_the_story_nobody_knows_the_criteria() {
    let (stage, id) = clean(with_test()).await;
    let team = stage.team.as_ref().expect("a team");
    team.is_silent.store(true, Ordering::Relaxed);

    let page = page(&stage, id, around(&stage, id, Vec::new())).await;

    assert_eq!(page.criteria, None);
    assert_eq!(page.unread, ["Jira is silent."]);
}

fn against_visa(words: &str) -> serde_json::Value {
    let mut finding = finding(words, "high");
    finding["criterion"] = json!(1);
    finding
}

/// Who opens it sees what was wrong, and that it isn't any more.
#[tokio::test(start_paused = true)]
async fn a_dispute_is_shown_with_the_proof() {
    let findings = json!([against_visa("It forgets yen")]);
    let turns = [
        review("met", &findings, &json!([])),
        Turn::fixes("+yen"),
        says("gone"),
    ];
    let (stage, id) = office_in(with_test(), turns).await;
    stage.until_step(id, Step::Fix).await;

    let proof = look(&stage, id, Vec::new()).await;
    let [dispute] = &proof.disputes[..] else {
        panic!("one dispute");
    };
    assert_eq!(
        (&*dispute.words, dispute.is_settled),
        ("It forgets yen", false)
    );
    assert!(proof.is_disputed());

    stage.until_phase(id, Phase::Clean).await;
    let proof = look(&stage, id, Vec::new()).await;
    let [dispute] = &proof.disputes[..] else {
        panic!("one dispute");
    };
    assert!(dispute.is_settled, "{}", dispute.how);
    assert!(proof.holds() && !proof.is_disputed());
}

/// A page that asks every few seconds must not read the repo each time.
#[tokio::test(start_paused = true)]
async fn a_commit_is_read_once() {
    let (stage, id) = clean(with_test()).await;
    for _ in 0..3 {
        look(&stage, id, Vec::new()).await;
    }
    assert_eq!(stage.world.truth().test_looks, 1);
}

/// Nobody waits for a large repo without an end, and what is read isn't thrown away.
#[tokio::test(start_paused = true)]
async fn a_slow_commit_is_read_to_its_end_all_the_same() {
    let (stage, id) = clean(with_test()).await;
    stage.world.truth().plan.tests_take = Some(Duration::from_secs(50));

    let began = Instant::now();
    let proof = look(&stage, id, Vec::new()).await;

    assert!(began.elapsed() <= Duration::from_secs(31));
    assert_eq!(proof.state, ProofState::Missing(Why::NotRead));
    let doubt = proof.doubt.expect("a reason");
    assert!(doubt.contains("still reading the commit"), "{doubt}");

    assert!(look(&stage, id, Vec::new()).await.holds());
    assert_eq!(stage.world.truth().test_looks, 1);
}

#[tokio::test(start_paused = true)]
async fn a_commit_that_nobody_can_read_leaves_it_open() {
    let (stage, id) = clean(with_test()).await;
    stage.world.truth().plan.has_no_commits = true;
    let proof = look(&stage, id, Vec::new()).await;
    assert_eq!(proof.state, ProofState::Missing(Why::NotRead));
    let doubt = proof.doubt.expect("a reason");
    assert!(doubt.contains("there is no folder"), "{doubt}");

    stage.world.truth().plan.has_no_commits = false;
    assert!(look(&stage, id, Vec::new()).await.holds());
}

/// Otherwise it would look as if nobody had reviewed it.
#[tokio::test(start_paused = true)]
async fn a_review_that_cannot_be_read_is_no_missing_one() {
    let (stage, id) = clean(with_test()).await;
    stage.damage("UPDATE findings SET json = replace(json, '\"commit\"', '\"other\"')");

    let page = page(&stage, id, around(&stage, id, Vec::new())).await;

    assert_eq!(page.unread.len(), 1);
    let proof = only(page);
    assert_eq!(proof.state, ProofState::Missing(Why::NotRead));
    assert!(proof.doubt.is_some());
}

#[tokio::test(start_paused = true)]
async fn each_proof_opens() {
    let (stage, id) = clean(with_test()).await;
    // Later work in the folder isn't what was reviewed.
    let visa = CriterionId::of(VISA);

    let file = stage.works.proof_file(id, &visa).await.expect("a file");

    assert_eq!((&*file.path, file.line), ("src/pay.rs", Some(3)));
    assert_eq!(Some(file.commit), stage.work(id).reviewed);
    assert_eq!(file.lines, CODE.lines().collect::<Vec<_>>());
    assert_eq!((file.before, file.after), (0, 0));

    let other = CriterionId::of("Amex works");
    assert!(stage.works.proof_file(id, &other).await.is_err());
}

/// The criteria in turn: a line of the change, a check, and nothing.
#[tokio::test(start_paused = true)]
async fn a_change_and_a_check_can_show_a_criterion() {
    let plan = Plan {
        checks: None,
        ..plan()
    };
    let turn = |proof: serde_json::Value| {
        Turn::answers(json!({
            "criteria": [{
                "number": 1,
                "answer": "met",
                "words": "Look there",
                "proof": proof,
            }],
            "description": "fits",
            "findings": [],
            "earlier": [],
            "checked": ["The form"],
        }))
    };
    let line =
        |line: u32| json!({ "kind": "change", "path": "src/pay.rs", "line": line, "name": null });
    let build = json!({ "kind": "check", "path": null, "line": null, "name": "build" });
    let holds = |where_seen| ProofState::Holds { where_seen };
    let url = "https://github.com/shop/pay/actions/runs/71/job/1";
    let ci = CiJob {
        check: "build".into(),
        job: Some(1),
        url: Some(url.into()),
    };
    let log = Some(Opens::Log {
        repo: "shop/pay".into(),
        run: 71,
        job: 1,
        url: Some(url.into()),
    });
    let file = Some(Opens::File);
    for (proof, state, opens) in [
        (line(2), holds(Seen::Change), file.clone()),
        (line(1), ProofState::Missing(Why::NotThere), file),
        (build, holds(Seen::Check(ci)), log),
        (json!(null), ProofState::Missing(Why::NoTarget), None),
    ] {
        let (stage, id) = office_in(plan.clone(), [turn(proof.clone())]).await;
        stage.until_phase(id, Phase::Clean).await;
        let checks = vec![Check {
            url: Some(url.into()),
            ..job("build", CheckState::Passed, 1)
        }];
        let seen = look(&stage, id, checks).await;
        assert_eq!((seen.state, seen.opens), (state, opens), "{proof}");
        assert_eq!(logs_read(&stage), 0, "no test is meant");
    }
}

/// Signs that hide something or control the terminal.
#[tokio::test(start_paused = true)]
async fn all_words_of_a_proof_are_safe_to_show() {
    let turn = Turn::answers(json!({
        "criteria": [{
            "number": 1,
            "answer": "met",
            "words": "a\u{202e}b",
            "proof": { "kind": "test", "path": "src/\u{1b}[31mpay.rs", "line": null, "name": "pa\u{200b}ys" },
        }],
        "description": "fits",
        "findings": [],
        "earlier": [],
        "checked": ["The form"],
    }));
    let (stage, id) = office_in(plan(), [turn]).await;
    stage.until_phase(id, Phase::Clean).await;

    let proof = look(&stage, id, Vec::new()).await;

    let Some(Target::Test { path, name }) = &proof.target else {
        panic!("a test");
    };
    let words = proof.words.as_deref().unwrap_or_default();
    for text in [
        path,
        name,
        words,
        proof.doubt.as_deref().unwrap_or_default(),
    ] {
        assert_eq!(text, crate::clean::clean(text));
    }
}
