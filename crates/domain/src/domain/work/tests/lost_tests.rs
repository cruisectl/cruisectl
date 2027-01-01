//! The solution of a conflict lacks something of the main branch.

use jiff::Timestamp;

use super::support::*;
use crate::domain::work::rules::LOST_TRIES;
use crate::domain::work::*;
use crate::domain::{RemarkId, Sha};

const MEANT: &str = "Both rules are in one line now";

fn lost(name: &str) -> LostFile {
    LostFile {
        id: LostId(format!("what {name} lacks")),
        name: name.into(),
    }
}

fn main() -> Sha {
    Sha("0123456789abcdef0123456789abcdef01234567".into())
}

fn question(files: Vec<LeftWithout>) -> Need {
    let main = main();
    Need::LinesLost { files, main }
}

fn point(name: &str) -> Open {
    Open::Lost(lost(name))
}

/// The agent has solved a conflict, and the tests are green.
fn solved() -> Work {
    let work = checking(queued());
    let mut facts = facts(&work);
    facts.evidence.conflict = Some(true);
    let work = told(&work, facts).work;
    let end = Yield::MergedMain(Merged::Conflict {
        files: vec!["a.rs".into()],
        tree: Tree("in conflict".into()),
    });
    let work = send(&work, &ends(&work, StepEnd::Done(end))).work;
    until(work, Step::Commit)
}

/// Git refuses the commit.
fn lacks(work: &Work, names: &[&str]) -> Work {
    let files = names.iter().map(|name| lost(name)).collect();
    send(
        work,
        &ends(
            work,
            StepEnd::Done(Yield::Lacks {
                files,
                main: main(),
            }),
        ),
    )
    .work
}

/// Then the agent hears it.
fn goes_back(work: &Work, names: &[&str]) -> Work {
    let next = lacks(work, names);
    assert_eq!((next.phase, &next.hold), (Phase::Doing(Step::Fix), &None));
    until(next, Step::Fix)
}

/// The agent leaves these as they are, and changes nothing.
fn insists(work: &Work, names: &[&str]) -> Work {
    let answers = names.iter().map(|name| Answer {
        point: point(name),
        how: Settled::Rejected(MEANT.into()),
    });
    let end = Yield::Files {
        tree: last_files(work),
        answers: answers.collect(),
        not_told: Vec::new(),
        to_know: None,
    };
    send(work, &ends(work, StepEnd::Done(end))).work
}

fn before(work: &Work) -> Vec<Open> {
    work.step.as_ref().expect("a step").before.told.clone()
}

fn left(name: &str, reason: Option<&str>) -> LeftWithout {
    LeftWithout {
        file: lost(name),
        reason: reason.map(Into::into),
    }
}

#[test]
fn the_agent_hears_first_what_the_merge_lacks() {
    let work = solved();

    let fix = goes_back(&work, &["a.rs", "b.rs"]);

    assert_eq!(before(&fix), [point("a.rs"), point("b.rs")]);
    assert_eq!(fix.round, work.round, "it is still the same merge");
}

#[test]
fn what_the_agent_puts_back_needs_no_user() {
    let fix = goes_back(&solved(), &["a.rs"]);
    let commit = until(fix, Step::Commit);

    let next = send(&commit, &well(&commit));

    assert_eq!((does(&next), &next.work.open), (Step::Inspect, &vec![]));
    assert_eq!(next.work.counts.lost, 0, "another merge begins anew");
}

#[test]
fn what_the_agent_leaves_out_on_purpose_is_a_question_with_its_reason() {
    let fix = goes_back(&solved(), &["a.rs"]);
    let testing = insists(&fix, &["a.rs"]);
    assert_eq!(testing.hold, None);
    let commit = until(testing, Step::Commit);

    let asked = lacks(&commit, &["a.rs"]);

    let expected = question(vec![left("a.rs", Some(MEANT))]);
    assert_eq!(need(&asked), &expected);
    // They may have changed the files.
    let on = wish(&asked, Wish::Go);
    assert_eq!(does(&looked(on)), Step::Test);
}

#[test]
fn only_what_has_no_reason_yet_goes_back_to_the_agent() {
    let fix = goes_back(&solved(), &["a.rs"]);
    let commit = until(insists(&fix, &["a.rs"]), Step::Commit);

    let fix = goes_back(&commit, &["a.rs", "b.rs"]);

    assert_eq!(before(&fix), [point("b.rs")]);
}

