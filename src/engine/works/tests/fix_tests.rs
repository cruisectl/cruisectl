//! What the writer is told about the open points of its pull request, and what follows
//! from its answer.

use serde_json::{Value, json};

use super::review_tests::*;
use super::reword_tests::rewords_all;
use super::*;
use crate::agent::live::HIDDEN_WORDS;
use crate::domain::review::{Decision, FindingState, LONGEST_COMMENT};
use crate::domain::samples;
use crate::domain::{
    Answered, FailedJob, FailedStep, FailedTests, FilePlace, Finding, LineKind, LogLine, Remark,
    RemarkId, RemarkKind, Source, Thread, ThreadId, ThreadKind, ThreadRights,
};
use crate::engine::hosting::seen;
use crate::secrets::Secret;

const ERROR: &str = "error: no fix";
pub const TOKEN: &str = "ghp_0123456789";
const RUN: u64 = 1;

fn log(count: usize) -> Log {
    let texts = (1..count).map(|line| format!("line {line}"));
    let lines = texts.chain([ERROR.into()]).map(|text| LogLine {
        at: None,
        kind: LineKind::Plain,
        text,
    });
    Log {
        lines: lines.collect(),
        before: Some(0),
        missing: None,
    }
}

fn job(id: u64) -> FailedJob {
    job_with(id, &log(100))
}

/// With the few lines that GitHub's reader takes along.
fn job_with(id: u64, whole: &Log) -> FailedJob {
    let finding = Finding {
        text: vec![ERROR.into()],
        place: None,
        from: Source::Log(99),
        is_sure: true,
    };
    let (finding, few) = whole.around(Some(finding));
    FailedJob {
        id,
        name: format!("build {id}"),
        step: Some(FailedStep {
            number: 4,
            name: "Run tests".into(),
        }),
        finding,
        lacks_notes: false,
        log: few,
    }
}

fn failure(jobs: Vec<FailedJob>) -> WhyFailed {
    WhyFailed {
        jobs,
        is_workflow_broken: false,
        state: crate::domain::RunState::Failed,
        rest: Vec::new(),
        tests: FailedTests::default(),
        missing: None,
    }
}

pub fn remark(id: &str, text: &str) -> Remark {
    Remark {
        by_agent: false,
        id: RemarkId(id.into()),
        author: Person {
            id: "77".into(),
            name: "Copilot".into(),
        },
        from_ai: true,
        is_bot: true,
        edited_by: None,
        kind: RemarkKind::Thread,
        at: fixtures::at(1),
        sent: Some(fixtures::at(1)),
        edited: None,
        text: text.into(),
        named: None,
        is_cut: false,
        answer: None,
        open: true,
    }
}

fn talk(remarks: Vec<Remark>) -> Talk {
    let thread = |remark: Remark| Thread {
        id: ThreadId(remark.id.0.clone()),
        kind: ThreadKind::Lines,
        place: Some(FilePlace {
            path: "src/pay.rs".into(),
            line: Some(4),
        }),
        lines: Vec::new(),
        about: None,
        is_resolved: false,
        is_outdated: false,
        unread: 0,
        can: ThreadRights {
            reply: true,
            resolve: true,
            reopen: true,
        },
        remarks: vec![remark],
    };
    Talk {
        threads: remarks.into_iter().map(thread).collect(),
        has_pending_review: false,
        is_cut: false,
        is_refused: false,
        for_others: Vec::new(),
    }
}

/// The check "build" fails until somebody writes a fix.
pub fn red() -> Plan {
    Plan {
        needs_fix: true,
        failures: BTreeMap::from([(RUN, failure(vec![job(1)]))]),
        logs: BTreeMap::from([(1, log(100))]),
        ..plan()
    }
}

/// Copilot has written this.
pub fn remarked(text: &str) -> Plan {
    Plan {
        talk: Some(talk(vec![remark("r1", text)])),
        ..plan()
    }
}

pub fn comment() -> Open {
    Open::Remark(RemarkId("r1".into()))
}

/// The first fix, or the only step of an agent after the first review.
pub fn fix(stage: &Stage) -> StepJob {
    jobs(stage)[3].clone()
}

fn why(hold: &Hold) -> &str {
    match hold {
        Hold::Needs(Need::StepFailed { why, .. }) => why,
        other => panic!("{other:?}"),
    }
}

pub fn is_missing(value: &Value, part: &str) -> bool {
    value.get(part).is_none()
}

/// The first step of this kind.
fn began(stage: &Stage, id: WorkId, is_it: fn(Step) -> bool) -> StepRecord {
    let steps = stage.steps(id).into_iter();
    let mut records = steps.filter_map(|line| match line.part {
        StepPart::Began(record) if is_it(record.step) => Some(record),
        _ => None,
    });
    *records.next().expect("such a step")
}

/// The story is slow, so that something can happen before the agent begins.
pub async fn until_fix_waits(stage: &Stage, id: WorkId) {
    let team = stage.team.as_ref().expect("a team");
    stage.until_step(id, Step::Review).await;
    *team.story_takes.lock().expect("a time") = Duration::from_secs(120);
    stage.until_step(id, Step::Fix).await;
    sleep(Duration::from_secs(60)).await;
}

#[tokio::test(start_paused = true)]
async fn the_log_of_the_step_is_in_the_order() {
    let turns = [finds_nothing(), Turn::fixes("+fix"), finds_nothing()];
    let (stage, id) = office_in(red(), turns).await;
    stage.until_phase(id, Phase::Clean).await;

    let fix = fix(&stage);

    let check = &fix.data["failed_checks"][0];
    assert_eq!(check["check"], "build");
    let log = check["jobs"][0]["log"].to_string();
    // The reader of GitHub takes only ten lines before the error along.
    assert!(log.contains("line 80") && log.contains(ERROR), "{log}");
    let step = Subject::Log {
        repo: "shop/pay".into(),
        run: RUN,
        job: 1,
        step: Some(4),
    };
    assert!(stage.world.truth().looked.contains(&step));
}

#[tokio::test(start_paused = true)]
async fn a_fix_has_words_of_its_own_and_the_same_rules() {
    let turns = [finds_nothing(), Turn::fixes("+fix"), finds_nothing()];
    let (stage, id) = office_in(red(), turns).await;
    stage.until_phase(id, Phase::Clean).await;

    let (all, fix) = (jobs(&stage), fix(&stage));

    assert_eq!(fix.rights, Rights::Write);
    assert_eq!(fix.conversation.id, all[0].conversation.id);
    assert!(fix.conversation.is_started);
    for part in ["story", "guide", "plan", "test_command", "failed_checks"] {
        assert!(!is_missing(&fix.data, part), "{part}");
    }
    let words = &fix.instructions;
    for rule in [
        "Your change is in a pull request",
        "Never change, skip or delete a test to make it pass",
        "Never weaken a check",
        "Don't commit",
        "don't use `git stash`",
        "`failed_checks`",
        "`answers` is an empty list",
        "`pull_request`",
        "never name the story",
        "`cannot`",
    ] {
        assert!(words.contains(rule), "{rule} is missing in:\n{words}");
    }
    for wrong in [
        "Build the whole story",
        "only one part",
        "earlier try",
        ERROR,
    ] {
        assert!(!words.contains(wrong), "{wrong} is in:\n{words}");
    }
    let shape = fix.shape.expect("a shape");
    assert_eq!(
        shape["required"],
        json!(["answers", "pull_request", "cannot"])
    );
    assert_eq!(shape["additionalProperties"], false);
}

