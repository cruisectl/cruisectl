//! Which files the folder had, and which orders count as done.

use super::support::*;
use super::team_tests::ready;
use crate::domain::Sha;
use crate::domain::work::files::Seen;
use crate::domain::work::*;

pub fn orders(work: &Work, text: &str) -> Work {
    wish(work, Wish::SendBack(text.into())).work
}

pub fn done(work: &Work, tree: &str) -> Work {
    let end = StepEnd::Done(files(Tree(tree.into())));
    send(work, &ends(work, end)).work
}

/// The same twice, since an agent that has changed nothing is sent on once.
pub fn done_twice(work: &Work, tree: &str) -> Work {
    ends_twice(work, &StepEnd::Done(files(Tree(tree.into()))))
}

/// The tests can't run after the user has changed something.
fn untested_change() -> Work {
    let taken = wish(&checking(queued()), Wish::TakeOver).work;
    let changed = gives_back(Tree("by hand".into()));
    let work = until(wish(&taken, changed).work, Step::Test);
    send(&work, &ends(&work, StepEnd::Limit(LimitKind::Time))).work
}

pub fn text(work: &Work) -> String {
    need(work).to_string()
}

#[test]
fn a_change_of_the_user_does_not_carry_out_an_order() {
    let work = until(orders(&untested_change(), "rename x"), Step::Fix);
    let asked = done_twice(&work, "by hand");
    assert!(text(&asked).contains("rename x"), "{}", text(&asked));
}

#[test]
fn a_change_of_the_user_that_the_agent_takes_away_is_named() {
    let old = last_files(&checking(queued())).0;
    let work = until(orders(&untested_change(), "rename x"), Step::Fix);
    let asked = done(&work, &old);
    assert!(text(&asked).contains("older files"), "{}", text(&asked));
}

/// The first commit isn't pushed yet, and looking at it failed.
fn unpushed() -> Work {
    let work = until(queued(), Step::Inspect);
    send(&work, &ends(&work, StepEnd::GaveUp("no".into()))).work
}

#[test]
fn an_agent_that_goes_back_to_the_start_is_a_question() {
    let work = until(orders(&unpushed(), "one"), Step::Build);
    assert!(text(&done(&work, "start")).contains("older files"));
}

#[test]
fn an_agent_that_goes_back_to_files_in_between_is_a_question() {
    let one = until(orders(&unpushed(), "one"), Step::Inspect);
    let files = last_files(&one).0;
    let held = |work: &Work| send(work, &ends(work, StepEnd::GaveUp("no".into()))).work;
    let two = until(orders(&held(&one), "two"), Step::Inspect);
    let three = until(orders(&held(&two), "three"), Step::Build);
    let asked = text(&done(&three, &files));
    for order in ["one", "two", "three"] {
        assert!(asked.contains(order), "{order}: {asked}");
    }
}

#[test]
fn an_agent_that_may_still_run_is_counted() {
    let work = until(queued(), Step::Build);
    let unclear = send(&work, &finds(&work, Found::Unclear)).work;
    assert!(unclear.runs_agent());
}

#[test]
fn going_on_without_an_order_asks_nothing_more() {
    let work = checking(queued());
    let tree = last_files(&work).0;
    let asked = done_twice(&until(orders(&work, "rename x"), Step::Fix), &tree);
    let named = text(&asked);
    assert!(
        named.contains("rename x") && named.contains("without"),
        "{named}"
    );
    let next = told(&wish(&asked, Wish::Go).work, ready(facts(&work))).work;
    assert_eq!((next.phase, next.hold), (Phase::WithTeam, None));
}

/// A fix is told about two orders and ends without a word about its files.
pub fn cut_short() -> Work {
    let work = until(orders(&checking(queued()), "rename x"), Step::Fix);
    send(&work, &ends(&work, StepEnd::GaveUp("no".into()))).work
}

pub fn reads(work: &Work, tree: &str) -> Next {
    let end = StepEnd::Done(Yield::Read(Tree(tree.into())));
    send(work, &ends(work, end))
}

