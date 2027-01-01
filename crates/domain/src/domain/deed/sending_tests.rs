//! Sending the pull request of an agent to the team.

use super::*;
use crate::domain::fixtures::work;
use crate::domain::samples::{pr_id, snapshot_of_deeds, to_team};
use crate::domain::work::{
    Change, FindingId, Hold, LeftOver, Need, Open, OrderId, Phase, Standstill, Step, Told, WeakId,
    WorkView,
};
use crate::domain::{
    AboutWork, ChangeSize, Cleanliness, Flaw, Gap, HowBig, Most, Pr, RemarkId, Sha, Snapshot,
    ToTeam,
};

const HEAD: &str = "a1b2c3d4e5";

fn errand() -> Errand {
    let team = ToTeam {
        work: Some(AboutWork::default()),
        ..ToTeam::default()
    };
    Errand {
        team: Some(team),
        ..Deed::SetDraft {
            pr: pr_id(),
            head: Sha(HEAD.into()),
            draft: false,
        }
        .into()
    }
}

fn clean() -> Cleanliness {
    Cleanliness::Clean(Sha(HEAD.into()))
}

fn a_work(phase: Phase) -> WorkView {
    WorkView {
        pr: Some(pr_id()),
        ..work("PAY-1", phase, 1)
    }
}

fn with(clean: Cleanliness, work: Option<WorkView>) -> Snapshot {
    Snapshot {
        works: Some(work.into_iter().collect()),
        ..snapshot_of_deeds(|pr| Pr { clean, ..pr })
    }
}

fn asks(errand: &Errand, s: &Snapshot) -> (String, Option<String>) {
    match question_about(errand, s) {
        Some(Ask::Yes(text)) => (text, None),
        Some(Ask::Word { question, word }) => (question, Some(word)),
        None => panic!("no question"),
    }
}

fn order(text: &str) -> Open {
    let (id, text) = (OrderId(1), text.into());
    Open::Wish { id, text }
}

fn left() -> LeftOver {
    LeftOver {
        orders: vec![order("Rename x")],
        change: Change::Yes,
        ..LeftOver::default()
    }
}

#[test]
fn a_clean_work_needs_only_a_yes() {
    let (text, word) = asks(&errand(), &with(clean(), Some(a_work(Phase::Clean))));
    assert_eq!(word, None);
    assert_eq!(text.lines().count(), 1, "{text}");
}

/// It isn't theirs, so nobody but the user can say that it's fine all the same.
#[test]
fn a_big_change_of_an_agent_needs_the_word() {
    let mut errand = errand();
    let mut set = |lines| {
        let size = ChangeSize {
            lines,
            files: 3,
            ..ChangeSize::default()
        };
        let most = Most::Set(400);
        errand.team.as_mut().expect("notes").size = HowBig::Known { size, most };
        errand.clone()
    };
    let (big, small) = (set(401), set(400));
    let its = with(clean(), Some(a_work(Phase::Clean)));
    let (text, word) = asks(&big, &its);
    assert_eq!(word.as_deref(), Some("override"));
    assert!(
        text.contains("\nIt is a big change: 401 lines in 3 files."),
        "{text}"
    );
    assert_eq!(asks(&small, &its).1, None);

    // Their own is only named.
    let (text, word) = asks(&big, &with(clean(), None));
    assert_eq!(word, None);
    assert!(text.contains("It is a big change"), "{text}");
}

#[test]
fn an_override_names_every_flaw() {
    let not_clean = Cleanliness::NotClean {
        flaws: vec![
            Flaw::Conflict,
            Flaw::CheckFailed("lint".into()),
            Flaw::CheckCancelled("test".into()),
            Flaw::OpenAiRemark(RemarkId("r1".into())),
        ],
        gaps: vec![Gap::StillRunning("build".into())],
    };
    let s = with(not_clean.clone(), Some(a_work(Phase::Clean)));
    let (text, word) = asks(&errand(), &s);
    assert_eq!(word.as_deref(), Some("override"));
    let Cleanliness::NotClean { flaws, gaps } = not_clean else {
        unreachable!()
    };
    let all = flaws.iter().map(ToString::to_string);
    for one in all.chain(gaps.iter().map(ToString::to_string)) {
        assert!(text.contains(&format!("\n- {one}")), "{one} in {text}");
    }
    let end = "\nType override to send it all the same.";
    assert!(text.ends_with(end), "{text}");

    // It is their own work, and nothing here promises that it's clean.
    let (_, word) = asks(
        &errand(),
        &with(Cleanliness::NotClean { flaws, gaps }, None),
    );
    assert_eq!(word, None);
}

