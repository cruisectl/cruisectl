//! An agent has solved a conflict, but the merge lacks a line of the main branch.

use serde_json::json;

use super::fix_tests::is_missing;
use super::folders::lost_line;
use super::review_tests::*;
use super::*;

const TAX: &str = "+tax";
const MEANT: &str = "Both rules are in one line now";

/// GitHub sees a conflict once the pull request is there, and main has [`TAX`].
fn conflicted() -> Plan {
    Plan {
        has_moved_main: true,
        main_wants: Some(TAX.into()),
        ..plan()
    }
}

/// The fix after the one that solves the conflict.
fn second_fix(stage: &Stage) -> StepJob {
    jobs(stage)[4].clone()
}

fn solves() -> Turn {
    Turn {
        removes: "+conflict",
        ..Turn::builds("+main")
    }
}

fn needs_lines(hold: &Hold) -> Vec<LeftWithout> {
    match hold {
        Hold::Needs(Need::LinesLost(files)) => files.clone(),
        other => panic!("{other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn the_agent_puts_back_what_its_merge_lacks() {
    let turns = [finds_nothing(), solves(), Turn::fixes(TAX), finds_nothing()];
    let (stage, id) = office_in(conflicted(), turns).await;
    stage.until_phase(id, Phase::Clean).await;

    let fix = second_fix(&stage);
    let lost = &fix.data["lost_in_merge"];
    assert_eq!(lost[0]["places"][0]["missing"], json!([TAX]), "{lost}");
    assert!(fix.instructions.contains("- `lost_in_merge`: "));
    assert!(is_missing(&fix.data, "conflicts"));
    let remote = stage.world.truth().remote["feat/pay-1"].files.clone();
    assert!(remote.ends_with("+main+tax"), "{remote}");
    assert_eq!(stage.work(id).open, []);
}

#[tokio::test(start_paused = true)]
async fn what_the_agent_leaves_out_is_a_question_before_anything_is_pushed() {
    let turns = [finds_nothing(), solves(), rejects(MEANT)];
    let (stage, id) = office_in(conflicted(), turns).await;

    let hold = stage.until_held(id).await;

    let [left] = &needs_lines(&hold)[..] else {
        panic!("one file");
    };
    let expected = LeftWithout {
        file: lost_line(TAX).file,
        reason: Some(MEANT.into()),
    };
    assert_eq!(*left, expected);
    let remote = stage.world.truth().remote["feat/pay-1"].files.clone();
    assert!(!remote.contains("main"), "{remote}");
    assert_eq!(jobs(&stage).len(), 5, "no agent runs without an end");
}

/// The user puts it back by hand, and that costs no agent.
#[tokio::test(start_paused = true)]
async fn what_the_user_has_put_back_is_committed() {
    let turns = [finds_nothing(), solves(), rejects(MEANT), finds_nothing()];
    let (stage, id) = office_in(conflicted(), turns).await;
    stage.until_held(id).await;
    let put_back = |truth: &mut Truth| {
        let folder = truth.folders.get_mut("feat/pay-1").expect("a folder");
        folder.files.push_str(TAX);
    };
    put_back(&mut stage.world.truth());

    stage.wish(id, Wish::Go).await;
    stage.until_phase(id, Phase::Clean).await;

    assert_eq!(jobs(&stage).len(), 6, "only the review came after that");
    let remote = stage.world.truth().remote["feat/pay-1"].files.clone();
    assert!(remote.ends_with("+main+tax"), "{remote}");
}

/// The files that the page asks about.
async fn asked(stage: &Stage, id: WorkId) -> Vec<AskedLoss> {
    let page = stage.works.page(id).await.expect("a page");
    match page.to_settle.expect("a question").what {
        Unsettled::Lost(losses) => losses,
        _ => panic!("another question"),
    }
}

/// It counts for the file as the page shows it.
async fn yes(stage: &Stage, id: WorkId) -> Wish {
    let asked = asked(stage, id).await.remove(0);
    let LossNow::Lacks(change) = asked.now else {
        panic!("it lacks nothing");
    };
    Wish::DecideLoss {
        file: asked.file,
        agreed: Some(change.seal),
    }
}

#[tokio::test(start_paused = true)]
async fn what_the_user_agrees_to_is_committed_without_it() {
    let turns = [finds_nothing(), solves(), rejects(MEANT), finds_nothing()];
    let (stage, id) = office_in(conflicted(), turns).await;
    stage.until_held(id).await;
    let shown = asked(&stage, id).await.remove(0);
    let LossNow::Lacks(change) = &shown.now else {
        panic!("it lacks nothing");
    };
    assert_eq!(
        (&shown.file, &shown.reason),
        (&lost_line(TAX).file, &Some(MEANT.into()))
    );
    assert_eq!(change.places[0].missing, [TAX]);

    let yes = yes(&stage, id).await;
    stage.wish(id, yes).await;
    stage.until_phase(id, Phase::Clean).await;

    assert_eq!(jobs(&stage).len(), 6, "only the review came after that");
    let remote = stage.world.truth().remote["feat/pay-1"].files.clone();
    assert!(
        remote.contains("+main") && !remote.contains(TAX),
        "{remote}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_yes_is_not_for_what_the_file_has_later() {
    let turns = [finds_nothing(), solves(), rejects(MEANT)];
    let (stage, id) = office_in(conflicted(), turns).await;
    stage.until_held(id).await;
    let yes = yes(&stage, id).await;
    let change = |truth: &mut Truth| {
        let folder = truth.folders.get_mut("feat/pay-1").expect("a folder");
        folder.files.push_str("+more");
    };
    change(&mut stage.world.truth());

    stage.wish(id, yes).await;
    let hold = stage.until_held(id).await;

    assert_eq!(needs_lines(&hold)[0].file, lost_line(TAX).file);
    let remote = stage.world.truth().remote["feat/pay-1"].files.clone();
    assert!(!remote.contains("main"), "{remote}");
}

#[tokio::test(start_paused = true)]
async fn the_page_says_what_is_back_and_what_nobody_can_read() {
    let turns = [finds_nothing(), solves(), rejects(MEANT)];
    let (stage, id) = office_in(conflicted(), turns).await;
    stage.until_held(id).await;
    stage.world.truth().plan.is_lost_unread = true;
    let unread = asked(&stage, id).await.remove(0);
    let why = "Git can't compare the files";
    assert!(matches!(unread.now, LossNow::Unread(text) if text == why));

    let put_back = |truth: &mut Truth| {
        truth.plan.is_lost_unread = false;
        let folder = truth.folders.get_mut("feat/pay-1").expect("a folder");
        folder.files.push_str(TAX);
    };
    put_back(&mut stage.world.truth());
    let back = asked(&stage, id).await.remove(0);
    assert!(matches!(back.now, LossNow::Nothing));
}

/// Nobody may take that for nothing.
#[tokio::test(start_paused = true)]
async fn a_look_that_fails_is_no_order_without_lines() {
    let turns = [finds_nothing(), solves()];
    let mut plan = conflicted();
    plan.is_lost_unread = true;
    let (stage, id) = office_in(plan, turns).await;

    let hold = stage.until_held(id).await;

    assert!(hold.to_string().contains("can't compare"), "{hold}");
    assert_eq!(jobs(&stage).len(), 4);
}

/// The words about comments must not get lost by it, and there is nothing to keep here.
#[tokio::test(start_paused = true)]
async fn an_answer_about_lost_lines_is_no_answer_to_a_comment() {
    let turns = [finds_nothing(), solves(), Turn::fixes(TAX), finds_nothing()];
    let (stage, id) = office_in(conflicted(), turns).await;
    stage.until_phase(id, Phase::Clean).await;

    let saved = json!(
        notes(&stage, id)
            .into_iter()
            .map(|note| note.json)
            .collect::<Vec<_>>()
    );
    assert!(!saved.to_string().contains("Lost"), "{saved}");
    let page = stage.works.page(id).await.expect("a page");
    let mut tried = page.steps.iter().filter_map(|step| step.tried.as_ref());
    let last = tried.next_back().expect("a try");
    assert_eq!(
        last.about,
        ["a file that lacks something of the main branch"]
    );
    assert_eq!((last.fixed, last.rejected), (1, 0));
    let commits = page.steps.iter().filter(|step| step.step == Step::Commit);
    let found = commits.filter_map(|step| match &step.end.as_ref()?.how {
        HowEnded::Found(text) => Some(text.as_str()),
        _ => None,
    });
    let found: Vec<&str> = found.collect();
    assert_eq!(found, ["the merge may lack what main has changed in a.rs"]);
}