/// Otherwise two that never agree would cost money without an end.
#[test]
fn an_agent_that_says_nothing_about_it_is_told_only_so_often() {
    let mut work = solved();
    for _ in 0..LOST_TRIES {
        work = until(goes_back(&work, &["a.rs"]), Step::Commit);
    }

    let asked = lacks(&work, &["a.rs"]);

    assert_eq!(need(&asked), &question(vec![left("a.rs", None)]));
}

/// A line above the place can have moved it.
#[test]
fn the_question_has_the_last_reason_for_a_file() {
    let fix = goes_back(&solved(), &["a.rs"]);
    let mut work = until(insists(&fix, &["a.rs"]), Step::Commit);
    let moved = LostFile {
        id: LostId("moved".into()),
        ..lost("a.rs")
    };
    let lacks = |work: &Work| {
        let end = Yield::Lacks {
            files: vec![moved.clone()],
            main: main(),
        };
        send(work, &ends(work, StepEnd::Done(end))).work
    };
    for _ in 1..LOST_TRIES {
        work = until(until(lacks(&work), Step::Fix), Step::Commit);
    }

    let asked = lacks(&work);

    let expected = LeftWithout {
        file: moved.clone(),
        reason: Some(MEANT.into()),
    };
    assert_eq!(need(&asked), &question(vec![expected]));
}

/// Their word is a new beginning, as for the other limits.
#[test]
fn after_a_word_of_the_user_the_agent_hears_again_what_is_missing() {
    let mut work = solved();
    for _ in 0..LOST_TRIES {
        work = until(goes_back(&work, &["a.rs"]), Step::Commit);
    }
    let asked = lacks(&work, &["a.rs"]);
    let sent = wish(&asked, Wish::SendBack("Look at the tax".into())).work;
    let commit = until(until(sent, Step::Fix), Step::Commit);

    goes_back(&commit, &["b.rs"]);
}

#[test]
fn a_word_of_the_user_reaches_the_agent_with_all_that_is_missing() {
    let fix = goes_back(&solved(), &["a.rs"]);
    let commit = until(insists(&fix, &["a.rs"]), Step::Commit);
    let asked = lacks(&commit, &["a.rs"]);

    let next = wish(&asked, Wish::SendBack("Put it back".into())).work;

    assert_eq!(next.phase, Phase::Doing(Step::Fix), "and no new merge");
    let fix = until(next, Step::Fix);
    assert_eq!(before(&fix), [point("a.rs"), order(1, "Put it back")]);
}

#[test]
fn another_open_point_stays_open() {
    let remark = Open::Remark(RemarkId("r".into()));
    let work = solved();
    let open = vec![remark.clone()];

    let fix = goes_back(&Work { open, ..work }, &["a.rs"]);

    assert_eq!(before(&fix), [point("a.rs"), remark]);
}

/// A new merge finds anew what it lacks.
#[test]
fn a_new_merge_forgets_what_the_last_one_lacked() {
    let work = Work {
        open: vec![point("a.rs")],
        ..checking(queued())
    };
    let mut facts = facts(&work);
    facts.evidence.conflict = Some(true);
    let merging = told(&work, facts).work;
    let merging = Work {
        open: vec![point("a.rs")],
        ..merging
    };
    let end = Yield::MergedMain(Merged::Conflict {
        files: vec!["a.rs".into()],
        tree: Tree("in conflict".into()),
    });

    let next = send(&merging, &ends(&merging, StepEnd::Done(end))).work;

    assert_eq!(
        before(&until(next, Step::Fix)),
        [Open::Conflict(vec!["a.rs".into()])]
    );
}

fn agree(name: &str) -> Wish {
    Wish::DecideLoss {
        file: lost(name),
        agreed: Some(LostSeal(format!("{name} as shown"))),
    }
}

fn put_back(name: &str) -> Wish {
    Wish::DecideLoss {
        file: lost(name),
        agreed: None,
    }
}

/// The agent has a reason for each, and the user is asked.
fn asks(names: &[&str]) -> Work {
    let fix = goes_back(&solved(), names);
    let commit = until(insists(&fix, names), Step::Commit);
    lacks(&commit, names)
}