#[test]
fn a_work_that_is_not_done_needs_the_word() {
    let doing = WorkView {
        step: Some(Step::Fix),
        ..a_work(Phase::Doing(Step::Fix))
    };
    let held = |hold| WorkView {
        hold: Some(hold),
        ..a_work(Phase::Checking)
    };
    let rounds = held(Hold::Needs(Need::RoundsUsed(vec![order("Rename x")])));
    let paused = WorkView {
        hold: Some(Hold::Paused),
        ..a_work(Phase::Clean)
    };
    let unpushed = WorkView {
        left: Some(left()),
        ..a_work(Phase::Clean)
    };
    let all = [
        (
            doing,
            "cruisectl still works on it: fixing what is open. That stops then.",
        ),
        (
            a_work(Phase::Checking),
            "cruisectl hasn't looked at it to the end.",
        ),
        (
            held(Hold::Weakened(vec![WeakId("w".into())])),
            "It has a question for you: 1 change may weaken the checks.",
        ),
        (rounds, "Rename x"),
        (paused, "You have paused it."),
        (
            unpushed,
            "GitHub doesn't have everything of it. Left behind: \"Rename x\" isn't done",
        ),
    ];
    for (work, words) in all {
        let phase = work.phase;
        let (text, word) = asks(&errand(), &with(clean(), Some(work)));
        assert_eq!(word.as_deref(), Some("override"), "{phase:?} {words}");
        assert!(text.contains(words), "{words} in {text}");
    }
}

#[test]
fn whoever_has_the_folder_knows_what_they_send() {
    let taken = WorkView {
        hold: Some(Hold::TakenOver),
        ..a_work(Phase::Checking)
    };
    let (text, word) = asks(&errand(), &with(clean(), Some(taken.clone())));
    assert_eq!(word, None);
    assert!(text.contains("You have its work folder."), "{text}");
    let (_, word) = asks(&errand(), &with(Cleanliness::Unknown(vec![]), Some(taken)));
    assert_eq!(word.as_deref(), Some("override"));
}

/// The user has decided to go on without it, or the settings have.
#[test]
fn a_missing_review_by_copilot_alone_needs_no_word() {
    let copilot = Gap::AiReviewPending("copilot-pull-request-reviewer".into());
    let s = |gaps| with(Cleanliness::Unknown(gaps), Some(a_work(Phase::Clean)));
    let (text, word) = asks(&errand(), &s(vec![copilot.clone()]));
    assert_eq!(word, None);
    assert!(text.contains(&copilot.to_string()), "{text}");
    let (_, word) = asks(&errand(), &s(vec![copilot, Gap::NoCheckRan]));
    assert_eq!(word.as_deref(), Some("override"));
}

#[test]
fn a_work_that_is_over_asks_for_no_word() {
    for phase in [Phase::Merged, Phase::Dropped] {
        let s = with(Cleanliness::Unknown(vec![]), Some(a_work(phase)));
        assert_eq!(asks(&errand(), &s).1, None, "{phase:?}");
    }
    // This one is about another pull request.
    let other = work("PAY-1", Phase::Checking, 1);
    assert_eq!(asks(&errand(), &with(clean(), Some(other))).1, None);
}

/// Somebody has made it a draft again.
#[test]
fn a_draft_that_the_team_had_goes_out_like_any_other() {
    let there = Some(a_work(Phase::WithTeam));
    let (text, word) = asks(&errand(), &with(clean(), there.clone()));
    assert_eq!((word, text.lines().count()), (None, 1), "{text}");

    let flaws = vec![Flaw::CheckFailed("lint".into())];
    let gaps = Vec::new();
    let s = with(Cleanliness::NotClean { flaws, gaps }, there);
    let (_, word) = asks(&errand(), &s);
    assert_eq!(word.as_deref(), Some("override"));
    let (_, told) = told_to(&errand(), &s).expect("a work");
    assert_eq!(told.points.len(), 1);
}