#[test]
fn after_a_step_that_was_cut_short_the_files_are_read_first() {
    let work = cut_short();
    assert_eq!(work.tree(), None, "nobody knows");
    let next = wish(&work, Wish::Go);
    assert_eq!(does(&next), Step::ReadFolder);
    assert_eq!(next.work.phase, Phase::Doing(Step::Fix));
    let next = reads(&next.work, "half done").work;
    assert_eq!(next.tree(), Some(&Tree("half done".into())));
    assert!(next.waits_for_agent());
}

#[test]
fn a_folder_that_can_not_be_read_is_a_question() {
    let mut next = wish(&cut_short(), Wish::Go);
    for _ in 0..3 {
        assert_eq!(does(&next), Step::ReadFolder);
        let (why, again) = ("the disk is gone".into(), true);
        next = send(
            &next.work,
            &ends(&next.work, StepEnd::Failed { why, again }),
        );
    }
    let step = Step::ReadFolder;
    assert!(matches!(need(&next.work), Need::StepFailed { step: s, .. } if *s == step));
}

#[test]
fn what_an_agent_did_before_it_was_cut_short_counts_when_it_ends() {
    let read = reads(&wish(&cut_short(), Wish::Go).work, "all done").work;
    let ended = done(&until(read, Step::Fix), "all done");
    assert_eq!(
        (ended.phase, &ended.hold),
        (Phase::Doing(Step::Test), &None)
    );
    assert_eq!(ended.carried_out, [order(1, "rename x")]);
}

#[test]
fn an_order_that_came_after_the_change_is_not_done_by_it() {
    let more = orders(&cut_short(), "add y");
    let read = reads(&more, "x is done").work;
    let asked = done_twice(&until(read, Step::Fix), "x is done");
    assert_eq!(asked.carried_out, [order(1, "rename x")]);
    assert_eq!(asked.open, [order(2, "add y")]);
    assert!(text(&asked).contains("add y") && !text(&asked).contains("rename x"));
}

#[test]
fn older_files_after_a_step_that_was_cut_short_are_a_question() {
    let work = wish(&cut_short(), Wish::Go).work;
    let asked = reads(&work, "start").work;
    assert_eq!(asked.hold, None, "that was before the push");

    let changed = gives_back(Tree("by hand".into()));
    let taken = wish(&checking(queued()), Wish::TakeOver).work;
    let old = last_files(&taken).0;
    let work = until(wish(&taken, changed).work, Step::Test);
    let work = send(&work, &ends(&work, StepEnd::GaveUp("no".into()))).work;
    let work = until(orders(&work, "rename x"), Step::Fix);
    let work = send(&work, &ends(&work, StepEnd::GaveUp("no".into()))).work;
    let asked = reads(&wish(&work, Wish::Go).work, &old).work;
    assert!(text(&asked).contains("older files"));
    // The fix goes on, and its order is still open.
    let next = wish(&asked, Wish::Go).work;
    assert_eq!(next.phase, Phase::Doing(Step::Fix));
    assert_eq!(next.open, [order(1, "rename x")]);
}

#[test]
fn tests_that_bring_back_older_files_are_a_question() {
    let work = checking(queued());
    let old = last_files(&work);
    let testing = until(orders(&work, "rename x"), Step::Test);
    let end = StepEnd::Done(Yield::Tested {
        tree: old,
        passed: true,
    });
    let asked = send(&testing, &ends(&testing, end)).work;
    assert!(text(&asked).contains("rename x"), "{}", text(&asked));
}

#[test]
fn after_an_agent_was_stopped_for_the_user_nothing_counts_as_done() {
    let testing = until(orders(&checking(queued()), "rename x"), Step::Test);
    let held = send(&testing, &ends(&testing, StepEnd::GaveUp("no".into()))).work;
    let fixing = until(orders(&held, "add y"), Step::Fix);
    assert_eq!(fixing.carried_out, [order(1, "rename x")]);
    // The agent may have brought back older files, which the user then changed.
    let taken = wish(&fixing, Wish::TakeOver).work;
    let changed = gives_back(Tree("by hand".into()));
    let back = wish(&taken, changed).work;
    assert_eq!(back.open, [order(1, "rename x"), order(2, "add y")]);
    assert_eq!(back.carried_out, []);
}