#[test]
fn a_yes_of_the_user_needs_no_agent() {
    let asked = asks(&["a.rs"]);

    let next = wish(&asked, agree("a.rs")).work;

    assert_eq!((next.phase, &next.hold), (Phase::Doing(Step::Test), &None));
    assert_eq!(next.open, []);
    let yes = AgreedLoss {
        file: lost("a.rs"),
        seal: LostSeal("a.rs as shown".into()),
    };
    let commit = until(next, Step::Commit);
    assert_eq!(commit.agreed_losses, [yes]);
    let left_out = |name: &str| LeftOut {
        name: name.into(),
        lines: Some(2),
    };
    let before = Work {
        left_out: vec![left_out("earlier.rs")],
        ..commit
    };
    let done = Yield::CommitWithout {
        commit: Sha("merge".into()),
        left_out: vec![left_out("a.rs")],
    };
    let done = send(&before, &ends(&before, StepEnd::Done(done))).work;
    assert_eq!(done.agreed_losses, [], "it was about this merge");
    assert_eq!(done.head, Some(Sha("merge".into())));
    assert_eq!(done.phase, Phase::Doing(Step::Inspect));
    // Colleagues read about all merges of the branch.
    assert_eq!(done.left_out, [left_out("earlier.rs"), left_out("a.rs")]);
}

#[test]
fn a_yes_counts_for_one_file_only() {
    let asked = asks(&["a.rs", "b.rs"]);

    let next = wish(&asked, agree("a.rs"));

    assert_eq!(next.order, None);
    let left = left("b.rs", Some(MEANT));
    assert_eq!(need(&next.work), &question(vec![left]));
    assert_eq!(next.work.open, [point("b.rs")]);
}

/// Whatever the agent has said about it before.
#[test]
fn the_agent_puts_back_only_what_the_user_wants_back() {
    for wishes in [
        [agree("a.rs"), put_back("b.rs")],
        [put_back("b.rs"), agree("a.rs")],
    ] {
        let mut work = asks(&["a.rs", "b.rs"]);
        for wanted in wishes {
            work = wish(&work, wanted).work;
        }
        assert_eq!((work.phase, &work.hold), (Phase::Doing(Step::Fix), &None));
        let fix = until(work, Step::Fix);
        assert_eq!(before(&fix), [point("b.rs")]);
        assert_eq!(fix.agreed_losses.len(), 1);

        // It has nothing new to say about that, so the user hears it.
        let commit = until(insists(&fix, &["b.rs"]), Step::Commit);
        let asked = lacks(&commit, &["b.rs"]);
        let left = left("b.rs", Some(MEANT));
        assert_eq!(need(&asked), &question(vec![left]));
    }
}

/// The user knew the old reason and wants it back all the same.
#[test]
fn an_order_to_put_something_back_gives_new_tries_and_ends_the_old_reason() {
    let mut work = until(wish(&asks(&["a.rs"]), put_back("a.rs")).work, Step::Fix);
    work = until(insists(&work, &[]), Step::Commit);
    for _ in 0..LOST_TRIES {
        work = until(goes_back(&work, &["a.rs"]), Step::Commit);
    }

    let asked = lacks(&work, &["a.rs"]);

    assert_eq!(need(&asked), &question(vec![left("a.rs", None)]));
}

/// The file can lack something else by the time of the commit.
#[test]
fn a_file_is_asked_again_if_the_yes_does_not_fit() {
    let next = wish(&asks(&["a.rs"]), agree("a.rs")).work;
    let commit = until(next, Step::Commit);

    let asked = lacks(&commit, &["a.rs"]);

    let left = left("a.rs", Some(MEANT));
    assert_eq!(need(&asked), &question(vec![left]));
    let again = Wish::DecideLoss {
        file: lost("a.rs"),
        agreed: Some(LostSeal("another".into())),
    };
    let next = wish(&asked, again).work;
    let seals = next.agreed_losses.iter().map(|yes| yes.seal.0.as_str());
    assert_eq!(seals.collect::<Vec<_>>(), ["another"]);
}

#[test]
fn an_answer_about_a_file_that_is_not_asked_changes_nothing() {
    let asked = asks(&["a.rs"]);
    let paused = wish(&checking(queued()), Wish::Pause).work;
    for (work, wanted) in [
        (&asked, agree("b.rs")),
        (&asked, put_back("b.rs")),
        (&paused, agree("a.rs")),
    ] {
        let next = wish(work, wanted);
        assert_eq!((&next.work, next.order), (work, None));
    }
}

