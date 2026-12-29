//! A merge of the main branch that waits in the work folder of a story: what the user sees of
//! it, and how they end it.

use crossterm::event::KeyCode;
use cruisectl::domain::half_merge::{
    ForgottenMerge, KeptWork, LateInMerge, MergeAt, MergeEnd, MergeEnded, MergeFolder, MergeMark,
    MergeStage, OpenInMerge, UndoneMerge, WaitingMerge,
};
use cruisectl::domain::put_aside::FirstOf;
use cruisectl::domain::work::{
    Hold, LostChange, LostFile, LostId, LostSeal, LostWhat, Phase, WorkView,
};
use cruisectl::domain::{Content, Sha, Snapshot, Subject};
use cruisectl::protocol::{ToEngine, ToUi};
use cruisectl::ui::app::Effect;

use super::detail_support::*;
use super::put_aside::assert_says;
use super::support::*;
use super::works_support::*;

const FOLDER: &str = "/home/alex/work/feat-PAY-155";

fn names(names: &[&str]) -> FirstOf<String> {
    FirstOf {
        first: names.iter().map(|name| (*name).into()).collect(),
        total: names.len(),
    }
}

fn waiting(stage: MergeStage) -> MergeFolder {
    MergeFolder {
        path: FOLDER.into(),
        waiting: Some(WaitingMerge {
            stage,
            files: names(&["src/tax.rs", "src/total.rs"]),
            commits: 2,
            in_the_way: None,
        }),
        kept: Ok(kept_work([])),
    }
}

fn kept_work<const N: usize>(kept: [KeptWork; N]) -> FirstOf<KeptWork> {
    FirstOf {
        first: kept.into(),
        total: N,
    }
}

fn kept_commit() -> KeptWork {
    KeptWork {
        id: Sha("1f0c2ab99".into()),
        title: "Open changes in feat/PAY-155".into(),
        date: Some(ago(4 * 24 * 60)),
        others: 0,
        is_on_branch: false,
    }
}

fn taken_over() -> KeptWork {
    KeptWork {
        id: Sha("20ab13c77".into()),
        title: "Round up".into(),
        is_on_branch: true,
        ..kept_commit()
    }
}

fn kept() -> MergeFolder {
    MergeFolder {
        waiting: None,
        kept: Ok(kept_work([kept_commit()])),
        ..waiting(MergeStage::InConflict)
    }
}

fn over(work: &mut WorkView) {
    work.phase = Phase::Dropped;
    work.has_begun = true;
}

fn at(s: &Snapshot) -> MergeAt {
    let work = &s.works.as_ref().expect("works")[0];
    MergeAt {
        repo: work.repo.clone(),
        branch: work.branch.clone(),
    }
}

/// Answers the next question, which has to be about the merge.
#[track_caller]
fn tell(ui: &mut Ui, folder: Result<Option<MergeFolder>, &str>) {
    let (ask, at) = ui.looks_for(now()).expect("a question");
    assert!(matches!(at, Subject::HalfMerge(_)), "{at:?}");
    let answer = folder.map(|folder| Box::new(Content::HalfMerge(folder.map(Box::new))));
    let answer = answer.map_err(Into::into);
    ui.app.on_message(ToUi::Look { ask, at, answer });
    ui.buffer();
}

/// The tab Agent of a story, with this in the work folder of its work.
#[track_caller]
fn tab(s: Snapshot, folder: Result<Option<MergeFolder>, &str>) -> Ui {
    let mut ui = open_work(s, red_page());
    tell(&mut ui, folder);
    ui
}

/// The page about it.
fn page_of(s: Snapshot, folder: &MergeFolder) -> Ui {
    let mut ui = tab(s, Ok(Some(folder.clone())));
    ui.size = (80, 45);
    ui.key(KeyCode::Enter);
    tell(&mut ui, Ok(Some(folder.clone())));
    ui
}

pub fn page(stage: MergeStage) -> Ui {
    page_of(one(over), &waiting(stage))
}

#[track_caller]
fn end(effects: &[Effect]) -> (u64, MergeAt, MergeEnd) {
    match effects {
        [Effect::Send(ToEngine::EndMerge { ask, at, how })] => (*ask, at.clone(), how.clone()),
        other => panic!("{other:?}"),
    }
}