#[test]
fn files_that_may_be_old_are_a_question_until_the_next_push() {
    let work = until(orders(&checking(queued()), "rename x"), Step::Fix);
    let first = work.files.trees[0].clone();
    let mut now = work.clone();
    for nth in 0..250 {
        let taken = wish(&now, Wish::TakeOver).work;
        let files = gives_back(Tree(format!("by hand {nth}")));
        now = wish(&taken, files).work;
    }
    assert_eq!(now.files.trees.len(), 200);
    assert_eq!(now.files.trees[0], first);
    let not_done = finds(&now, Found::NotDone);
    let now = send(&now, &not_done).work;
    let fixing = until(told(&checking_with(&now), facts(&now)).work, Step::Fix);
    let asked = done(&fixing, "by hand 7");
    let sign = Standstill::MaybeOldTree;
    let open = vec![order(1, "rename x")];
    assert_eq!(need(&asked), &Need::NoProgress { sign, open });
    let pushed = checking(wish(&asked, Wish::Go).work);
    assert!(!pushed.files.has_gap && pushed.files.trees.len() == 1);
}

/// The main branch is being merged when the user takes over. `None` for a merge whose end
/// nobody knows yet.
fn taken_while_merging(merged: Option<&str>) -> Work {
    let mut facts = facts(&checking(queued()));
    facts.evidence.conflict = Some(true);
    let merging = until(told(&checking(queued()), facts).work, Step::MergeMain);
    let taken = wish(&merging, Wish::TakeOver).work;
    let end = merged.map_or(StepEnd::Stopped, |tree| StepEnd::Done(merge(tree)));
    send(&taken, &ends(&taken, end)).work
}

fn merge(tree: &str) -> Yield {
    Yield::MergedMain(Merged::Done {
        commit: Sha(format!("commit of {tree}")),
        tree: Tree(tree.into()),
    })
}

fn hand_back(work: &Work, tree: &str) -> Work {
    wish(work, gives_back(Tree(tree.into()))).work
}

/// An agent works after this one, and leaves these files.
fn after_an_agent(work: &Work, tree: &str) -> Work {
    let held = send(work, &ends(work, StepEnd::GaveUp("no".into()))).work;
    done(&until(orders(&held, "rename x"), Step::Fix), tree)
}

fn asks_about_older_files(work: &Work) -> bool {
    let sign = |need: &Need| match need {
        Need::NoProgress { sign, .. } => Some(*sign),
        _ => None,
    };
    let sign = match &work.hold {
        Some(Hold::Needs(need)) => sign(need),
        _ => None,
    };
    sign == Some(Standstill::OldTree)
}

#[test]
fn a_merge_that_ends_while_the_user_only_looks_is_no_question() {
    let ended = taken_while_merging(Some("merged"));
    assert_eq!(hand_back(&ended, "merged").hold, None);

    let unknown = taken_while_merging(None);
    let found = send(&unknown, &finds(&unknown, Found::Done(merge("merged")))).work;
    assert_eq!(hand_back(&found, "merged").hold, None);
}

#[test]
fn a_user_who_undoes_a_merge_on_purpose_is_not_asked() {
    let taken = taken_while_merging(Some("merged"));
    let before = taken.files.trees[0].0.clone();
    assert_eq!(hand_back(&taken, &before).hold, None);
}

#[test]
fn an_agent_that_goes_back_to_a_merge_from_before_a_change_of_the_user_is_a_question() {
    let taken = taken_while_merging(Some("merged"));
    // The user has answered for the files before, so files that nobody knows are no question.
    let files = Files {
        has_gap: true,
        ..taken.files.clone().answered()
    };
    let answered = Work {
        files,
        ..taken.clone()
    };
    for taken in [taken, answered] {
        let back = hand_back(&taken, "by hand");
        assert_eq!(back.hold, None);
        for step in [Step::Test, Step::Inspect] {
            // The second time, the change of the user is the newest commit.
            let asked = after_an_agent(&until(back.clone(), step), "merged");
            assert!(asks_about_older_files(&asked), "{step:?}: {asked:?}");
        }
    }
}