#[test]
fn a_new_merge_forgets_what_was_agreed_about_the_last_one() {
    let agreed_losses = vec![AgreedLoss {
        file: lost("a.rs"),
        seal: LostSeal("as shown".into()),
    }];
    let work = checking(queued());
    let mut facts = facts(&work);
    facts.evidence.conflict = Some(true);
    let merging = told(&work, facts).work;
    let merging = Work {
        agreed_losses,
        ..merging
    };
    let end = Yield::MergedMain(Merged::Conflict {
        files: vec!["a.rs".into()],
        tree: Tree("in conflict".into()),
    });

    let next = send(&merging, &ends(&merging, StepEnd::Done(end))).work;

    assert_eq!(next.agreed_losses, []);
}

#[test]
fn the_question_names_the_files_and_the_reason() {
    let one = question(vec![left("src/a.rs", Some(MEANT))]).to_string();
    assert_eq!(
        one,
        "The merge of the main branch may lack what main has changed in \"src/a.rs\". The agent \
         left it so and says: \"Both rules are in one line now\". Look at that file here and \
         decide whether the merge is right, or have it put back. You can also put it back in the \
         work folder yourself."
    );
    let names = ["a", "b", "c", "d", "e"];
    let many = names.map(|name| left(name, None)).to_vec();
    let hold = Hold::Needs(question(many));
    let text = hold.to_string();
    assert!(
        text.contains("in \"a\", \"b\", \"c\" and 2 more files."),
        "{text}"
    );
    assert!(text.contains("No reason is known."), "{text}");
    assert_eq!(
        hold.details(),
        ["a", "b", "c", "d", "e"].map(|name| format!("\"{name}\""))
    );
}

#[test]
fn all_reasons_stand_beside_the_question() {
    let hold = Hold::Needs(question(vec![
        left("a.rs", Some("One")),
        left("b.rs", Some("Two")),
        left("c.rs", None),
    ]));

    let text = hold.to_string();

    assert!(
        text.contains("The agent gave a reason for 2 of them."),
        "{text}"
    );
    assert_eq!(hold.unsaid(), ["a.rs: One", "b.rs: Two"]);
}

fn loss(name: &str, id: &str) -> LostFile {
    LostFile {
        id: LostId(id.into()),
        name: name.into(),
    }
}

fn lacks_these(work: &Work, files: &[LostFile]) -> Work {
    let end = Yield::Lacks {
        files: files.to_vec(),
        main: main(),
    };
    send(work, &ends(work, StepEnd::Done(end))).work
}

fn rejects_these(work: &Work, all: &[(&LostFile, &str)]) -> Work {
    let answers = all.iter().map(|(file, why)| Answer {
        point: Open::Lost((*file).clone()),
        how: Settled::Rejected((*why).into()),
    });
    let end = Yield::Files {
        tree: last_files(work),
        answers: answers.collect(),
        not_told: Vec::new(),
        to_know: None,
    };
    send(work, &ends(work, StepEnd::Done(end))).work
}

/// A line that was moved is missing at one place and new at another.
#[test]
fn each_loss_of_a_file_has_its_own_reason() {
    let (lines, ends) = (loss("a.rs", "lines"), loss("a.rs", "ends"));
    let both = [lines.clone(), ends.clone()];
    let fix = until(lacks_these(&solved(), &both), Step::Fix);
    let says = [(&lines, "No tax any more"), (&ends, "Git changes them")];
    let commit = until(rejects_these(&fix, &says), Step::Commit);

    let asked = lacks_these(&commit, &both);

    let Need::LinesLost { files, .. } = need(&asked) else {
        panic!("{:?}", asked.hold);
    };
    let reasons: Vec<_> = files.iter().map(|left| left.reason.as_deref()).collect();
    assert_eq!(reasons, [Some("No tax any more"), Some("Git changes them")]);
    let hold = asked.hold.expect("a question");
    let text = hold.to_string();
    assert!(
        text.contains("has changed in \"a.rs\". The agent"),
        "{text}"
    );
    assert!(text.contains("for more than one reason."), "{text}");
    assert_eq!(hold.unsaid(), ["No tax any more", "Git changes them"]);
    assert_eq!(
        hold.details(),
        Vec::<String>::new(),
        "the question names it"
    );
}