fn answer(ui: &mut Ui, ask: u64, answer: Result<MergeEnded, &str>) {
    let answer = answer.map(Box::new).map_err(Into::into);
    ui.app.on_message(ToUi::EndMerge { ask, answer });
    ui.buffer();
}

fn nothing_late() -> LateInMerge {
    LateInMerge {
        taken_back: Vec::new(),
        rescued: names(&[]),
    }
}

fn undone() -> UndoneMerge {
    UndoneMerge {
        path: FOLDER.into(),
        to: Sha("77aa001".into()),
        kept: vec![Sha("1f0c2ab99".into())],
        commits: 0,
        is_agent_aside: false,
        left_out: names(&[]),
        late: nothing_late(),
    }
}

fn change(name: &str, what: LostWhat, is_gone: bool) -> LostChange {
    LostChange {
        file: LostFile {
            id: LostId(name.into()),
            name: name.into(),
        },
        seal: LostSeal("a".into()),
        what,
        is_gone,
        places: Vec::new(),
        elsewhere: Vec::new(),
        more: 0,
    }
}

fn open_in_merge() -> OpenInMerge {
    OpenInMerge {
        marks: names(&["src/tax.rs"]),
        lacking: FirstOf {
            first: vec![change("src/rate.rs", LostWhat::Lines, false)],
            total: 1,
        },
        uncommitted: names(&["src/total.rs"]),
    }
}

fn asks(mark: &str) -> MergeEnded {
    MergeEnded::Asks {
        open: open_in_merge(),
        mark: MergeMark(mark.into()),
    }
}

/// Whether what is known counts as old at once, on the page and then in the tab behind it.
#[track_caller]
fn assert_reads_again(ui: &mut Ui) {
    tell(ui, Ok(None));
    assert!(ui.shows("The work folder isn't there"), "{}", ui.text());
    ui.key(KeyCode::Esc);
    tell(ui, Ok(None));
    assert!(!ui.shows("merge of the main branch"), "{}", ui.text());
}

#[test]
fn the_tab_says_that_a_merge_waits() {
    let mut ui = tab(one(over), Ok(Some(waiting(MergeStage::InConflict))));
    assert!(ui.shows("A merge of the main branch isn't finished here."));
    assert!(hints(&ui).contains("Enter Merge"), "{}", hints(&ui));
    ui.key(KeyCode::Enter);
    assert!(ui.shows(FOLDER), "{}", ui.text());
}

#[test]
fn the_tab_says_what_is_kept() {
    let ui = tab(one(over), Ok(Some(kept())));
    assert_says(
        &ui,
        "1 commit is kept in the work folder, and no branch has it.",
    );
    assert!(hints(&ui).contains("Enter Kept work"), "{}", hints(&ui));
}

/// Most stories have neither, so there is nothing to say. Neither is there once a branch has all
/// that was kept.
#[test]
fn without_a_merge_the_tab_says_nothing() {
    let with = |kept| MergeFolder {
        waiting: None,
        kept,
        ..waiting(MergeStage::InConflict)
    };
    let nothing = with(Ok(kept_work([])));
    let on_a_branch = with(Ok(kept_work([taken_over()])));
    for folder in [None, Some(nothing), Some(on_a_branch)] {
        let mut ui = tab(one(over), Ok(folder));
        assert!(!ui.shows("merge of the main branch"), "{}", ui.text());
        assert!(!ui.shows("kept in the work folder"), "{}", ui.text());
        assert!(!hints(&ui).contains("Enter"), "{}", hints(&ui));
        ui.key(KeyCode::Enter);
        assert!(!ui.shows("Work folder of"), "{}", ui.text());
    }
}

#[test]
fn the_tab_only_counts_what_no_branch_has() {
    let folder = MergeFolder {
        kept: Ok(kept_work([taken_over(), kept_commit()])),
        ..kept()
    };
    let ui = tab(one(over), Ok(Some(folder)));
    assert_says(
        &ui,
        "1 commit is kept in the work folder, and no branch has it.",
    );
}