/// It can't be stopped any more, so the question may not promise that.
#[test]
fn a_push_that_runs_does_not_stop() {
    let pushing = WorkView {
        step: Some(Step::Push),
        ..a_work(Phase::Doing(Step::Push))
    };
    let (text, _) = asks(&errand(), &with(clean(), Some(pushing)));
    assert!(
        text.contains("cruisectl is pushing to it right now."),
        "{text}"
    );
    assert!(!text.contains("That stops then."), "{text}");
}

/// Waiting doesn't help: its push only goes on with the work.
#[test]
fn a_push_that_was_stopped_needs_the_work_to_go_on() {
    let failed = Hold::Needs(Need::StepFailed {
        step: Step::Push,
        why: "No answer.".into(),
    });
    for hold in [Hold::Paused, Hold::TakenOver, failed] {
        let held = |step| WorkView {
            step,
            hold: Some(hold.clone()),
            ..a_work(Phase::Doing(Step::Push))
        };
        let (text, _) = asks(&errand(), &with(clean(), Some(held(Some(Step::Push)))));
        let says = "Nobody knows yet whether the last push has arrived. Let the work go on first.";
        assert!(text.contains(says), "{text}");
        assert!(!text.contains("right now"), "{text}");
        for step in [None, Some(Step::Fix)] {
            let (text, _) = asks(&errand(), &with(clean(), Some(held(step))));
            assert!(!text.contains(says), "{text}");
        }
    }
}

/// No notes would look as if nothing was left.
#[test]
fn a_work_that_nobody_has_looked_at_needs_the_word() {
    let s = with(clean(), Some(a_work(Phase::Clean)));
    let unknown = "Nobody has looked yet which criteria lack a proof";
    for team in [None, Some(ToTeam::default())] {
        let (text, word) = asks(&Errand { team, ..errand() }, &s);
        assert!(text.contains(unknown), "{text}");
        assert_eq!(word.as_deref(), Some("override"));
    }
    let (text, _) = asks(&errand(), &s);
    assert!(!text.contains(unknown), "{text}");
}

#[test]
fn what_nobody_knows_is_said() {
    let s = Snapshot {
        works: None,
        demo: false,
        ..with(clean(), None)
    };
    let (text, _) = asks(&errand(), &s);
    let unknown = "cruisectl doesn't know yet whether an agent works on it.";
    assert!(text.contains(unknown), "{text}");
    // A demo never has any.
    let demo = Snapshot { demo: true, ..s };
    let (text, _) = asks(&errand(), &demo);
    assert!(!text.contains(unknown), "{text}");

    let nobody_looked = Errand {
        team: None,
        ..errand()
    };
    let (text, _) = asks(&nobody_looked, &with(clean(), None));
    let unknown = "Nobody has looked whom GitHub also asks by itself.";
    assert!(text.contains(unknown), "{text}");
}

#[test]
fn code_owners_are_named_before() {
    let errand = Errand {
        team: Some(to_team()),
        ..errand()
    };
    let (text, _) = asks(&errand, &with(clean(), Some(a_work(Phase::Clean))));
    for line in to_team().lines() {
        assert!(text.contains(&format!("\n{line}")), "{line} in {text}");
    }
}

#[test]
fn what_the_story_does_not_need_is_below_everything_else() {
    let errand = Errand {
        team: Some(to_team()),
        ..errand()
    };
    let work = WorkView {
        hold: Some(Hold::Paused),
        ..a_work(Phase::Clean)
    };
    let (text, _) = asks(&errand, &with(clean(), Some(work)));
    let needless = to_team().needless().join("\n");
    let at = text.find(&needless).expect(&text);
    let above = &text[..at];
    assert!(above.contains("You have paused it."), "{text}");
    assert!(above.contains("can't be read any more."), "{text}");
}

#[test]
fn only_a_draft_that_goes_to_the_team_has_notes_for_it() {
    for deed in crate::domain::samples::deeds() {
        let is_ready = matches!(deed, Deed::SetDraft { draft: false, .. });
        let errand = Errand {
            team: Some(to_team()),
            ..deed.into()
        };
        assert_eq!(errand.is_sound(), is_ready, "{:?}", errand.deed);
    }
}