/// Otherwise it would seem to say something about lines that it hasn't explained.
#[test]
fn a_reason_for_one_loss_is_none_for_another_of_the_same_file() {
    let (lines, ends) = (loss("a.rs", "lines"), loss("a.rs", "ends"));
    let both = [lines.clone(), ends];
    let fix = until(lacks_these(&solved(), &both), Step::Fix);
    let says = [(&lines, "No tax any more")];
    let mut work = until(rejects_these(&fix, &says), Step::Commit);
    for _ in 1..LOST_TRIES {
        work = until(until(lacks_these(&work, &both), Step::Fix), Step::Commit);
    }

    let asked = lacks_these(&work, &both);

    let Need::LinesLost { files, .. } = need(&asked) else {
        panic!("{:?}", asked.hold);
    };
    let reasons: Vec<_> = files.iter().map(|left| left.reason.as_deref()).collect();
    assert_eq!(reasons, [Some("No tax any more"), None]);
    let text = asked.hold.expect("a question").to_string();
    assert!(text.contains("gave a reason for a part of it."), "{text}");
}

/// The comparison comes after the order, and the place can have moved by then.
#[test]
fn a_reason_counts_for_the_loss_as_the_agent_was_told() {
    let fix = until(lacks_these(&solved(), &[loss("a.rs", "one")]), Step::Fix);
    let moved = loss("a.rs", "two");
    let foreign = loss("b.rs", "three");
    let says = [(&moved, MEANT), (&foreign, "Nobody has asked")];

    let next = rejects_these(&fix, &says);

    let points: Vec<&Open> = next.rejected.iter().map(|old| &old.point).collect();
    assert_eq!(points, [&Open::Lost(moved)]);
}

/// They may have left it out on purpose, and nobody asks before a push.
#[test]
fn after_a_go_on_what_is_still_missing_is_a_question_at_once() {
    let fix = goes_back(&solved(), &["a.rs"]);
    let commit = until(insists(&fix, &["a.rs"]), Step::Commit);
    let asked = lacks(&commit, &["a.rs"]);
    let on = looked(wish(&asked, Wish::Go)).work;
    let commit = until(on, Step::Commit);

    let next = lacks_these(&commit, &[loss("a.rs", "moved by the user")]);

    assert!(matches!(need(&next), Need::LinesLost { .. }));
    assert_eq!(next.phase, Phase::Doing(Step::Test));
}

#[test]
fn after_a_hand_back_what_is_missing_is_a_question_at_once() {
    let work = solved();
    let taken = wish(&work, Wish::TakeOver).work;
    let taken = send(&taken, &ends(&taken, StepEnd::Stopped)).work;
    let taken = send(&taken, &finds(&taken, Found::NotDone)).work;
    let commit = until(looked(hand_back(&taken)).work, Step::Commit);

    let next = lacks(&commit, &["a.rs"]);

    assert_eq!(need(&next), &question(vec![left("a.rs", None)]));
}

fn red(work: &Work) -> Work {
    let tested = Yield::Tested {
        tree: last_files(work),
        passed: false,
    };
    send(work, &ends(work, StepEnd::Done(tested))).work
}

/// It repairs the tests. The order must not tell it to put back what the user has left out.
#[test]
fn an_agent_that_repairs_the_tests_hears_nothing_of_what_the_user_left_out() {
    let fix = goes_back(&solved(), &["a.rs"]);
    let commit = until(insists(&fix, &["a.rs"]), Step::Commit);
    let asked = lacks(&commit, &["a.rs"]);
    let on = looked(wish(&asked, Wish::Go)).work;

    let fix = until(red(&on), Step::Fix);

    assert_eq!(before(&fix), []);
    let again = lacks(&until(fix, Step::Commit), &["a.rs"]);
    assert_eq!(need(&again), &question(vec![left("a.rs", Some(MEANT))]));
}

/// The user can have changed the files before they went on.
#[test]
fn after_a_login_in_between_what_is_missing_is_a_question_too() {
    let fix = goes_back(&solved(), &["a.rs"]);
    let login = StepEnd::Login("claude login".into());
    let asked = send(&fix, &ends(&fix, login)).work;
    let on = wish(&asked, Wish::Go).work;
    assert_eq!(on.open, []);

    let next = lacks(&until(on, Step::Commit), &["a.rs"]);

    let text = need(&next).to_string();
    assert!(text.contains("No reason is known."), "{text}");
}