#[test]
fn kept_work_that_nobody_can_read_is_not_shown_as_none() {
    let unread = || Err("A name in it leads to\u{202e} no commit.".to_owned());
    let without = MergeFolder {
        kept: unread(),
        ..kept()
    };
    let with = MergeFolder {
        kept: unread(),
        ..waiting(MergeStage::InConflict)
    };
    for (folder, page) in [
        (with, "Undo puts all files back"),
        (without, "No merge waits"),
    ] {
        let ui = tab(one(over), Ok(Some(folder.clone())));
        let has_merge = folder.waiting.is_some();
        assert_eq!(ui.shows("A merge of the main branch isn't"), has_merge);
        assert_says(&ui, "couldn't read all that was kept in the work folder.");
        let ui = page_of(one(over), &folder);
        assert_says(&ui, page);
        assert_says(
            &ui,
            "couldn't read all that was kept here, so something can be missing.",
        );
        assert_says(&ui, "A name in it leads to no commit.");
    }
}

#[test]
fn a_look_that_failed_is_not_shown_as_fine() {
    let ui = tab(one(over), Err("Permission denied."));
    let text = ui.text();
    assert!(
        text.contains("couldn't see whether a merge waits"),
        "{text}"
    );
    assert!(text.contains("Permission denied."), "{text}");
}

/// Whoever drops a story and hands it over again gets a new work folder.
#[test]
fn only_the_newest_work_on_a_branch_has_the_folder() {
    let newer = |change: fn(&mut WorkView)| {
        let mut s = one(over);
        let works = works_in(&mut s);
        let mut other = works[0].clone();
        other.id = id(2);
        change(&mut other);
        works[0].since = ago(90);
        works.push(other);
        s
    };
    // How many of the two works have a merge to look at.
    let looks = |s: Snapshot| {
        let mut ui = detail(s, story(155));
        ui.size = (80, 90);
        ui.keys("3");
        let mut asked = 0;
        for _ in 0..4 {
            let Some((ask, at)) = ui.looks_for(now()) else {
                break;
            };
            asked += usize::from(matches!(at, Subject::HalfMerge(_)));
            let answer = Err("no".into());
            ui.app.on_message(ToUi::Look { ask, at, answer });
        }
        assert_eq!(ui.text().matches("couldn't see whether").count(), asked);
        asked
    };
    assert_eq!(looks(newer(|_| {})), 1, "both are over");
    assert_eq!(looks(newer(|work| work.phase = Phase::Checking)), 0);
    assert_eq!(looks(newer(|work| work.branch = "feat/other".into())), 2);
    assert_eq!(looks(newer(|work| work.repo = "shop/other".into())), 2);
}

/// While an agent works, its merge is none of the user's business.
#[test]
fn nobody_looks_while_an_agent_works() {
    let running = one(|work| work.has_begun = true);
    let not_begun = one(|work| {
        work.phase = Phase::Dropped;
        work.has_begun = false;
    });
    // It has no work folders.
    let demo = Snapshot {
        demo: true,
        ..one(over)
    };
    for s in [running, not_begun, demo] {
        let mut ui = open_work(s, red_page());
        let next = ui.looks_for(now()).map(|(_, at)| at);
        assert!(!matches!(next, Some(Subject::HalfMerge(_))), "{next:?}");
    }
}

#[test]
fn the_page_shows_all_that_is_known() {
    let mut folder = waiting(MergeStage::InConflict);
    let with_others = KeptWork {
        others: 3,
        ..kept_commit()
    };
    folder.kept = Ok(kept_work([with_others, taken_over()]));
    let ui = page_of(one(over), &folder);
    insta::assert_snapshot!("half_merge_page_80x45", ui.text());
}

#[test]
fn the_page_says_how_far_the_merge_is() {
    let stages = [
        (
            MergeStage::InConflict,
            "Somebody has to solve its conflicts.",
        ),
        (MergeStage::CutOff, "some files can be of the other side"),
        (MergeStage::Unchecked, "nobody has looked at how"),
    ];
    for (stage, text) in stages {
        let ui = page(stage);
        let words = ui.text().split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(words.contains(text), "{}", ui.text());
    }
}

/// The first of 200 files must not look like all of them.
#[test]
fn the_page_says_how_many_files_it_leaves_out() {
    let mut folder = waiting(MergeStage::InConflict);
    folder.waiting.as_mut().expect("a merge").files.total = 240;
    let ui = page_of(one(over), &folder);
    assert!(ui.shows("and 238 more"), "{}", ui.text());
}