/// What the user has read there is no news for them afterwards.
#[test]
fn the_work_hears_what_the_user_was_told() {
    let flaws = vec![
        Flaw::Conflict,
        Flaw::CheckFailed("lint".into()),
        Flaw::OpenAiRemark(RemarkId("r1".into())),
        Flaw::Weakened(WeakId("w".into())),
    ];
    let work = WorkView {
        left: Some(left()),
        ..a_work(Phase::Checking)
    };
    let gaps = Vec::new();
    let s = with(Cleanliness::NotClean { flaws, gaps }, Some(work.clone()));
    let errand = Errand {
        team: Some(to_team()),
        ..errand()
    };
    let check = Open::Check {
        name: "lint".into(),
        run: None,
        job: None,
    };
    let points = vec![
        Open::Conflict(Vec::new()),
        check,
        Open::Remark(RemarkId("r1".into())),
        Open::Weakened(WeakId("w".into())),
        // These are in the notes.
        Open::Weakened(WeakId("w1".into())),
        Open::Finding(FindingId("f2".into())),
        Open::Finding(FindingId("f1".into())),
        Open::Finding(FindingId("f3".into())),
    ];
    let told = Told {
        left: Some(left()),
        points,
    };
    assert_eq!(told_to(&errand, &s), Some((work.id, told)));

    let back = Deed::SetDraft {
        pr: pr_id(),
        head: Sha(HEAD.into()),
        draft: true,
    };
    assert_eq!(told_to(&back.into(), &s), None);
    assert_eq!(told_to(&errand, &with(clean(), None)), None);
    let over = Some(a_work(Phase::Merged));
    assert_eq!(told_to(&errand, &with(clean(), over)), None);
}

/// The question names these too.
#[test]
fn the_work_hears_what_its_own_question_named() {
    let point = Open::Finding(FindingId("f1".into()));
    let holds = [
        Hold::Weakened(vec![WeakId("w".into())]),
        Hold::Needs(Need::RoundsUsed(vec![point.clone(), order("Rename x")])),
        Hold::Needs(Need::Disputed(vec![point.clone()])),
        Hold::Needs(Need::NotCleanWithTeam(vec![point.clone()])),
        Hold::Needs(Need::NotFinished {
            left: left(),
            points: vec![point.clone()],
        }),
        Hold::Needs(Need::NoProgress {
            sign: Standstill::SameFailure,
            open: vec![point.clone()],
        }),
        Hold::Paused,
    ];
    let told = holds.map(|hold| {
        let held = WorkView {
            hold: Some(hold),
            ..a_work(Phase::Checking)
        };
        let (_, told) = told_to(&errand(), &with(clean(), Some(held))).expect("a work");
        told.points
    });
    let its = || vec![point.clone()];
    let weak = vec![Open::Weakened(WeakId("w".into()))];
    assert_eq!(told, [weak, its(), its(), its(), its(), its(), vec![]]);
}

/// The agent has pushed something, or GitHub hasn't looked at the newest commit yet.
#[test]
fn clean_is_only_what_goes_out() {
    let newer = Sha("feedfeed".into());
    let pushed = Snapshot {
        works: Some(vec![a_work(Phase::Clean)]),
        ..snapshot_of_deeds(|pr| Pr {
            clean: clean(),
            head: newer.clone(),
            ..pr
        })
    };
    let old = Cleanliness::Clean(newer.clone());
    for s in [pushed, with(old, Some(a_work(Phase::Clean)))] {
        assert_eq!(asks(&errand(), &s).1.as_deref(), Some("override"));
    }
}

/// The question hasn't named them.
#[test]
fn the_work_hears_nothing_about_the_flaws_of_another_commit() {
    let flaws = vec![Flaw::Conflict];
    let gaps = Vec::new();
    let s = Snapshot {
        works: Some(vec![a_work(Phase::Clean)]),
        ..snapshot_of_deeds(|pr| Pr {
            clean: Cleanliness::NotClean { flaws, gaps },
            head: Sha("feedfeed".into()),
            ..pr
        })
    };
    let (_, told) = told_to(&errand(), &s).expect("a work");
    assert_eq!(told, Told::default());
}