/// Otherwise the agent could leave the line out once more, and the old yes would let it pass as
/// soon as the file is again as it was then.
#[test]
fn putting_something_back_ends_every_older_yes_for_the_file() {
    let next = wish(&asks(&["a.rs", "b.rs"]), agree("a.rs")).work;
    let next = wish(&next, agree("b.rs")).work;
    let commit = until(next, Step::Commit);
    // A line above has moved the place since.
    let moved = loss("a.rs", "moved");
    let asked = lacks_these(&commit, std::slice::from_ref(&moved));

    let order = Wish::DecideLoss {
        file: moved,
        agreed: None,
    };
    let next = wish(&asked, order).work;

    let left = next.agreed_losses.iter().map(|yes| yes.file.name.as_str());
    assert_eq!(left.collect::<Vec<_>>(), ["b.rs"]);
}

/// They haven't said yes to it again.
#[test]
fn words_to_the_agent_end_the_older_yes_for_the_files_in_question() {
    let next = wish(&asks(&["a.rs", "b.rs"]), agree("a.rs")).work;
    let next = wish(&next, agree("b.rs")).work;
    let asked = lacks(&until(next, Step::Commit), &["a.rs"]);

    let sent = wish(&asked, Wish::SendBack("Look at the tax".into())).work;

    let left = sent.agreed_losses.iter().map(|yes| yes.file.name.as_str());
    assert_eq!(left.collect::<Vec<_>>(), ["b.rs"]);
}

/// The user has repaired the other file by hand, so its page only offers to go on.
#[test]
fn what_the_user_wants_back_is_not_forgotten_when_they_go_on() {
    let one = wish(&asks(&["a.rs", "b.rs"]), put_back("a.rs")).work;
    assert!(one.puts_back());
    assert!(!asks(&["a.rs"]).puts_back(), "nobody has decided yet");

    let next = wish(&one, Wish::Go).work;

    assert_eq!((next.phase, &next.hold), (Phase::Doing(Step::Fix), &None));
    assert_eq!(next.counts.lost, 0, "an order gives new tries");
    assert!(!next.puts_back(), "nothing is asked any more");
    let fix = until(next, Step::Fix);
    assert_eq!(before(&fix), [point("a.rs")]);
}

/// The page shows all files at once. With another time it would have to compare them anew after
/// each answer, and a quick second answer would be refused.
#[test]
fn the_files_stay_the_same_question_until_the_last_one_is_answered() {
    let asked = Work {
        since: Timestamp::UNIX_EPOCH,
        ..asks(&["a.rs", "b.rs", "c.rs"])
    };

    let next = wish(&asked, agree("a.rs")).work;
    assert_eq!(next.since, asked.since);
    let next = wish(&next, put_back("b.rs")).work;
    assert_eq!(next.since, asked.since);
    let next = wish(&next, agree("c.rs")).work;

    assert_eq!(next.hold, None);
    assert!(next.since > asked.since);
}

#[test]
fn only_so_many_lines_are_shown_of_all_files() {
    let place = |missing: usize, still_there: usize| LostPlace {
        line: 1,
        was_in_conflict: false,
        missing: vec!["a".into(); missing],
        still_there: vec!["b".into(); still_there],
    };
    let change = |places| LostChange {
        file: lost("a.rs"),
        seal: LostSeal("as shown".into()),
        what: LostWhat::Lines,
        places,
        more: 5,
        elsewhere: Vec::new(),
        is_gone: false,
    };
    let mut all = [
        change(vec![place(100, 60), place(30, 20)]),
        change(vec![place(1, 1)]),
    ];

    cut_to_room(&mut all);

    assert!(all[0].places == [place(100, 60), place(30, 10)]);
    assert_eq!((all[0].more, all[1].more), (15, 7));
    assert!(all[1].places.is_empty(), "it stays with its name");
}

/// The agent is still at it, and the user has only said how it has to answer.
#[test]
fn a_message_about_a_refused_answer_keeps_what_the_merge_lacks() {
    let refused = StepEnd::WrongForm {
        why: "no answer in the form".into(),
        again: true,
    };
    let mut work = goes_back(&solved(), &["a.rs"]);
    let lost = work.counts.lost;
    while work.hold.is_none() {
        work = until(work, Step::Fix);
        work = send(&work, &ends(&work, refused.clone())).work;
    }
    let told = wish(&work, Wish::SendBack("Name the file".into())).work;
    assert_eq!(told.counts.lost, lost);
    assert_eq!(before(&until(told, Step::Fix)), [point("a.rs")]);
}