#[test]
fn an_undo_needs_a_yes() {
    let s = one(over);
    let at = at(&s);
    let mut ui = page(MergeStage::InConflict);
    assert_eq!(ui.keys("u"), []);
    insta::assert_snapshot!("half_merge_undo_80x45", ui.text());
    assert_eq!(ui.keys("n"), []);
    assert!(ui.shows(FOLDER), "the page is still there");

    ui.click("u Undo");
    let (ask, its, how) = end(&ui.keys("y"));
    assert_eq!((its, how), (at, MergeEnd::Undo));
    assert_says(&ui, "Undoing the merge...");

    answer(&mut ui, ask, Ok(MergeEnded::Undone(undone())));
    assert_says(&ui, "The merge is undone.");
    assert!(!ui.shows("Undoing the merge"), "{}", ui.text());
    assert_reads_again(&mut ui);
}

/// The question comes where the keys were, so the second click of whoever saw nothing happen
/// lands on it.
#[test]
fn a_second_click_undoes_no_merge() {
    let open = || page(MergeStage::InConflict);
    let (left, row) = open().place_of("u Undo");
    for column in left..left + 6 {
        for after in [450, 700, 1500] {
            let effects = open().click_again((column, row), after);
            let is_end =
                |effect: &Effect| matches!(effect, Effect::Send(ToEngine::EndMerge { .. }));
            assert!(
                !effects.iter().any(is_end),
                "{column}, {after} ms: {effects:?}"
            );
        }
    }
}

#[test]
fn it_says_all_that_the_undo_has_done() {
    let undone = UndoneMerge {
        commits: 2,
        is_agent_aside: true,
        left_out: names(&[".env"]),
        late: LateInMerge {
            taken_back: vec![Sha("5e5e5e5".into())],
            rescued: names(&["src/tax.rs.rescued"]),
        },
        ..undone()
    };
    let mut ui = page(MergeStage::InConflict);
    ui.size = (200, 45);
    ui.keys("u");
    let (ask, ..) = end(&ui.keys("y"));
    answer(&mut ui, ask, Ok(MergeEnded::Undone(undone)));
    for text in [
        "2 commits left the branch",
        "1f0c2ab",
        ":saved",
        ".env",
        "src/tax.rs.rescued",
        "5e5e5e5",
    ] {
        assert_says(&ui, text);
    }
}

#[test]
fn what_is_still_open_comes_before_the_yes() {
    let mut ui = page(MergeStage::InConflict);
    let (ask, _, how) = end(&ui.keys("a"));
    assert_eq!(how, MergeEnd::Forget(None));
    assert_says(&ui, "Looking at what is still open...");

    answer(&mut ui, ask, Ok(asks("one")));
    insta::assert_snapshot!("half_merge_open_80x45", ui.text());
    let (ask, _, how) = end(&ui.keys("y"));
    assert_eq!(how, MergeEnd::Forget(Some(MergeMark("one".into()))));

    // It has changed since.
    answer(&mut ui, ask, Ok(asks("two")));
    assert!(ui.shows("has changed since"), "{}", ui.text());
    let (ask, _, how) = end(&ui.keys("y"));
    assert_eq!(how, MergeEnd::Forget(Some(MergeMark("two".into()))));

    let forgotten = ForgottenMerge {
        path: FOLDER.into(),
        kept: Vec::new(),
        late: nothing_late(),
    };
    answer(&mut ui, ask, Ok(MergeEnded::Forgotten(forgotten)));
    assert_says(&ui, "The merge counts as sorted out.");
    assert_reads_again(&mut ui);
}

/// Nothing of the main branch is lacking in some of these files, so nobody is told so.
#[test]
fn each_open_file_is_named_for_what_it_is() {
    let changes = vec![
        change("lines.rs", LostWhat::Lines, false),
        change("gone.rs", LostWhat::Besides, true),
        change("both.rs", LostWhat::Besides, false),
        change("long.rs", LostWhat::TooLong, false),
        change("long-gone.rs", LostWhat::TooLong, true),
    ];
    let open = OpenInMerge {
        marks: names(&[]),
        lacking: FirstOf {
            first: changes,
            total: 9,
        },
        uncommitted: names(&[]),
    };
    let mark = MergeMark("one".into());
    let mut ui = page(MergeStage::InConflict);
    let (ask, ..) = end(&ui.keys("a"));
    answer(&mut ui, ask, Ok(MergeEnded::Asks { open, mark }));
    assert_says(
        &ui,
        "2 files may lack something of the main branch, and your next commit would take that \
         back: - lines.rs (lines) - gone.rs (not there)",
    );
    assert_says(
        &ui,
        "1 file has all of the main branch, but also something that neither side had: - both.rs",
    );
    assert_says(
        &ui,
        "2 files took too long to compare, so nobody knows whether they lack something: - \
         long.rs - long-gone.rs",
    );
    assert_says(&ui, "4 more files aren't named here");
}

