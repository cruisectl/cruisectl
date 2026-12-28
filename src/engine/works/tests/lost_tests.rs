//! An agent has solved a conflict, but the merge lacks a line of the main branch.

use serde_json::json;

use super::fix_tests::is_missing;
use super::folders::lost_line;
use super::review_tests::*;
use super::*;
use crate::engine::works::page::how_ended;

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
        Hold::Needs(Need::LinesLost { files, .. }) => files.clone(),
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
    assert_eq!(
        lost["files"][0]["places"][0]["missing"],
        json!([TAX]),
        "{lost}"
    );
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
    let left_out = |lines: &str| {
        format!("{lines} of its changes may have been left out, in `a.rs`. The person who started")
    };
    let body = stage.world.truth().prs[0].body.clone();
    assert!(body.contains(&left_out("1 line")), "{body}");
    let pr = stage.work(id).pr.expect("a pull request");
    let (_, about) = stage.works.left_as_it_is(&pr).await.expect("a work");
    let expected = LeftOut {
        name: "a.rs".into(),
        lines: Some(1),
    };
    assert_eq!(about.left_out, [expected]);
}

/// Then nobody knows any more how much it is, but colleagues still hear of it.
#[tokio::test(start_paused = true)]
async fn after_a_crash_the_pull_request_still_says_what_was_left_out() {
    let mut uncounted = 0;
    for point in 1.. {
        let nothing = std::iter::repeat_with(finds_nothing).take(4);
        let turns = [finds_nothing(), solves(), rejects(MEANT)];
        let (mut stage, id) = office_in(conflicted(), turns.into_iter().chain(nothing)).await;
        stage.until_held(id).await;
        let its_yes = yes(&stage, id).await;
        let points = stage.world.points();
        stage.world.die_at(Some(points + point));
        let has_died = tokio::select! {
            () = async {
                stage.wish(id, its_yes.clone()).await;
                stage.until_phase(id, Phase::Clean).await;
            } => false,
            () = stage.world.died.notified() => true,
        };
        if has_died {
            stage.world.die_at(None);
            stage.restart().await;
            if stage.work(id).hold.is_some() {
                stage.wish(id, its_yes).await;
            }
            let is_there = |state: &WorkState| {
                let work = &state.saved.work;
                work.phase == Phase::Clean || work.asks_about_copilot()
            };
            stage.until(id, "clean", is_there).await;
            if stage.work(id).asks_about_copilot() {
                stage.wish(id, Wish::AskCopilot).await;
                stage.until_phase(id, Phase::Clean).await;
            }
        }

        let body = stage.world.truth().prs[0].body.clone();
        let is_named = body.contains("of its changes may have been left out, in `a.rs`.");
        assert!(is_named, "after a crash at point {point}: {body}");
        uncounted += usize::from(body.contains("some of its changes"));
        if !has_died {
            break;
        }
    }
    assert!(uncounted > 0, "no crash was right after the commit");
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

/// The user has undone their change, so the file is again as it was when they said yes.
#[tokio::test(start_paused = true)]
async fn the_page_asks_nothing_about_a_file_as_the_user_has_agreed_to_it() {
    let turns = [finds_nothing(), solves(), rejects(MEANT)];
    let (stage, id) = office_in(conflicted(), turns).await;
    stage.until_held(id).await;
    let yes = yes(&stage, id).await;
    let files = |truth: &mut Truth, change: fn(&mut String)| {
        let folder = truth.folders.get_mut("feat/pay-1").expect("a folder");
        change(&mut folder.files);
    };
    files(&mut stage.world.truth(), |files| files.push_str("+more"));
    stage.wish(id, yes).await;
    stage.until_held(id).await;
    let changed = asked(&stage, id).await.remove(0);
    assert!(matches!(changed.now, LossNow::Lacks(_)));

    files(&mut stage.world.truth(), |files| {
        files.truncate(files.len() - "+more".len());
    });

    let back = asked(&stage, id).await.remove(0);
    assert!(matches!(back.now, LossNow::Agreed));
}

/// The agent only takes out what has come since, so the file is again as it was at the first yes.
#[tokio::test(start_paused = true)]
async fn putting_a_line_back_counts_more_than_an_older_yes() {
    let undoes = || Turn {
        removes: "+more",
        ..rejects("Not needed")
    };
    let turns = [finds_nothing(), solves(), rejects(MEANT), undoes()];
    let (stage, id) = office_in(conflicted(), turns).await;
    stage.until_held(id).await;
    let yes = yes(&stage, id).await;
    let change = |truth: &mut Truth| {
        let folder = truth.folders.get_mut("feat/pay-1").expect("a folder");
        folder.files.push_str("+more");
    };
    change(&mut stage.world.truth());
    stage.wish(id, yes).await;
    stage.until_held(id).await;
    let file = asked(&stage, id).await.remove(0).file;

    let agreed = None;
    stage.wish(id, Wish::DecideLoss { file, agreed }).await;
    let hold = stage.until_held(id).await;
    let is_old =
        |need: &Need| matches!(need, Need::NoProgress { sign, .. } if *sign == Standstill::OldTree);
    assert!(
        matches!(&hold, Hold::Needs(need) if is_old(need)),
        "{hold:?}"
    );
    stage.wish(id, Wish::Go).await;
    let hold = stage.until_held(id).await;

    let left = &needs_lines(&hold)[0];
    assert_eq!(left.reason.as_deref(), Some("Not needed"));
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

#[test]
fn a_step_names_each_file_once() {
    let file = |id: &str, name: &str| LostFile {
        id: LostId(id.into()),
        name: name.into(),
    };
    let lacks = Yield::Lacks {
        files: vec![file("1", "a.rs"), file("2", "b.rs"), file("3", "a.rs")],
        main: Sha("main".into()),
    };

    let HowEnded::Found(text) = how_ended(StepResult::Seen(lacks)) else {
        panic!("it has found something");
    };

    assert_eq!(
        text,
        "the merge may lack what main has changed in a.rs, b.rs"
    );
}

/// Two tries without a word, and then the question. The agent would put it back now.
async fn asked_without_a_reason() -> (Stage, WorkId) {
    let nothing = || Turn::answers(json!({ "cannot": null, "answers": [] }));
    let turns = [
        finds_nothing(),
        solves(),
        nothing(),
        nothing(),
        Turn::fixes(TAX),
        finds_nothing(),
    ];
    let (stage, id) = office_in(conflicted(), turns).await;
    let hold = stage.until_held(id).await;
    assert_eq!(needs_lines(&hold).len(), 1);
    (stage, id)
}

/// The user changes something else there, and leaves the line out on purpose.
fn change_by_hand(stage: &Stage) -> String {
    let mut truth = stage.world.truth();
    let folder = truth.folders.get_mut("feat/pay-1").expect("a folder");
    folder.files.push_str("+mine");
    folder.files.clone()
}

async fn is_asked_again(stage: &Stage, id: WorkId) {
    let before = jobs(stage).len();
    let hold = stage.until_held(id).await;
    assert_eq!(needs_lines(&hold).len(), 1);
    assert_eq!(jobs(stage).len(), before, "no agent starts");
    let remote = stage.world.truth().remote["feat/pay-1"].files.clone();
    assert!(!remote.contains("mine"), "{remote}");
}

#[tokio::test(start_paused = true)]
async fn a_line_that_the_user_left_out_is_not_put_back() {
    let (stage, id) = asked_without_a_reason().await;
    change_by_hand(&stage);

    stage.wish(id, Wish::Go).await;

    is_asked_again(&stage, id).await;
}

/// The change of the user breaks the tests, and an agent repairs them.
#[tokio::test(start_paused = true)]
async fn an_agent_that_repairs_the_tests_is_not_told_to_put_a_line_back() {
    let nothing = || Turn::answers(json!({ "cannot": null, "answers": [] }));
    let green = "+green";
    let turns = [
        finds_nothing(),
        solves(),
        nothing(),
        nothing(),
        Turn::fixes(green),
    ];
    let (stage, id) = office_in(conflicted(), turns).await;
    stage.until_held(id).await;
    change_by_hand(&stage);
    stage.world.truth().plan.tests_want = Some(green.into());
    let before = jobs(&stage).len();

    stage.wish(id, Wish::Go).await;

    let hold = stage.until_held(id).await;
    assert_eq!(needs_lines(&hold).len(), 1);
    let [fix] = &jobs(&stage)[before..] else {
        panic!("one more job");
    };
    assert!(is_missing(&fix.data, "lost_in_merge"));
    let remote = stage.world.truth().remote["feat/pay-1"].files.clone();
    assert!(!remote.contains("mine"), "{remote}");
}

#[tokio::test(start_paused = true)]
async fn a_line_that_the_user_left_out_of_their_own_merge_is_not_put_back() {
    let (stage, id) = asked_without_a_reason().await;
    stage.wish(id, Wish::TakeOver).await;
    stage.until(id, "quiet", |state| !state.is_busy).await;
    let files = change_by_hand(&stage);
    commit_by_hand(&stage, files);

    assert_eq!(stage.works.hand_back(id).await, Ok(()));

    is_asked_again(&stage, id).await;
}

fn commit_by_hand(stage: &Stage, files: String) {
    let mut truth = stage.world.truth();
    let folder = truth.folders.get_mut("feat/pay-1").expect("a folder");
    let newest = folder.commits.last().expect("a commit").sha.clone();
    folder.commits.push(Commit {
        sha: Sha("by hand".into()),
        parents: vec![newest, Sha("main".into())],
        files,
    });
}