#[test]
fn an_agent_that_goes_back_to_a_commit_of_the_user_from_before_more_changes_is_a_question() {
    let taken = wish(&checking(queued()), Wish::TakeOver).work;
    let back = Wish::HandBack(GivenBack {
        files: Tree("mine and more".into()),
        commit: Tree("mine".into()),
    });
    let back = wish(&taken, back).work;
    assert_eq!(back.hold, None);
    let asked = after_an_agent(&until(back.clone(), Step::Test), "mine");
    assert!(asks_about_older_files(&asked), "{asked:?}");
    let goes_on = after_an_agent(&until(back, Step::Test), "mine and even more");
    assert!(!asks_about_older_files(&goes_on), "{goes_on:?}");
}

#[test]
fn a_user_who_takes_back_their_own_commit_is_not_asked() {
    let work = checking(queued());
    let before = last_files(&work);
    let taken = wish(&work, Wish::TakeOver).work;
    let back = Wish::HandBack(GivenBack {
        files: before.clone(),
        commit: Tree("mine".into()),
    });
    let back = wish(&taken, back).work;
    assert_eq!(back.hold, None);
    assert_eq!(back.files.trees.last(), Some(&before));
}

#[test]
fn a_merge_whose_end_is_only_found_after_the_hand_back_comes_before_the_users_files() {
    let unknown = taken_while_merging(None);
    let before = unknown.files.trees[0].clone();
    let theirs = |name: &str| Tree(name.into());
    for (tree, files) in [
        (
            "by hand",
            vec![before.clone(), theirs("merged"), theirs("by hand")],
        ),
        ("merged", vec![before.clone(), theirs("merged")]),
        (
            &before.0,
            vec![before.clone(), theirs("merged"), before.clone()],
        ),
    ] {
        let back = hand_back(&unknown, tree);
        assert_eq!(back.hold, None, "{tree}");
        let found = send(&back, &finds(&back, Found::Done(merge("merged")))).work;
        assert_eq!(found.files.trees, files, "{tree}");
    }
}

#[test]
fn late_files_of_a_merge_keep_the_answers_and_the_first_files() {
    let list = |names: &str| -> Vec<Tree> { names.chars().map(|name| Tree(name.into())).collect() };
    let late = |folder: Folder, names: &str| {
        let files = Files {
            folder,
            trees: list(names),
            ..Files::default()
        };
        files.with_late(&Tree("m".into()))
    };
    for (names, after) in [
        ("abb", "ambb"),
        ("aa", "amaa"),
        ("a", "ama"),
        ("amb", "amb"),
        ("", "m"),
    ] {
        let files = late(Folder::Known, names);
        assert_eq!(files.trees, list(after), "{names}");
        assert_eq!(files.folder, Folder::Known);
    }
    // Nobody has looked at the folder since the merge.
    let files = late(Folder::default(), "ab");
    assert_eq!(files.trees, list("abm"));
    assert!(files.is_unread());
}

/// The same files, but GitHub has to say something about them.
fn checking_with(work: &Work) -> Work {
    Work {
        phase: Phase::Checking,
        step: None,
        files: Files {
            folder: Folder::Known,
            ..work.files.clone()
        },
        ..work.clone()
    }
}

#[test]
fn orders_with_the_same_words_are_two() {
    let work = until(orders(&checking(queued()), "again"), Step::Fix);
    let paused = wish(&work, Wish::Pause).work;
    let both = orders(&paused, "again");
    assert_eq!(both.open, [order(1, "again"), order(2, "again")]);
    let ended = send(&both, &finds(&both, Found::Done(good(&both)))).work;
    assert_eq!(ended.carried_out, [order(1, "again")]);
    assert_eq!(ended.open, [order(2, "again")]);
}