#[test]
fn one_file_that_took_too_long_is_one_file() {
    let open = OpenInMerge {
        lacking: FirstOf {
            first: vec![change("long.rs", LostWhat::TooLong, false)],
            total: 1,
        },
        ..open_in_merge()
    };
    let mark = MergeMark("one".into());
    let mut ui = page(MergeStage::InConflict);
    let (ask, ..) = end(&ui.keys("a"));
    answer(&mut ui, ask, Ok(MergeEnded::Asks { open, mark }));
    assert_says(
        &ui,
        "1 file took too long to compare, so nobody knows whether it lacks something:",
    );
}

#[test]
fn the_question_says_how_many_files_it_leaves_out() {
    let all = ["a.rs", "b.rs", "c.rs", "d.rs", "e.rs", "f.rs", "g.rs"];
    let open = OpenInMerge {
        marks: names(&all),
        ..open_in_merge()
    };
    let mark = MergeMark("one".into());
    let mut ui = page(MergeStage::InConflict);
    let (ask, ..) = end(&ui.keys("a"));
    answer(&mut ui, ask, Ok(MergeEnded::Asks { open, mark }));
    assert_says(&ui, "7 files have marks of a conflict: - a.rs");
    assert_says(&ui, "- e.rs - and 2 more");
}

#[test]
fn it_says_all_that_was_there_when_the_merge_was_forgotten() {
    let forgotten = ForgottenMerge {
        path: FOLDER.into(),
        kept: vec![Sha("1f0c2ab99".into())],
        late: LateInMerge {
            taken_back: vec![Sha("5e5e5e5".into())],
            rescued: names(&["src/tax.rs.cruisectl-1"]),
        },
    };
    let mut ui = page(MergeStage::InConflict);
    ui.size = (200, 45);
    let (ask, ..) = end(&ui.keys("a"));
    answer(&mut ui, ask, Ok(MergeEnded::Forgotten(forgotten)));
    for text in [
        "had kept files as 1f0c2ab",
        "5e5e5e5",
        "src/tax.rs.cruisectl-1",
    ] {
        assert_says(&ui, text);
    }
}

/// No screen names these files later, so a key that was meant for something else must not take
/// them away.
#[test]
fn files_beside_others_are_named_until_the_user_has_read_it() {
    let undone = || UndoneMerge {
        late: LateInMerge {
            taken_back: Vec::new(),
            rescued: names(&["src/tax.rs.cruisectl-1"]),
        },
        ..undone()
    };
    for is_page_open in [true, false] {
        let mut ui = page(MergeStage::InConflict);
        ui.keys("u");
        let (ask, ..) = end(&ui.keys("y"));
        if !is_page_open {
            ui.key(KeyCode::Esc);
        }
        answer(&mut ui, ask, Ok(MergeEnded::Undone(undone())));
        for key in ['j', 'n', 'u'] {
            assert_eq!(ui.keys(&key.to_string()), []);
            assert_says(&ui, "- src/tax.rs.cruisectl-1");
        }
        ui.key(KeyCode::Esc);
        assert_says(&ui, "- src/tax.rs.cruisectl-1");
        assert_says(&ui, FOLDER);
        assert!(!hints(&ui).contains("No"), "{}", hints(&ui));
        if is_page_open {
            ui.keys("y");
        } else {
            ui.click("I have read it");
        }
        assert!(!ui.shows("src/tax.rs.cruisectl-1"), "{}", ui.text());
        assert_eq!(ui.shows("Undo puts all files back"), is_page_open);
    }
}

