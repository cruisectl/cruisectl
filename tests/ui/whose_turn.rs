//! Whose turn the page of a story says that it is.

use cruisectl::domain::work::{Hold, Phase, Step};
use cruisectl::domain::*;

use super::detail_support::*;
use super::lists::{assert_order, assert_shows};
use super::support::*;
use super::works_support::*;

const NEEDS_YOU: &str = "Needs you";
const NEXT: &str = "Next";

fn overview(s: Snapshot, number: u32) -> Ui {
    tab(s, story(number), "1")
}

fn has_heading(ui: &Ui, heading: &str) -> bool {
    body(ui)
        .iter()
        .any(|line| line.trim_matches(['❯', ' ']) == heading)
}

fn blocked(by: MergeBlock) -> MergeState {
    MergeState::Blocked {
        by: vec![by],
        gaps: Vec::new(),
    }
}

/// #83 of Alex is approved by everybody and clean.
fn approved(merge: MergeState) -> Snapshot {
    with(|s| {
        let clean = pr_in(s, 88).clean.clone();
        let pr = pr_in(s, 83);
        pr.clean = clean;
        for review in &mut pr.reviewers {
            review.verdict = Verdict::Approved;
        }
        pr.merge = merge;
    })
}

fn closed() -> Snapshot {
    with(|s| pr_in(s, 85).state = PrState::Closed(now()))
}

fn stories_in_many_states() -> Vec<(String, Snapshot, u32)> {
    let demo = [129, 130, 133, 139, 142, 148, 151, 155, 157, 158, 160, 161];
    let demo = demo.map(|number| (format!("PAY-{number}"), snapshot(), number));
    let session = |state: SessionState| {
        let s = with(|s| session_in(s, 151).state = state.clone());
        (format!("{state:?}"), s, 151)
    };
    let sessions = [
        SessionState::Working,
        SessionState::Running { quiet_since: None },
        SessionState::Running {
            quiet_since: Some(ago(9)),
        },
        SessionState::Finished,
        SessionState::Failed("x".into()),
        SessionState::Stalled,
        SessionState::Ended(How::Stopped),
        SessionState::Ended(How::EngineStopped),
        SessionState::Ended(How::EngineLost),
        waiting(Wants::Answer),
        waiting(Wants::Turn),
        waiting(Wants::GoOn),
        limited(true),
        limited(false),
    ];
    let wants_changes = with(|s| pr_in(s, 83).reviewers[0].verdict = Verdict::ChangesRequested);
    let conflict = with(|s| pr_in(s, 83).merge = blocked(MergeBlock::Conflict));
    let prs = [
        ("no agent", with(|s| s.sessions.clear()), 151),
        ("mergeable", approved(MergeState::Ready), 133),
        ("in the queue", approved(blocked(MergeBlock::InQueue)), 133),
        ("changes wanted", wants_changes, 133),
        ("conflict", conflict, 133),
        (
            "merged",
            with(|s| pr_in(s, 85).state = PrState::Merged(now())),
            139,
        ),
        ("closed", closed(), 139),
    ];
    let unclear = with(|s| session_in(s, 151).story = StoryKey("PAY-157".into()));
    let later = with(|s| story_in(s, 157).sprint = None);
    let with_pr = with(|s| {
        let pr = pr_in(s, 83);
        pr.story = Some(StoryKey("PAY-157".into()));
        pr.branch = "PAY-157-x".into();
    });
    let unclear = [
        ("unclear, an agent is at it", unclear, 157),
        ("unclear, not in this sprint", later, 157),
        ("unclear, with a pull request", with_pr, 157),
    ];
    let phases = [
        Phase::Queued,
        Phase::Doing(Step::Build),
        Phase::Checking,
        Phase::Clean,
        Phase::WithTeam,
    ];
    let work = |name: &str, change: &dyn Fn(&mut _)| (name.to_string(), one(|w| change(w)), 155);
    let works = [
        work("paused", &|w| w.hold = Some(Hold::Paused)),
        work("taken over", &|w| w.hold = Some(Hold::TakenOver)),
        work("asks", &|w| w.hold = Some(asks_about_tests())),
        work("stuck", &|w| w.trouble = Some("x".into())),
    ];
    let mut done = one(|w| w.hold = Some(asks_about_tests()));
    done_in(&mut done, 155);

    let mut all = Vec::from(demo);
    all.extend(sessions.map(session));
    all.extend(
        prs.into_iter()
            .chain(unclear)
            .map(|(name, s, number)| (name.into(), s, number)),
    );
    all.extend(phases.map(|phase| (format!("{phase:?}"), one(|w| w.phase = phase), 155)));
    all.extend(works);
    all.push(("done, asks".into(), done, 155));
    all
}