#[test]
fn dropping_a_work_that_the_user_has_says_so() {
    let taken = wish(&checking(queued()), Wish::TakeOver).work;
    let left = wish(&taken, Wish::Drop).work.left_over();
    let text = left.expect("the folder").to_string();
    assert_eq!(text, "Left behind: you still had the folder.");
}

#[test]
fn a_step_that_was_stopped_for_a_question_of_the_team_is_looked_at() {
    let reviewing = until(queued(), Step::Review);
    let team = wish(&reviewing, Wish::Sent(Told::default())).work;
    let stopped = send(&team, &ends(&team, StepEnd::Stopped)).work;
    let held = Work {
        hold: Some(Hold::Needs(Need::NotCleanWithTeam(vec![]))),
        wait: None,
        ..stopped
    };
    assert_eq!(looks(&wish(&held, Wish::Go)), Step::Review);
}

#[test]
fn a_work_that_waited_for_a_slot_asks_if_its_limit_is_used_up_by_now() {
    let work = until(queued(), Step::Prepare);
    let waiting = send(&work, &well(&work)).work;
    assert!(waiting.waits_for_agent());
    let used = Work {
        spent: Spent {
            seconds: 100 * 60 * 60,
            ..Spent::default()
        },
        ..waiting
    };
    let asked = send(&used, &Event::Start);
    assert_eq!(asked.order, None);
    assert!(matches!(
        need(&asked.work),
        Need::WorkLimit(LimitKind::Time)
    ));
}

#[test]
fn a_change_that_a_stopped_agent_took_away_is_a_question_after_the_hand_back() {
    let old = last_files(&checking(queued()));
    let work = until(orders(&untested_change(), "rename x"), Step::Fix);
    let taken = wish(&work, Wish::TakeOver).work;
    let back = wish(&taken, gives_back(old));
    assert_eq!(back.order, None);
    assert!(text(&back.work).contains("older files"));
    assert_eq!(back.work.open, [order(1, "rename x")]);
    // The step that was stopped still comes to its end first.
    let next = wish(&back.work, Wish::Go);
    assert_eq!(looks(&next), Step::Fix);
    let next = send(&next.work, &finds(&next.work, Found::NotDone));
    assert_eq!(does(&next), Step::Test);
}

#[test]
fn older_files_that_the_user_brought_back_are_no_question() {
    let old = last_files(&checking(queued()));
    let taken = wish(&checking(queued()), Wish::TakeOver).work;
    let changed = wish(&taken, gives_back(Tree("by hand".into()))).work;
    // The tests have ended, so the files are known.
    let taken = wish(&until(changed, Step::Commit), Wish::TakeOver).work;
    let back = wish(&taken, gives_back(old)).work;
    assert_eq!(back.hold, None);
}

#[test]
fn of_very_many_files_the_first_and_the_newest_are_remembered() {
    let tree = |nth: usize| Tree(nth.to_string());
    let files = (1..250).fold(Files::of_start(&tree(0)), |files, nth| {
        files.with(&tree(nth))
    });
    assert_eq!(files.trees.len(), 200);
    assert_eq!(files.compare(&tree(249)), Seen::Same);
    assert_eq!(files.compare(&tree(0)), Seen::Old);
    assert_eq!(files.compare(&tree(51)), Seen::Old);
    assert_eq!(files.compare(&tree(50)), Seen::MaybeOld);
}

#[test]
fn files_that_nobody_saw_before_a_take_over_may_come_back() {
    let fixing = until(orders(&checking(queued()), "rename x"), Step::Fix);
    // The agent has changed something by now, and nobody has seen that.
    let taken = wish(&fixing, Wish::TakeOver).work;
    let changed = gives_back(Tree("by hand".into()));
    let back = wish(&wish(&taken, changed).work, Wish::Pause).work;
    let next = wish(&back, Wish::SendBack("add y".into())).work;
    let next = send(&next, &finds(&next, Found::NotDone)).work;
    let asked = done(&until(next, Step::Fix), "of the first agent");
    assert!(text(&asked).contains("may be older files"));
}
