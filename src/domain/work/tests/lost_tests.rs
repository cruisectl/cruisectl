//! The solution of a conflict lacks something of the main branch.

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
    send(work, &ends(work, StepEnd::Done(Yield::Lacks(files)))).work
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

    let expected = Need::LinesLost(vec![left("a.rs", Some(MEANT))]);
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

    assert_eq!(need(&asked), &Need::LinesLost(vec![left("a.rs", None)]));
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
        let end = Yield::Lacks(vec![moved.clone()]);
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
    assert_eq!(need(&asked), &Need::LinesLost(vec![expected]));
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
    let done = Yield::Commit(Some(Sha("merge".into())));
    let done = send(&commit, &ends(&commit, StepEnd::Done(done))).work;
    assert_eq!(done.agreed_losses, [], "it was about this merge");
}

#[test]
fn a_yes_counts_for_one_file_only() {
    let asked = asks(&["a.rs", "b.rs"]);

    let next = wish(&asked, agree("a.rs"));

    assert_eq!(next.order, None);
    let left = left("b.rs", Some(MEANT));
    assert_eq!(need(&next.work), &Need::LinesLost(vec![left]));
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
        assert_eq!(need(&asked), &Need::LinesLost(vec![left]));
    }
}

/// The file can lack something else by the time of the commit.
#[test]
fn a_file_is_asked_again_if_the_yes_does_not_fit() {
    let next = wish(&asks(&["a.rs"]), agree("a.rs")).work;
    let commit = until(next, Step::Commit);

    let asked = lacks(&commit, &["a.rs"]);

    let left = left("a.rs", Some(MEANT));
    assert_eq!(need(&asked), &Need::LinesLost(vec![left]));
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
    let one = Need::LinesLost(vec![left("src/a.rs", Some(MEANT))]).to_string();
    assert_eq!(
        one,
        "The merge of the main branch may lack what main has changed in \"src/a.rs\". The agent \
         left it so and says: \"Both rules are in one line now\". Look at that file here and \
         decide whether the merge is right, or have it put back. You can also put it back in the \
         work folder yourself."
    );
    let names = ["a", "b", "c", "d", "e"];
    let many = names.map(|name| left(name, None)).to_vec();
    let hold = Hold::Needs(Need::LinesLost(many));
    let text = hold.to_string();
    assert!(
        text.contains("in \"a\", \"b\", \"c\" and 2 more files."),
        "{text}"
    );
    assert!(text.contains("The agent gave no reason."), "{text}");
    assert_eq!(
        hold.details(),
        ["a", "b", "c", "d", "e"].map(|name| format!("\"{name}\""))
    );
}

#[test]
fn all_reasons_stand_beside_the_question() {
    let hold = Hold::Needs(Need::LinesLost(vec![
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