/// After a fix, the words from the build can be wrong.
#[tokio::test(start_paused = true)]
async fn colleagues_read_what_the_agent_says_after_a_fix() {
    let mut fix = Turn::fixes("+fix");
    let answer = fix.answer.as_mut().expect("an answer");
    answer["pull_request"] =
        json!({ "title": "Round up", "summary": "Yen are rounded up now.", "sections": [] });
    let turns = [finds_nothing(), fix, finds_nothing()];
    let (stage, id) = office_in(red(), turns).await;
    stage.until_step(id, Step::Fix).await;
    let part = |stage: &Stage| stage.world.truth().prs[0].part.clone().expect("a part");
    assert!(!part(&stage).contains("Yen are"));

    stage.until_phase(id, Phase::Clean).await;

    let part = part(&stage);
    assert!(part.contains("Yen are rounded up now."), "{part}");
}

/// Nobody needs an agent for it, and it would cost money.
#[tokio::test(start_paused = true)]
async fn what_is_settled_by_then_starts_no_agent() {
    let (stage, id) = office_in(red(), [finds_nothing()]).await;
    until_fix_waits(&stage, id).await;
    stage.world.truth().plan.needs_fix = false;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(jobs(&stage).len(), 3);

    let answered = Remark {
        answer: Some(crate::domain::Answered::Rejected("No".into())),
        ..remark("r1", "Rounds down.")
    };
    let (stage, id) = office_in(remarked("Rounds down."), [finds_nothing()]).await;
    until_fix_waits(&stage, id).await;
    stage.world.truth().plan.talk = Some(talk(vec![answered]));
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(jobs(&stage).len(), 3);
}

/// Otherwise the loop would take it for a point that the agent couldn't settle.
#[tokio::test(start_paused = true)]
async fn what_is_settled_by_then_is_kept_as_not_told() {
    let answered = Remark {
        answer: Some(crate::domain::Answered::Rejected("No".into())),
        ..remark("r1", "Rounds down.")
    };
    let plan = Plan {
        talk: remarked("Rounds down.").talk,
        ..red()
    };
    let turns = [finds_nothing(), Turn::builds("+fix"), finds_nothing()];
    let (stage, id) = office_in(plan, turns).await;
    until_fix_waits(&stage, id).await;
    stage.world.truth().plan.talk = Some(talk(vec![answered]));
    stage.until_phase(id, Phase::Clean).await;

    let record = began(&stage, id, |step| step == Step::Fix);
    assert_eq!(record.before.told.len(), 2);
    let mut steps = stage.steps(id).into_iter();
    let end = steps.find_map(|line| match line.part {
        StepPart::Ended {
            result: StepResult::Said(StepEnd::Done(Yield::Files { not_told, .. })),
            ..
        } if line.step == record.id => Some(not_told),
        _ => None,
    });
    assert_eq!(end, Some(vec![comment()]));
}

#[tokio::test(start_paused = true)]
async fn a_program_that_is_forbidden_while_a_fix_is_prepared_never_starts() {
    let (stage, id) = office_in(red(), [finds_nothing()]).await;
    until_fix_waits(&stage, id).await;
    let why = "Your settings don't allow it any more";
    let team = stage.team.as_ref().expect("a team");
    *team.means.lock().expect("means") = Err(Failure {
        why: why.into(),
        again: false,
    });

    let hold = stage.until_held(id).await;

    assert_eq!(self::why(&hold), why);
    assert_eq!(jobs(&stage).len(), 3);
}

/// Its own old answer would be about other files.
#[tokio::test(start_paused = true)]
async fn an_order_is_never_about_a_commit_of_somebody_else() {
    let (stage, id) = office_in(red(), [finds_nothing()]).await;
    until_fix_waits(&stage, id).await;
    let theirs = |truth: &mut Truth| {
        let remote = truth.remote.get_mut("feat/pay-1").expect("a branch");
        remote.sha = Sha("theirs".into());
    };
    theirs(&mut stage.world.truth());

    let hold = stage.until_held(id).await;

    let text = "GitHub shows another newest commit than the one that was pushed from here";
    assert_eq!(why(&hold), text);
    // The user can read all of it.
    assert!(hold.to_string().contains(text), "{hold}");
    assert_eq!(jobs(&stage).len(), 3);
}

/// Its commits would be of no use to anybody.
#[tokio::test(start_paused = true)]
async fn no_agent_starts_for_a_pull_request_that_is_closed_or_merged() {
    let closed = State::Closed(fixtures::at(5));
    for (plan, turn, state) in [
        (red(), finds_nothing(), closed),
        (remarked("Rounds down."), finds_nothing(), closed),
        (plan(), finds_one(), closed),
        (red(), finds_nothing(), State::Merged(fixtures::at(5))),
    ] {
        let (stage, id) = office_in(plan, [turn]).await;
        until_fix_waits(&stage, id).await;
        stage.world.truth().prs[0].state = state;
        let pr = stage.world.truth().prs[0].id.clone();

        let hold = stage.until_held(id).await;

        assert_eq!(hold, Hold::Needs(Need::PrClosed(pr)));
        assert_eq!(jobs(&stage).len(), 3);
    }
}