#[test]
fn many_files_beside_others_are_not_all_named() {
    let undone = UndoneMerge {
        late: LateInMerge {
            taken_back: Vec::new(),
            rescued: FirstOf {
                first: (1..=9).map(|n| format!("{n}.rs.cruisectl-1")).collect(),
                total: 40,
            },
        },
        left_out: FirstOf {
            total: 12,
            ..names(&["one.key", "two.key", "three.key", "four.key"])
        },
        ..undone()
    };
    let mut ui = page(MergeStage::InConflict);
    ui.size = (200, 45);
    ui.keys("u");
    let (ask, ..) = end(&ui.keys("y"));
    answer(&mut ui, ask, Ok(MergeEnded::Undone(undone)));
    assert_says(&ui, "one.key, two.key, three.key and 9 more");
    // The user can still find the others.
    let all = "- 5.rs.cruisectl-1 - 6.rs.cruisectl-1 - 7.rs.cruisectl-1 - 8.rs.cruisectl-1 \
        - 9.rs.cruisectl-1 - and 31 more";
    assert_says(&ui, all);
    assert_says(&ui, "Their names end in \".cruisectl-\" and a number.");
}

/// It is only to be read, so it needs no engine.
#[test]
fn files_beside_others_stay_named_when_the_engine_goes() {
    let undone = UndoneMerge {
        late: LateInMerge {
            taken_back: Vec::new(),
            rescued: names(&["src/tax.rs.cruisectl-1"]),
        },
        ..undone()
    };
    let mut ui = page(MergeStage::InConflict);
    ui.keys("u");
    let (ask, ..) = end(&ui.keys("y"));
    answer(&mut ui, ask, Ok(MergeEnded::Undone(undone)));
    ui.app.on_disconnect();
    ui.buffer();
    assert_says(&ui, "- src/tax.rs.cruisectl-1");
    ui.keys("y");
    assert!(!ui.shows("src/tax.rs.cruisectl-1"), "{}", ui.text());
}

/// There is no yes in it.
#[test]
fn a_long_list_of_files_says_that_it_goes_on() {
    let undone = UndoneMerge {
        late: LateInMerge {
            taken_back: Vec::new(),
            rescued: FirstOf {
                first: (1..=60).map(|n| format!("{n}.rs.cruisectl-1")).collect(),
                total: 60,
            },
        },
        ..undone()
    };
    let mut ui = page(MergeStage::InConflict);
    ui.keys("u");
    let (ask, ..) = end(&ui.keys("y"));
    answer(&mut ui, ask, Ok(MergeEnded::Undone(undone)));
    assert_says(&ui, "Read to the end, then you can close it.");
    ui.keys("y");
    assert_says(&ui, "Read to the end, then you can close it.");
}

#[test]
fn without_an_engine_the_user_hears_why() {
    let mut ui = page(MergeStage::InConflict);
    ui.app.on_disconnect();
    assert_eq!(ui.keys("a"), []);
    assert!(!ui.shows("Looking at what is still open"), "{}", ui.text());
    assert_says(&ui, "engine");
}

/// The engine may take a while, and nobody has to wait on the page.
#[test]
fn the_question_also_comes_once_the_page_is_closed() {
    let mut ui = page(MergeStage::InConflict);
    let (ask, ..) = end(&ui.keys("a"));
    ui.key(KeyCode::Esc);
    answer(&mut ui, ask, Ok(asks("one")));
    assert!(ui.shows("Count the merge in feat/PAY-155"), "{}", ui.text());
    let (_, _, how) = end(&ui.keys("y"));
    assert_eq!(how, MergeEnd::Forget(Some(MergeMark("one".into()))));
}

#[test]
fn a_no_to_what_is_open_ends_nothing() {
    let mut ui = page(MergeStage::InConflict);
    let (ask, ..) = end(&ui.keys("a"));
    answer(&mut ui, ask, Ok(asks("one")));
    assert_eq!(ui.keys("n"), []);
    assert!(ui.shows(FOLDER), "{}", ui.text());
}

#[test]
fn it_says_why_it_was_not_ended() {
    let mut ui = page(MergeStage::InConflict);
    ui.keys("u");
    let (ask, ..) = end(&ui.keys("y"));
    answer(&mut ui, ask, Err("A terminal is open in this work folder."));
    assert_says(&ui, "A terminal is open in this work folder.");
    assert_reads_again(&mut ui);
}