/// Puts a story where the board has those that are done.
fn done_in(s: &mut Snapshot, number: u32) {
    let done = story_in(s, 130).status.clone();
    story_in(s, number).status = done;
}

fn story_in(s: &mut Snapshot, number: u32) -> &mut Story {
    let key = StoryKey(format!("PAY-{number}"));
    let mut stories = s.stories.iter_mut();
    stories
        .find(|story| story.key == key)
        .expect("a known story")
}

/// The heading has the name of the group in My work, and of the number at the top. What the
/// page adds to that is in the next test.
#[test]
fn a_story_needs_the_user_on_its_page_and_in_my_work() {
    let mut wrong = Vec::new();
    for (name, s, number) in stories_in_many_states() {
        let key = StoryKey(format!("PAY-{number}"));
        let of_story = |item: &ItemRef| match item {
            ItemRef::Story(of) => *of == key,
            ItemRef::Pr(id) => {
                let mut prs = s.prs.iter();
                prs.any(|pr| pr.id == *id && pr.story.as_ref() == Some(&key))
            }
            _ => false,
        };
        let list = work_list(&s).needs_you;
        let expected = list.iter().find(|x| of_story(&x.item));
        let expected = expected.map(|x| x.reason.clone());
        let ui = overview(s, number);
        let is_there = has_heading(&ui, NEEDS_YOU);
        if is_there != expected.is_some() {
            wrong.push(format!("{name}: My work {expected:?}, page {is_there}"));
        }
        let rows = body(&ui);
        let below_tabs = rows.iter().skip_while(|row| !row.trim().is_empty()).skip(1);
        let mut first_part = below_tabs.take_while(|row| !row.trim().is_empty());
        let has_sign = first_part.any(|row| row.trim().starts_with("! "));
        assert!(is_there || !has_sign, "{name}\n{}", ui.text());
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// My work has these below "To do", with everything else that the user is at. On its own
/// page, the pull request of the user stands still until they have done it.
#[test]
fn the_page_also_names_what_holds_up_a_pull_request_of_the_user() {
    let run = |state| {
        with(|s| {
            let head = pr_in(s, 83).head.0.clone();
            s.runs.push(run_of(501, state, &head, 5));
        })
    };
    let blocks = |block: MergeBlock| {
        with(|s| {
            let pr = pr_in(s, 83);
            pr.reviewers.clear();
            pr.merge = blocked(block);
        })
    };
    let of_ai = with(|s| {
        let flaw = Flaw::OpenAiRemark(RemarkId("AI_1".into()));
        pr_in(s, 83).clean = Cleanliness::NotClean {
            flaws: vec![flaw],
            gaps: Vec::new(),
        };
    });
    for (s, number, what) in [
        (with(|s| s.sessions.clear()), 148, "Fix the checks of #90"),
        (blocks(MergeBlock::Behind), 133, "Bring #83 up to date"),
        (
            blocks(MergeBlock::ReviewMissing),
            133,
            "Ask for a review of #83",
        ),
        (run(RunState::Cancelled), 133, "Run again for #83: CI"),
        (run(RunState::ActionRequired), 133, "Look at CI on GitHub"),
        (run(RunState::Other), 133, "Look at CI on GitHub"),
        (of_ai, 133, "Look at 1 comment of an AI on #83"),
    ] {
        let key = StoryKey(format!("PAY-{number}"));
        let needs = work_list(&s).needs_you;
        let is_there = needs.iter().any(|x| x.item == ItemRef::Story(key.clone()));
        assert!(!is_there, "{what}: {needs:?}");
        assert_order(&overview(s, number), &[NEEDS_YOU, &format!("! {what}")]);
    }
}

#[test]
fn what_nobody_waits_for_is_only_the_next_step() {
    let merged = with(|s| pr_in(s, 85).state = PrState::Merged(now()));
    for (s, number, what) in [
        (snapshot(), 155, "Start the story"),
        (snapshot(), 158, "Take the story"),
        (merged, 139, "Move the story to Done"),
        (
            closed(),
            139,
            "Go on with the story, #85 was closed without a merge",
        ),
    ] {
        let ui = overview(s, number);
        assert_order(&ui, &[NEXT, what]);
        assert!(!ui.shows("! "), "{}", ui.text());
        assert!(!ui.shows("Waiting for"), "{}", ui.text());
        assert!(!ui.shows("Anyone"), "{}", ui.text());
    }
}

/// A second try goes on, so the first one doesn't say what comes next.
#[test]
fn a_closed_pull_request_beside_an_open_one_says_nothing() {
    let mut s = closed();
    let open = Pr {
        id: pr_id(99),
        state: PrState::Open,
        reviewers: Vec::new(),
        remarks: Some(Vec::new()),
        checks: Vec::new(),
        merge: MergeState::Unknown(vec![Gap::NotReadYet]),
        ..pr_in(&mut s, 85).clone()
    };
    s.prs.push(open);
    s.runs.clear();
    let ui = overview(s, 139);

    assert_eq!(turn(&ui, "Next"), "Go on with the story");
}

#[test]
fn in_the_merge_queue_it_is_the_turn_of_github() {
    let ui = overview(approved(blocked(MergeBlock::InQueue)), 133);

    let row = "○ GitHub        Merges #83 when its turn comes";
    assert_order(&ui, &["Waiting for others", row]);
    assert!(!ui.shows("Go on with the story"), "{}", ui.text());
}

#[test]
fn a_done_story_still_tells_that_its_agent_asks() {
    let mut s = one(|work| work.hold = Some(asks_about_tests()));
    done_in(&mut s, 155);
    let ui = overview(s, 155);

    assert_order(&ui, &[NEEDS_YOU, "! Answer claude", "! Build"]);
    assert!(!ui.shows("Nobody"), "{}", ui.text());
}

/// The user has changed the text, and Jira doesn't have it yet.
fn edited(number: u32) -> Snapshot {
    with(|s| {
        s.edits = vec![UnsavedEdit {
            story: story_in(s, number).id.clone(),
            key: StoryKey(format!("PAY-{number}")),
            title: "Retry".into(),
            stage: EditStage::Writing,
            is_on_disk: true,
        }];
    })
}

#[test]
fn a_step_is_offered_also_if_the_user_has_to_do_nothing() {
    let step = "Go on with your change";
    let ui = overview(edited(130), 130);
    assert_order(&ui, &[NEXT, "This story is done.", step, "Facts"]);
    assert!(!ui.shows("Nobody."), "{}", ui.text());

    let ui = overview(edited(133), 133);
    assert_order(&ui, &["Waiting for others", "○ Lena", step, "Facts"]);
    assert!(!has_heading(&ui, NEEDS_YOU), "{}", ui.text());
}

#[test]
fn a_paused_agent_can_go_on_from_the_first_tab() {
    let mut ui = overview(one(|work| work.hold = Some(Hold::Paused)), 155);
    let step = "3  See how it stands";
    assert_order(&ui, &[NEEDS_YOU, "! Let claude go on", step]);
    assert!(hints(&ui).contains("3 See how it stands"), "{}", hints(&ui));

    ui.double_click("See how it stands");
    assert!(open_tab(&ui).contains("Agent"), "{}", ui.text());
}

#[test]
fn an_agent_in_a_terminal_has_the_sign_of_what_is_seen() {
    let of = |quiet_since| {
        let running = SessionState::Running { quiet_since };
        overview(with(|s| session_in(s, 151).state = running), 151)
    };
    assert_shows(&of(None), &["● claude        Runs"]);
    assert_shows(&of(Some(ago(9))), &["~ claude        Is quiet"]);
}

/// Names come from GitHub and Jira.
#[test]
fn nobody_becomes_the_user_by_a_name() {
    let s = with(|s| {
        let pr = pr_in(s, 85);
        pr.remarks = Some(Vec::new());
        for review in &mut pr.reviewers {
            review.person.name = "You".into();
        }
        for run in &mut s.runs {
            run.workflow = "You".into();
        }
    });
    let ui = overview(s, 139);

    assert!(!has_heading(&ui, NEEDS_YOU), "{}", ui.text());
    let rows = ["○ You           Review #85", "● You           Runs for #85"];
    assert_order(&ui, &["Waiting for others", rows[0]]);
    assert_shows(&ui, &rows);
}