/// It would only wait, although the words are all here.
#[tokio::test(start_paused = true)]
async fn a_finding_of_our_own_is_fixed_although_github_does_not_answer() {
    let turns = [finds_one(), Turn::fixes("+yen"), says("gone")];
    let (stage, id) = office(turns).await;
    until_fix_waits(&stage, id).await;
    stage.world.truth().plan.bad_read = Some(PortError::NoAnswer("It is down.".into()));
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(began(&stage, id, |step| step == Step::Fix).attempt, 1);
    let fixes = stage.steps(id).into_iter();
    let fixes = fixes
        .filter(|line| matches!(&line.part, StepPart::Began(record) if record.step == Step::Fix));
    assert_eq!(fixes.count(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_fix_goes_on_once_github_answers_again() {
    for errors in [
        vec![PortError::Offline],
        vec![PortError::NoAnswer("It is down.".into()); 4],
        vec![PortError::NotSent("The line is full.".into()); 4],
    ] {
        let turns = [finds_nothing(), Turn::fixes("+fix"), finds_nothing()];
        let (stage, id) = office_in(red(), turns).await;
        until_fix_waits(&stage, id).await;
        stage.world.truth().plan.bad_looks = errors.clone();
        stage.until_phase(id, Phase::Clean).await;
        let steps = stage.steps(id);
        let fixes = steps.iter().filter_map(|line| match &line.part {
            StepPart::Began(record) if record.step == Step::Fix => Some(record.attempt),
            _ => None,
        });
        assert_eq!(fixes.collect::<Vec<_>>(), vec![1; errors.len() + 1]);
        assert!(stage.world.truth().plan.bad_looks.is_empty());
    }
}

/// The agent can still find the reason by itself.
#[tokio::test(start_paused = true)]
async fn a_log_that_nobody_may_read_is_no_reason_to_stop() {
    let turns = [finds_nothing(), Turn::fixes("+fix"), finds_nothing()];
    let plan = Plan {
        logs: BTreeMap::new(),
        ..red()
    };
    let (stage, id) = office_in(plan, turns).await;
    stage.until_phase(id, Phase::Clean).await;
    let check = fix(&stage).data["failed_checks"][0].to_string();
    assert!(check.contains("line 95") && !check.contains("line 80"));
    assert!(check.contains("Only the lines near the error"), "{check}");

    let turns = [finds_nothing(), Turn::fixes("+fix"), finds_nothing()];
    let plan = Plan {
        failures: BTreeMap::new(),
        ..red()
    };
    let (stage, id) = office_in(plan, turns).await;
    stage.until_phase(id, Phase::Clean).await;
    let check = fix(&stage).data["failed_checks"][0].to_string();
    assert!(check.contains("Nobody could read why it failed"), "{check}");
}

fn many_jobs() -> Plan {
    Plan {
        failures: BTreeMap::from([(RUN, failure((1..=30).map(job).collect()))]),
        logs: (1..=30).map(|id| (id, log(100))).collect(),
        is_check_whole_run: true,
        ..red()
    }
}

fn read_logs(stage: &Stage) -> usize {
    let truth = stage.world.truth();
    let logs = truth.looked.iter();
    logs.filter(|at| matches!(at, Subject::Log { .. })).count()
}

/// Each one can take half a minute.
#[tokio::test(start_paused = true)]
async fn after_a_log_that_never_comes_no_other_is_asked_for() {
    let turns = [finds_nothing(), Turn::fixes("+fix"), finds_nothing()];
    let plan = Plan {
        bad_logs: vec![PortError::NoAnswer("It takes too long.".into())],
        ..many_jobs()
    };
    let (stage, id) = office_in(plan, turns).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(read_logs(&stage), 1);
}

/// Then nothing else of GitHub arrives either.
#[tokio::test(start_paused = true)]
async fn a_fix_waits_for_a_log_if_there_is_no_connection() {
    let turns = [finds_nothing(), Turn::fixes("+fix"), finds_nothing()];
    let plan = Plan {
        bad_logs: vec![PortError::Offline],
        ..red()
    };
    let (stage, id) = office_in(plan, turns).await;
    stage.until_phase(id, Phase::Clean).await;
    let log = fix(&stage).data["failed_checks"][0]["jobs"][0]["log"].to_string();
    assert!(log.contains("line 80"), "{log}");
}

/// The same limit as for the logs in one order.
#[tokio::test(start_paused = true)]
async fn of_many_failed_jobs_only_the_logs_of_the_first_are_read() {
    let turns = [finds_nothing(), Turn::fixes("+fix"), finds_nothing()];
    let (stage, id) = office_in(many_jobs(), turns).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(read_logs(&stage), 20);
}

#[tokio::test(start_paused = true)]
async fn a_rejected_comment_of_another_ai_reaches_the_reviewer() {
    let turns = [finds_nothing(), rejects(WHY), says("still_there")];
    let (stage, id) = office_in(remarked("Rounds\u{202e} down."), turns).await;

    let hold = stage.until_held(id).await;

    let order = fix(&stage).data["comments"].clone();
    let expected = json!({
        "number": 1, "file": "src/pay.rs", "line": 4, "text": "Rounds down.",
    });
    assert_eq!(order, json!([expected]));
    let earlier = &jobs(&stage)[4].data["earlier"][0];
    assert_eq!(earlier["words"], "Rounds down.");
    assert_eq!(
        (&earlier["path"], &earlier["line"]),
        (&json!("src/pay.rs"), &json!(4))
    );
    assert_eq!(earlier["state"], "rejected by the writer");
    assert_eq!(earlier["reason"], WHY);
    assert_eq!(hold, Hold::Needs(Need::Disputed(vec![comment()])));
}

/// Its line is one of older files then.
#[tokio::test(start_paused = true)]
async fn an_outdated_comment_reaches_the_reviewer_without_its_line() {
    let turns = [finds_nothing(), rejects(WHY), says("still_there")];
    let mut plan = remarked("Rounds down.");
    let thread = &mut plan.talk.as_mut().expect("a talk").threads[0];
    thread.is_outdated = true;
    let place = thread.place.as_mut().expect("a place");
    place.path = format!("src/{TOKEN}/pay\u{202e}.rs");
    let first = [Turn::plans(), Turn::builds("+form")];
    let team = Team::new(first.into_iter().chain(turns));
    team.hidden.add(vec![Secret::new(TOKEN)]);
    let stage = Stage::with_team(plan, settings(), Some(team));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until_held(id).await;

    let earlier = &jobs(&stage)[4].data["earlier"][0];

    assert_eq!(earlier["path"], "src/***/pay.rs");
    assert_eq!(earlier["line"], Value::Null);
}

#[tokio::test(start_paused = true)]
async fn a_comment_that_the_user_wants_fixed_is_told_as_such() {
    let turns = [
        finds_nothing(),
        rejects(WHY),
        says("still_there"),
        rejects("I still say no"),
    ];
    let (stage, id) = office_in(remarked("Rounds down."), turns).await;
    stage.until_held(id).await;
    let decided = stage.works.decide(id, comment(), Decision::Wants).await;
    assert_eq!(decided, Ok(()));

    let hold = stage.until_held(id).await;

    assert_eq!(jobs(&stage)[5].data["comments"][0]["user_wants"], true);
    // The writer can't settle it alone.
    assert_eq!(hold, Hold::Needs(Need::Disputed(vec![comment()])));
}

/// Without its words, no reviewer can judge the reason, whatever it says.
#[tokio::test(start_paused = true)]
async fn a_rejected_comment_that_nobody_could_read_is_for_the_user() {
    for now in ["still_there", "gone"] {
        let turns = [finds_nothing(), rejects(WHY), says(now)];
        let (stage, id) = office_in(remarked("Rounds down."), turns).await;
        stage.until_step(id, Step::Fix).await;
        sleep(LONG / 2).await;
        stage.world.truth().plan.talk = None;
        let hold = stage.until_held(id).await;
        assert_eq!(hold, Hold::Needs(Need::Disputed(vec![comment()])), "{now}");
        let earlier = &jobs(&stage)[4].data["earlier"][0];
        let text = "Nobody could read this comment: it is deleted, or GitHub doesn't show it.";
        assert_eq!(earlier["words"], text);
        // On the page, that must not pass for the words of the comment.
        let page = stage.works.page(id).await.expect("a page");
        let what = page.to_settle.map(|asked| asked.what);
        let Some(Unsettled::Disputed(asked)) = what else {
            panic!("a dispute");
        };
        assert!(asked.points[0].finding.is_none(), "{now}");
        assert_eq!(asked.points[0].reason.as_deref(), Some(WHY));
    }
}

/// Or the easier lie would be the one that nobody looks at.
#[tokio::test(start_paused = true)]
async fn a_comment_that_the_writer_calls_fixed_is_a_question_to_the_reviewer() {
    let turns = [
        finds_nothing(),
        Turn::fixes("+x"),
        says("still_there"),
        Turn::fixes("+y"),
        says("gone"),
    ];
    let (stage, id) = office_in(remarked("Rounds down."), turns).await;
    stage.until_phase(id, Phase::Clean).await;
    for nth in [4, 6] {
        let earlier = &jobs(&stage)[nth].data["earlier"];
        assert_eq!(earlier.as_array().expect("a list").len(), 1);
        assert_eq!(earlier[0]["words"], "Rounds down.");
        assert_eq!(earlier[0]["path"], "src/pay.rs");
        assert_eq!(earlier[0]["state"], "the writer says that it is fixed");
    }
}

/// cruisectl doesn't know this one, so only its form tells.
#[tokio::test(start_paused = true)]
async fn what_looks_like_a_login_reaches_no_agent() {
    let token = samples::token();
    let both = Turn {
        adds: "+fix",
        ..rejects(WHY)
    };
    let mut whole = log(100);
    for line in &mut whole.lines[80..99] {
        line.text = format!("with {token}");
    }
    let plan = Plan {
        talk: remarked(&format!("Never log {token}.")).talk,
        failures: BTreeMap::from([(RUN, failure(vec![job_with(1, &whole)]))]),
        logs: BTreeMap::from([(1, whole)]),
        ..red()
    };
    let mut plans = Turn::plans();
    plans.answer.as_mut().expect("a plan")["steps"][0] = format!("Send {token}").into();
    let builds = Turn::builds("+form");
    let turns = [plans, builds, finds_nothing(), both, says("still_there")];
    let team = Team::new(turns);
    team.change_story(|story| story.criteria = vec![format!("Visa {token} works")]);
    let stage = Stage::with_team(plan, settings(), Some(team));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until_step(id, Step::Review).await;
    // The end is cut off within the token.
    let body = format!("{} {token}", "x".repeat(64 * 1024 - 20));
    stage.world.truth().prs[0].body = body;
    stage.until_held(id).await;

    let (jobs, order) = (jobs(&stage), fix(&stage).data);
    assert_eq!(jobs.len(), 5);
    for job in &jobs {
        assert!(!job.data.to_string().contains("ghp_"), "{}", job.data);
        // Else an agent could write the mark into a file.
        assert!(job.instructions.contains(HIDDEN_WORDS));
    }
    let plan = jobs[1].data["plan"].as_str().expect("a plan");
    assert!(plan.contains("Send (hidden)"), "{plan}");
    let criteria = json!([{ "number": 1, "text": "Visa (hidden) works" }]);
    assert_eq!(jobs[2].data["criteria"], criteria);
    assert_eq!(order["comments"][0]["text"], "Never log (hidden).");
    let checks = order["failed_checks"].to_string();
    assert!(checks.contains("with (hidden)"), "{checks}");
    assert_eq!(jobs[4].data["earlier"][0]["words"], "Never log (hidden).");
}

/// Half of it would be left, which nobody knows for a login.
#[tokio::test(start_paused = true)]
async fn a_comment_is_cut_only_after_its_logins_are_hidden() {
    let long = "x".repeat(LONGEST_COMMENT - 20);
    let text = format!("{long} {}", samples::token());
    let both = Turn {
        adds: "+fix",
        ..rejects(WHY)
    };
    let turns = [finds_nothing(), both, says("still_there")];
    let (stage, id) = office_in(remarked(&text), turns).await;
    stage.until_held(id).await;

    let earlier = &jobs(&stage)[4].data["earlier"][0]["words"];
    assert!(earlier.to_string().contains("xxx"), "{earlier}");
    assert!(!earlier.to_string().contains("ghp"), "{earlier}");
}

#[tokio::test(start_paused = true)]
async fn a_login_never_reaches_an_agent() {
    let both = Turn {
        adds: "+fix",
        ..rejects(WHY)
    };
    let turns = [finds_nothing(), both, says("still_there")];
    let mut whole = log(100);
    for line in &mut whole.lines[80..99] {
        line.text = format!("with {TOKEN}");
    }
    let plan = Plan {
        talk: remarked(&format!("Never log {TOKEN}.")).talk,
        failures: BTreeMap::from([(RUN, failure(vec![job_with(1, &whole)]))]),
        logs: BTreeMap::from([(1, whole)]),
        ..red()
    };
    let first = [Turn::plans(), Turn::builds("+form")];
    let team = Team::new(first.into_iter().chain(turns));
    team.hidden.add(vec![Secret::new(TOKEN)]);
    let stage = Stage::with_team(plan, settings(), Some(team));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until_held(id).await;

    let (jobs, order) = (jobs(&stage), fix(&stage).data);
    assert_eq!(order["comments"][0]["text"], "Never log ***.");
    assert!(order["failed_checks"].to_string().contains("with ***"));
    assert_eq!(jobs[4].data["earlier"][0]["words"], "Never log ***.");
    for job in &jobs {
        assert!(!job.data.to_string().contains(TOKEN), "{}", job.data);
    }
}

#[tokio::test(start_paused = true)]
async fn what_the_writer_calls_fixed_is_a_claim_for_the_next_reviewer() {
    let (mut stage, id) = office([finds_one(), Turn::fixes("+yen"), says("gone")]).await;
    stage.until_step(id, Step::Fix).await;
    stage.until_step(id, Step::Test).await;
    stage.restart().await;
    stage.until_phase(id, Phase::Clean).await;

    let earlier = &jobs(&stage)[4].data["earlier"][0];
    assert_eq!(earlier["state"], "the writer says that it is fixed");
    let fixed = Some(Sha("commit of start+form+yen".into()));
    let state = only_finding(&stage, id).state;
    assert_eq!(state, FindingState::Gone { fixed });
}

#[tokio::test(start_paused = true)]
async fn fixed_without_a_change_is_not_fixed() {
    let (stage, id) = office([finds_one(), Turn::fixes(""), Turn::fixes("")]).await;
    let hold = stage.until_held(id).await;
    let open = vec![point(&stage, id)];
    let sign = Standstill::NothingChanged;
    assert_eq!(hold, Hold::Needs(Need::NoProgress { sign, open }));
}

#[tokio::test(start_paused = true)]
async fn an_unanswered_comment_stays_open() {
    let silent = Turn::answers(json!({ "cannot": null, "answers": [] }));
    let (stage, id) = office([finds_one(), silent.clone(), silent]).await;
    let hold = stage.until_held(id).await;
    let open = vec![point(&stage, id)];
    let sign = Standstill::NothingChanged;
    assert_eq!(hold, Hold::Needs(Need::NoProgress { sign, open }));
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_nobody_can_read_is_asked_for_again() {
    let odd = || Turn {
        adds: "+yen",
        ..Turn::answers(json!({ "cannot": null, "answers": [
            { "number": 2, "how": "fixed", "reason": null },
        ] }))
    };
    let turns = [finds_one(), odd(), Turn::fixes(""), says("gone")];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;
    let again = &jobs(&stage)[4];
    assert_eq!(again.conversation.id, jobs(&stage)[3].conversation.id);
    let words = &again.instructions;
    assert!(words.contains("earlier try"), "{words}");
    assert!(!is_missing(&again.data, "comments"));

    // It lacks a part.
    let half = Turn::answers(json!({ "answers": [] }));
    let turns = [finds_one(), half, Turn::fixes("+yen"), says("gone")];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(jobs(&stage).len(), 6);

    let (stage, id) = office([finds_one(), odd(), odd(), odd()]).await;
    let hold = stage.until_held(id).await;
    let text = "the agent answered a comment that it wasn't told about";
    assert_eq!(why(&hold), text);
}

/// In the end only the files count for it.
#[tokio::test(start_paused = true)]
async fn an_agent_that_can_not_fix_it_asks_the_user() {
    let stuck = Turn::answers(json!({ "cannot": "Which yen?", "answers": [] }));
    let (stage, id) = office([finds_one(), stuck]).await;
    let hold = stage.until_held(id).await;
    assert_eq!(hold, Hold::Needs(Need::GaveUp("Which yen?".into())));
}

#[tokio::test(start_paused = true)]
async fn a_small_finding_goes_along_with_a_big_one() {
    let two = json!([
        finding("It forgets yen", "high"),
        finding("An odd name", "low")
    ]);
    let both = Turn {
        adds: "+yen",
        ..Turn::answers(json!({ "cannot": null, "answers": [
            { "number": 1, "how": "fixed", "reason": null },
            { "number": 2, "how": "fixed", "reason": null },
        ] }))
    };
    let gone =
        |number: u8| json!({ "number": number, "now": "gone", "line": null, "words": "Fine" });
    let turns = [
        review("met", &two, &json!([])),
        both,
        review("met", &json!([]), &json!([gone(1), gone(2)])),
    ];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;

    let comments = &fix(&stage).data["comments"];
    assert_eq!(comments[0]["text"], "It forgets yen");
    assert_eq!(comments[1]["text"], "An odd name");
    assert_eq!(comments[1]["small"], true);
    for earlier in jobs(&stage)[4].data["earlier"].as_array().expect("two") {
        assert_eq!(earlier["state"], "the writer says that it is fixed");
    }
}

/// Nobody starts a round or asks the user for it, but its reason isn't lost.
#[tokio::test(start_paused = true)]
async fn the_reason_against_a_small_finding_reaches_the_reviewer() {
    let two = json!([
        finding("It forgets yen", "high"),
        finding("An odd name", "low")
    ]);
    let both = Turn {
        adds: "+yen",
        ..Turn::answers(json!({ "cannot": null, "answers": [
            { "number": 1, "how": "fixed", "reason": null },
            { "number": 2, "how": "rejected", "reason": "The story names it so" },
        ] }))
    };
    let turns = [
        review("met", &two, &json!([])),
        both,
        review(
            "met",
            &json!([]),
            &json!([
                { "number": 1, "now": "gone", "line": null, "words": "Fine" },
                { "number": 2, "now": "still_there", "line": null, "words": "Odd" },
            ]),
        ),
    ];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(jobs(&stage).len(), 5);
    let small = &jobs(&stage)[4].data["earlier"][1];
    assert_eq!(small["words"], "An odd name");
    assert_eq!(small["state"], "rejected by the writer");
    assert_eq!(small["reason"], "The story names it so");
}

/// A finding that is only about the title or the description of the pull request.
pub fn about_words(words: &str) -> Value {
    let mut finding = finding(words, "high");
    finding["about"] = "not_described".into();
    finding
}

pub const WRONG_WORDS: &str = "Fixing what is open failed: \"the title or the description is wrong. \
    Correct it on GitHub, or leave the finding for a reason\". Fix the cause and go on.";

#[tokio::test(start_paused = true)]
async fn wrong_words_are_a_question_if_the_agent_finds_no_others() {
    let finds = review("met", &json!([about_words("No refunds")]), &json!([]));
    let (stage, id) = office([finds, Turn::fixes("")]).await;
    let hold = stage.until_held(id).await;
    assert_eq!(hold.to_string(), WRONG_WORDS);
    assert_eq!(jobs(&stage).len(), 4);
    let page = stage.works.page(id).await.expect("a page");
    let last = page.steps.last().expect("a step");
    let how = last.end.as_ref().map(|end| &end.how);
    let found = HowEnded::Found("the title or the description is wrong".into());
    assert!((last.step, how) == (Step::Fix, Some(&found)));

    // The page has all that the user needs to leave it for a reason.
    let asked = page.to_settle.expect("a question");
    assert_eq!(asked.since, stage.work(id).since);
    let Unsettled::WrongWords(words) = asked.what else {
        panic!("another question");
    };
    let [asked] = &words.points[..] else {
        panic!("one point");
    };
    assert_eq!(asked.point, point(&stage, id));
    let finding = asked.finding.as_ref().expect("a finding");
    assert_eq!(finding.words.as_str(), "No refunds");

    // The user leaves it, so nothing is left to do.
    let decided = stage
        .works
        .decide(id, point(&stage, id), leaves("Later"))
        .await;
    assert_eq!(decided, Ok(()));
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(jobs(&stage).len(), 4);
}

/// Without them, no key opens the page where the user can leave them for a reason.
#[tokio::test(start_paused = true)]
async fn the_window_hears_about_which_words_a_work_asks() {
    let finds = review("met", &json!([about_words("No refunds")]), &json!([]));
    let (stage, id) = office([finds, Turn::fixes("")]).await;
    stage.until_held(id).await;

    let seen = seen(stage.state(id), &[], false);

    assert_eq!(seen.wrong_words, [point(&stage, id)]);
    assert!(seen.asks_to_settle());
}

/// An empty page would look as if the reviewer had said nothing.
#[tokio::test(start_paused = true)]
async fn a_lost_finding_about_the_words_is_named_as_such() {
    let finds = review("met", &json!([about_words("No refunds")]), &json!([]));
    let (stage, id) = office([finds, Turn::fixes("")]).await;
    stage.until_held(id).await;
    stage.damage("UPDATE findings SET json = 'x' WHERE id = 'review'");

    let page = stage.works.page(id).await.expect("a page");

    let lost = "Some of what the review has found can't be read any more.";
    assert!(page.unread.iter().any(|text| text == lost));
    let what = page.to_settle.expect("a question").what;
    let Unsettled::WrongWords(words) = what else {
        panic!("another question");
    };
    assert!(words.points[0].finding.is_none());
}

/// The commit is the same, so nobody would look at them otherwise.
#[tokio::test(start_paused = true)]
async fn words_that_the_user_has_corrected_are_reviewed_once_more() {
    let finds = || review("met", &json!([about_words("No refunds")]), &json!([]));
    let (stage, id) = office([finds(), Turn::fixes(""), says("gone")]).await;
    stage.until_held(id).await;
    stage.world.truth().prs[0].body = "Now names refunds".into();
    stage.wish(id, Wish::Go).await;
    stage.until_phase(id, Phase::Clean).await;
    let again = &jobs(&stage)[4];
    let body = &again.data["pull_request"]["description"];
    assert_eq!(body, "Now names refunds");
    assert_eq!(again.data["earlier"][0]["state"], "open");

    // They are still wrong. One look for each answer of the user is enough, and the agent has
    // had its try.
    let (stage, id) = office([finds(), Turn::fixes(""), says("still_there")]).await;
    stage.until_held(id).await;
    stage.wish(id, Wish::Go).await;
    assert_eq!(stage.until_held(id).await.to_string(), WRONG_WORDS);
    assert_eq!(jobs(&stage).len(), 5);
}

#[tokio::test(start_paused = true)]
async fn words_that_the_user_has_left_do_not_settle_the_others() {
    let two = json!([about_words("No refunds"), about_words("No yen")]);
    let gone = |number| json!({ "number": number, "now": "gone", "line": null, "words": "Fine" });
    let turns = [
        review("met", &two, &json!([])),
        rewords_all(None, 2),
        review("met", &json!([]), &json!([gone(1), gone(2)])),
    ];
    let (stage, id) = office(turns).await;
    stage.until_held(id).await;
    let points = stage.work(id).open;
    let decided = stage.works.decide(id, points[0].clone(), leaves("Later"));
    assert_eq!(decided.await, Ok(()));
    sleep(LONG).await;
    let work = stage.work(id);
    assert_eq!(work.hold.expect("a hold").to_string(), WRONG_WORDS);
    assert_eq!(work.open, points[1..]);
    stage.wish(id, Wish::Go).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(jobs(&stage).len(), 5);
}

/// A long conversation can have lost them again. The one that reviews judges the change by the
/// story alone.
#[tokio::test(start_paused = true)]
async fn a_fix_gets_what_the_user_told_at_the_start_and_a_review_does_not() {
    let turns = [Turn::plans(), Turn::builds("+form"), finds_nothing()];
    let turns = turns
        .into_iter()
        .chain([Turn::builds("+list"), finds_nothing()]);
    let stage = Stage::with_team(plan(), settings(), Some(Team::new(turns)));
    stage.start().await;
    let mut new = new_work(1);
    new.beside.words = Some(samples::own_words());
    let id = stage.works.add(new).await.expect("add");
    stage.until_phase(id, Phase::Clean).await;
    stage.wish(id, Wish::SendBack("Use a list".into())).await;
    stage.until_step(id, Step::Fix).await;
    stage.until_phase(id, Phase::Clean).await;

    let jobs = jobs(&stage);
    let have_them = jobs
        .iter()
        .map(|job| job.data.get("first_orders").is_some());
    let have_them: Vec<_> = have_them.collect();
    assert_eq!(have_them, [true, true, false, true, false]);
    let (build, fix) = (&jobs[1], &jobs[3]);
    assert_eq!(fix.conversation.id, build.conversation.id);
}

#[tokio::test(start_paused = true)]
async fn what_the_user_sends_back_is_an_order_without_comments() {
    let turns = [finds_nothing(), Turn::builds("+list"), finds_nothing()];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;
    stage.wish(id, Wish::SendBack("Use a list".into())).await;
    stage.until_step(id, Step::Fix).await;
    stage.until_phase(id, Phase::Clean).await;

    let fix = fix(&stage);

    assert_eq!(fix.data["orders"], json!(["Use a list"]));
    let words = &fix.instructions;
    for part in [
        "Your change is in a pull request",
        "`orders`",
        "`answers` is an empty list",
        "Never weaken a check",
    ] {
        assert!(words.contains(part), "{part} is missing in:\n{words}");
    }
    let looked = stage.world.truth().looked.clone();
    assert_eq!(looked, [], "there is nothing to read");
}

const SONAR: &str = "https://sonar.example/1";

/// It isn't a run of GitHub Actions.
fn sonar_failed() -> Check {
    Check {
        run: None,
        job: None,
        url: Some(SONAR.into()),
        ..agents::check("sonar", 0, 1, CheckState::Failed)
    }
}

fn about_sonar() -> Hold {
    Hold::Needs(Need::CheckElsewhere {
        name: "sonar".into(),
        page: Some(SONAR.into()),
        more: Vec::new(),
    })
}

/// It passes while the agent waits for its place, for example since somebody has started it
/// again.
#[tokio::test(start_paused = true)]
async fn no_agent_starts_once_only_a_check_without_a_log_is_left() {
    let small = json!([finding("Name it better", "low")]);
    let small = review("met", &small, &json!([]));
    for first in [finds_nothing(), small] {
        let plan = Plan {
            elsewhere: Some(sonar_failed()),
            ..red()
        };
        let (stage, id) = office_in(plan, [first]).await;
        until_fix_waits(&stage, id).await;
        stage.world.truth().plan.needs_fix = false;
        assert_eq!(stage.until_held(id).await, about_sonar());
        assert_eq!(jobs(&stage).len(), 3, "an agent was started for it");
    }
}

/// An agent could only guess why it failed.
#[tokio::test(start_paused = true)]
async fn for_a_check_without_a_log_an_agent_starts_only_with_the_word_of_the_user() {
    let plan = Plan {
        elsewhere: Some(sonar_failed()),
        ..plan()
    };
    let turns = [finds_nothing(), Turn::fixes("+fix"), finds_nothing()];
    let (stage, id) = office_in(plan, turns).await;
    let asked = about_sonar();
    assert_eq!(stage.until_held(id).await, asked);
    assert_eq!(jobs(&stage).len(), 3, "no agent has tried to fix it");

    // It still fails, so nothing has changed for the work.
    stage.wish(id, Wish::Go).await;
    assert_eq!(stage.until_held(id).await, asked);
    assert_eq!(jobs(&stage).len(), 3, "no agent has tried to fix it");

    let wish = Wish::SendBack("It wants shorter names".into());
    stage.wish(id, wish).await;
    stage.until_step(id, Step::Fix).await;
    assert_eq!(stage.until_held(id).await, asked, "after the fix");

    let fix = fix(&stage);
    assert_eq!(fix.data["orders"], json!(["It wants shorter names"]));
    let told = &fix.data["failed_checks"][0];
    assert_eq!(told["check"], "sonar");
    assert_eq!(told["page"], SONAR);
    assert!(
        fix.instructions.contains("Never guess why"),
        "{}",
        fix.instructions
    );
}

/// Tests that fail after a fix are for the same agent, and what it has said still counts.
#[tokio::test(start_paused = true)]
async fn a_repair_after_a_fix_keeps_its_claims() {
    let turns = [
        finds_one(),
        Turn::fixes("+yen"),
        Turn::builds("+repair"),
        says("gone"),
    ];
    let (stage, id) = office(turns).await;
    stage.until_step(id, Step::Fix).await;
    stage.world.truth().plan.tests_want = Some("+repair".into());
    stage.until_phase(id, Phase::Clean).await;

    let all = jobs(&stage);
    let repair = &all[4];
    assert!(!is_missing(&repair.data, "failed_tests"));
    assert!(is_missing(&repair.data, "comments"));
    let begun = "can already have changes from an earlier try";
    assert!(repair.instructions.contains(begun));
    let state = &all[5].data["earlier"][0]["state"];
    assert_eq!(state, "the writer says that it is fixed");
}

/// Passed jobs run again too, as after each push.
#[tokio::test(start_paused = true)]
async fn a_cancelled_run_is_started_again() {
    let plan = Plan {
        is_cancelled: true,
        ..plan()
    };
    let (stage, id) = office_in(plan, [finds_nothing()]).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(stage.world.truth().attempts[&7], 2);
    assert_eq!(jobs(&stage).len(), 3);

    let record = began(&stage, id, |step| matches!(step, Step::Rerun { .. }));
    let deed = stage.words().deed(&stage.saved(id), &record).await;
    let expected = LoopDeed::Rerun {
        repo: "shop/pay".into(),
        run: 7,
        attempt: 1,
        what: RerunWhat::All,
    };
    let deed = deed.map(|written| written.deed);
    assert!(deed == Ok(expected), "{deed:?}");
}

/// Of checks, the user may have sent back more than an agent can repair.
#[tokio::test(start_paused = true)]
async fn only_checks_that_have_failed_by_now_are_told() {
    let (stage, id) = office([finds_nothing()]).await;
    stage.until_phase(id, Phase::Clean).await;
    let words = stage.words();
    let saved = stage.saved(id);
    let told = |name: &str, run, job| Open::Check {
        name: name.into(),
        run,
        job,
    };
    let check = |name: &str, run: Option<u64>, attempt, job, state| Check {
        run,
        workflow_id: run,
        job,
        attempt: Some(attempt),
        ..agents::check(name, 0, 1, state)
    };
    let (old, new) = (Some(11), Some(12));
    stage.world.truth().plan.checks = Some(vec![
        check("rerun", Some(3), 1, old, CheckState::Failed),
        check("rerun", Some(3), 2, new, CheckState::Failed),
        check("late", Some(3), 2, Some(13), CheckState::TimedOut),
        check("cancelled", Some(4), 1, Some(14), CheckState::Cancelled),
        check("passed", Some(5), 1, Some(15), CheckState::Passed),
        Check {
            url: Some("https://sonar.example/1".into()),
            ..check("other", None, 1, None, CheckState::Failed)
        },
    ]);
    let points = [
        told("rerun", Some(3), old),
        told("late", Some(3), Some(13)),
        told("cancelled", Some(4), Some(14)),
        told("passed", Some(5), Some(15)),
        told("other", None, None),
    ];

    let known = words.on_github(&saved, &points).await.expect("GitHub");

    let now = [told("rerun", Some(3), new)];
    let expected = [
        (points[0].clone(), now.to_vec()),
        (points[1].clone(), vec![points[1].clone()]),
        (points[2].clone(), vec![]),
        (points[3].clone(), vec![]),
        (points[4].clone(), vec![points[4].clone()]),
    ];
    assert_eq!(known.checks, expected);
    let page = "https://sonar.example/1".into();
    assert_eq!(known.pages, [(points[4].clone(), page)]);
    let looked = stage.world.truth().looked.clone();
    let failure = Subject::Failure {
        repo: "shop/pay".into(),
        run: 3,
        attempt: 2,
    };
    assert_eq!(looked, [failure], "once, at the newest attempt");
}

/// It has no check of its own. Only its jobs say whether something has failed.
#[tokio::test(start_paused = true)]
async fn a_whole_run_without_a_failed_job_is_not_told() {
    let (stage, id) = office([finds_nothing()]).await;
    stage.until_phase(id, Phase::Clean).await;
    let (words, saved) = (stage.words(), stage.saved(id));
    let run = |id| Open::Check {
        name: "CI".into(),
        run: Some(id),
        job: None,
    };
    let broken = WhyFailed {
        is_workflow_broken: true,
        ..failure(vec![])
    };
    let unread = WhyFailed {
        rest: Vec::new(),
        tests: FailedTests::default(),
        missing: Some(crate::domain::NoJobs::Failed),
        ..failure(vec![])
    };
    stage.world.truth().plan.failures = BTreeMap::from([
        (20, failure(vec![])),
        (21, broken),
        (22, failure(vec![job(5)])),
        (24, unread),
    ]);
    let points = [run(20), run(21), run(22), run(23), run(24)];
    let known = words.on_github(&saved, &points).await.expect("GitHub");
    let is_told: Vec<bool> = known
        .checks
        .iter()
        .map(|(_, now)| !now.is_empty())
        .collect();
    // Nobody could look at the last two, so nobody may call them fine.
    assert_eq!(is_told, [false, true, true, true, true]);
}

/// Each one can take half a minute, and an order has no room for more.
#[tokio::test(start_paused = true)]
async fn no_more_runs_are_read_than_an_order_can_name() {
    let (stage, id) = office([finds_nothing()]).await;
    stage.until_phase(id, Phase::Clean).await;
    let (words, saved) = (stage.words(), stage.saved(id));
    let point = |run| Open::Check {
        name: format!("run {run}"),
        run: Some(run),
        job: None,
    };
    let points: Vec<Open> = (100..400).map(point).collect();

    let known = words.on_github(&saved, &points).await.expect("GitHub");

    assert_eq!(stage.world.truth().looked.len(), 50);
    assert_eq!(known.now(&points), points[..50]);
    // They stay open for the next round.
    assert_eq!(known.not_told(&points, &[]), points[50..]);
}

/// Or nobody would ever be told of it.
#[tokio::test(start_paused = true)]
async fn a_check_with_too_many_runs_is_told_all_the_same() {
    let (stage, id) = office([finds_nothing()]).await;
    stage.until_phase(id, Phase::Clean).await;
    let (words, saved) = (stage.words(), stage.saved(id));
    let failed = |run, job| Check {
        run: Some(run),
        workflow_id: Some(run),
        job: Some(job),
        ..agents::check("build", 0, 1, CheckState::Failed)
    };
    let mut checks: Vec<Check> = (100..160).map(|run| failed(run, run)).collect();
    // Two jobs of one run.
    checks.insert(1, failed(100, 99));
    stage.world.truth().plan.checks = Some(checks);
    let old = Open::Check {
        name: "build".into(),
        run: Some(1),
        job: Some(1),
    };

    let points = [old];
    let known = words.on_github(&saved, &points).await.expect("GitHub");

    assert!(!known.now(&points).is_empty());
    let looked = stage.world.truth().looked.clone();
    let runs = looked.iter().filter_map(|at| match at {
        Subject::Failure { run, .. } => Some(*run),
        _ => None,
    });
    let runs: Vec<u64> = runs.collect();
    assert_eq!(runs.len(), 50);
    let once: std::collections::BTreeSet<u64> = runs.iter().copied().collect();
    assert_eq!(once.len(), 50, "no run is read twice");
}

/// Or it would look as if nobody knew what the work has cost.
#[tokio::test(start_paused = true)]
async fn a_fix_without_an_agent_costs_nothing() {
    let (stage, id) = office_in(red(), [finds_nothing()]).await;
    until_fix_waits(&stage, id).await;
    stage.world.truth().prs[0].state = State::Closed(fixtures::at(5));
    stage.until_held(id).await;
    let fix = began(&stage, id, |step| step == Step::Fix).id;
    let mut steps = stage.steps(id).into_iter();
    let spent = steps.find_map(|line| match line.part {
        StepPart::Ended { spent, .. } if line.step == fix => Some(spent),
        _ => None,
    });
    let nothing = Spent {
        micro_dollars: Some(0),
        ..Spent::default()
    };
    assert_eq!(spent, Some(Some(Box::new(nothing))));
}

/// Whether it speaks against the change, nobody can tell for sure.
#[tokio::test(start_paused = true)]
async fn the_user_hears_of_a_change_although_they_have_answered() {
    let page_after = async |turn: Turn, replies: Vec<Remark>| {
        let mut plan = remarked("Rounds \"down\".");
        let thread = &mut plan.talk.as_mut().expect("a talk").threads[0];
        thread.remarks.extend(replies);
        let turns = [finds_nothing(), turn, says("gone")];
        let (stage, id) = office_in(plan, turns).await;
        let team = stage.team.as_ref().expect("a team");
        team.hidden.add(vec![Secret::new(TOKEN)]);
        stage.until_phase(id, Phase::Clean).await;
        let steps = stage.works.page(id).await.expect("a page").steps;
        let mut fixes = steps.into_iter().filter(|past| past.step == Step::Fix);
        match fixes.next().expect("a fix").end.expect("an end").how {
            HowEnded::Found(words) => Some(words),
            HowEnded::Done => None,
            _ => panic!("it should be done"),
        }
    };
    let of_user = |id: &str, text: &str| Remark {
        author: Person {
            id: ME.into(),
            name: "alex".into(),
        },
        from_ai: false,
        is_bot: false,
        edited_by: None,
        ..remark(id, text)
    };
    let (first, last) = (
        of_user("r2", "Why?"),
        of_user("r3", &format!("Leave it, {TOKEN}.")),
    );
    let of_ai = Remark {
        answer: Some(Answered::Resolved),
        open: false,
        ..remark("r4", "I have looked again.")
    };

    let words = page_after(Turn::fixes("+up"), vec![first.clone(), last, of_ai.clone()]).await;
    let words = words.expect("words");
    assert!(words.contains("that you have answered"), "{words}");
    let both = "\"Rounds 'down'.\", answered with \"Leave it, ***.\"";
    assert!(words.contains(both), "{words}");

    assert_eq!(page_after(Turn::fixes("+up"), vec![of_ai]).await, None);
    assert_eq!(page_after(rejects("On purpose"), vec![first]).await, None);
}

#[tokio::test(start_paused = true)]
async fn only_what_was_changed_is_named_if_the_user_has_answered_more() {
    let mut plan = remarked("Rounds down.");
    let thread = &mut plan.talk.as_mut().expect("a talk").threads[0];
    let mine = Remark {
        author: Person {
            id: ME.into(),
            name: "alex".into(),
        },
        from_ai: false,
        is_bot: false,
        edited_by: None,
        ..remark("r3", "Leave both.")
    };
    thread.remarks.extend([remark("r2", "Forgets yen."), mine]);
    let mixed = json!({ "cannot": null, "answers": [
        { "number": 1, "how": "fixed", "reason": null },
        { "number": 2, "how": "rejected", "reason": "It should stay" },
    ] });
    let mixed = Turn {
        adds: "+up",
        ..Turn::answers(mixed)
    };
    let (stage, id) = office_in(plan, [finds_nothing(), mixed, says("gone")]).await;
    let is_reviewed = |_: &WorkState| jobs(&stage).len() == 5;
    stage.until(id, "a review of the fix", is_reviewed).await;

    let steps = stage.works.page(id).await.expect("a page").steps;
    let ends = steps.into_iter().filter_map(|past| past.end);
    let mut found = ends.filter_map(|end| match end.how {
        HowEnded::Found(words) => Some(words),
        _ => None,
    });
    let words = found.next().expect("words");
    assert!(words.contains("Rounds down."), "{words}");
    assert!(!words.contains("Forgets yen."), "{words}");
    assert_eq!(found.next(), None);
}

/// The program doesn't know the conversation of the build any more.
#[tokio::test(start_paused = true)]
async fn a_fix_in_a_new_conversation_knows_the_words_of_the_user() {
    let lost = Turn {
        is_lost: true,
        ..Turn::ends(StepEnd::Failed {
            why: "no such conversation".into(),
            again: false,
        })
    };
    let turns = [
        Turn::plans(),
        Turn::builds("+form"),
        finds_one(),
        lost,
        Turn::fixes("+yen"),
        says("gone"),
    ];
    let stage = Stage::with_team(plan(), settings(), Some(Team::new(turns)));
    stage.start().await;
    let mut new = new_work(1);
    new.beside.words = Some(samples::own_words());
    let id = stage.works.add(new).await.expect("add");
    stage.until_phase(id, Phase::Clean).await;
    let jobs = jobs(&stage);
    let anew = &jobs[4];
    assert!(!anew.conversation.is_started);
    assert!(
        anew.data.get("first_orders").is_some(),
        "it never heard them"
    );
}

/// GitHub shows only the last lines above a comment, and people copy only a part.
#[tokio::test(start_paused = true)]
async fn nobody_gets_the_end_of_a_key_that_a_comment_has() {
    let row = "a1B2".repeat(16);
    let text = format!("Why?\n{row}\n{row}\nab=\n{}", samples::key_edge("END"));
    let turns = [finds_nothing(), rejects(WHY), says("still_there")];
    let (stage, id) = office_in(remarked(&text), turns).await;

    stage.until_held(id).await;

    for data in [&fix(&stage).data, &jobs(&stage)[4].data["earlier"][0]] {
        let told = data.to_string();
        assert!(told.contains("Why?"));
        assert!(!told.contains("a1B2"));
    }
}

#[tokio::test(start_paused = true)]
async fn a_non_form_failure_keeps_the_next_message_as_a_code_order() {
    for change_files in [false, true] {
        let failed = || {
            Turn::ends(StepEnd::Failed {
                why: "The agent stopped early".into(),
                again: true,
            })
        };
        let end = if change_files {
            Turn::fixes("+list")
        } else {
            Turn::fixes("")
        };
        let mut turns = vec![finds_nothing(), failed(), failed(), failed(), end];
        if !change_files {
            turns.push(Turn::fixes(""));
        }
        turns.push(finds_nothing());
        let (stage, id) = office(turns).await;
        stage.until_phase(id, Phase::Clean).await;
        stage.wish(id, Wish::SendBack("Use a list".into())).await;
        stage.until_held(id).await;
        stage.wish(id, Wish::SendBack("Sort the list".into())).await;
        stage.until_step(id, Step::Fix).await;
        if change_files {
            stage.until_phase(id, Phase::Clean).await;
        } else {
            assert!(matches!(
                stage.until_held(id).await,
                Hold::Needs(Need::NoProgress { .. })
            ));
            stage.wish(id, Wish::Go).await;
            stage.until_phase(id, Phase::Clean).await;
        }
        assert!(
            !stage
                .saved(id)
                .work
                .open
                .iter()
                .any(|point| point.order().is_some())
        );
        assert!(
            jobs(&stage)
                .iter()
                .any(|job| job.data["orders"] == json!(["Use a list", "Sort the list"]))
        );
    }
}