/// Only one of these at a time, or the second would be about something else than was read.
#[test]
fn nothing_is_asked_twice() {
    let mut ui = page(MergeStage::InConflict);
    end(&ui.keys("a"));
    assert_eq!(ui.keys("a"), []);
    assert_says(&ui, "Wait for its answer.");
}

#[test]
fn if_the_engine_goes_nobody_knows_how_it_ended() {
    let mut ui = page(MergeStage::InConflict);
    ui.keys("u");
    end(&ui.keys("y"));
    ui.app.on_disconnect();
    assert_says(&ui, "the merge may be undone already");

    let mut ui = page(MergeStage::InConflict);
    end(&ui.keys("a"));
    ui.app.on_disconnect();
    assert!(!ui.shows("Looking at what is still open"), "{}", ui.text());
}

/// The engine would refuse it, so the page says what to do first.
#[test]
fn what_cannot_be_ended_now_says_why() {
    let mut folder = waiting(MergeStage::InConflict);
    let merge = folder.waiting.as_mut().expect("a merge");
    merge.in_the_way = Some("A rebase is open here. Finish it first.".into());
    let mut blocked = page_of(one(over), &folder);

    let taken = one(|work| {
        work.has_begun = true;
        work.hold = Some(Hold::TakenOver);
    });
    let mut taken = page_of(taken, &waiting(MergeStage::InConflict));

    let on_page = "This merge can't be ended now. The page says why.";
    let drop_first = "Drop the work first, with x on the Agent tab.";
    for (ui, why, says, in_menu) in [
        (
            &mut blocked,
            "A rebase is open here. Finish it first.",
            on_page,
            "the page says why",
        ),
        (
            &mut taken,
            "Drop the work first",
            drop_first,
            "drop the work first",
        ),
    ] {
        assert!(ui.shows(why), "{}", ui.text());
        assert_keys_say(ui, says, in_menu);
    }
}

/// The same keys mean something else behind the page, so they never lead there.
#[track_caller]
fn assert_keys_say(ui: &mut Ui, says: &str, in_menu: &str) {
    ui.app.on_message(can_undo(7, "Moved PAY-148"));
    assert!(!ui.hints().contains("u Undo"), "{}", ui.text());
    assert!(!ui.hints().contains("a Sorted out"), "{}", ui.text());
    for key in ["u", "a"] {
        ui.keys("k");
        assert_eq!(ui.keys(key), []);
        assert_says(ui, says);
        assert!(!ui.shows("Close this page first"), "{}", ui.text());
        assert!(!ui.shows("Undo the merge"), "{}", ui.text());
    }

    ui.size = (80, 250);
    ui.key(KeyCode::Char(' '));
    for name in ["Undo", "Sorted out"] {
        let lines = ui.lines();
        let mut named = lines
            .iter()
            .map(|line| line.trim_start_matches([' ', '❯']))
            .filter(|line| line.starts_with(name));
        let row = named.next().unwrap_or_else(|| panic!("{}", ui.text()));
        assert!(row.contains(in_menu), "{row}");
        assert_eq!(named.next(), None);
    }
}

/// Somebody has ended it meanwhile, for example in another window.
#[test]
fn a_merge_that_is_gone_has_no_keys() {
    let mut ui = page(MergeStage::InConflict);
    let later = now() + jiff::SignedDuration::from_secs(21);
    let (ask, at) = ui.looks_for(later).expect("a question");
    let answer = Ok(Box::new(Content::HalfMerge(Some(Box::new(kept())))));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    ui.buffer();
    assert!(ui.shows("No merge waits here."), "{}", ui.text());
    assert_keys_say(&mut ui, "No merge waits here.", "no merge waits here");

    let mut ui = page(MergeStage::InConflict);
    let (ask, at) = ui.looks_for(later).expect("a question");
    let answer = Ok(Box::new(Content::HalfMerge(None)));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    ui.buffer();
    let says = "The work folder isn't there any more.";
    assert_keys_say(&mut ui, says, "the work folder is gone");
}

#[test]
fn escape_leads_back_to_the_story() {
    let mut ui = page(MergeStage::InConflict);
    ui.key(KeyCode::Esc);
    assert!(ui.shows("A merge of the main branch isn't finished here."));
}
