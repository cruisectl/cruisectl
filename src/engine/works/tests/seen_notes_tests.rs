//! What the saved steps show about the notes of the user.

use uuid::Uuid;

use super::*;
use crate::domain::samples::noted;
use crate::domain::work::RefusedNote;
use crate::engine::works::seen_notes::seen_notes;

const WHO: OrderId = OrderId(1);

fn note(id: u64) -> Open {
    let mut note = noted();
    note.note.body = format!("Rename {id}");
    let id = OrderId(id);
    Open::Noted { id, note }
}

fn tree(name: &str) -> Tree {
    Tree(name.into())
}

fn sha(name: &str) -> Sha {
    Sha(name.into())
}

/// The saved lines of steps, one after the other.
#[derive(Default)]
struct Steps(Vec<StepLine>);

impl Steps {
    fn step(mut self, step: Step, before: Before, result: StepResult) -> Self {
        let id = Uuid::from_u128(self.0.len() as u128 + 1);
        let record = StepRecord {
            id,
            step,
            attempt: 1,
            before,
            began: Timestamp::UNIX_EPOCH,
            is_left: false,
            is_stopped: false,
            is_counted: false,
            is_gone: false,
            is_lost: false,
            why: None,
        };
        let ended = StepPart::Ended {
            result,
            spent: None,
            at: Timestamp::UNIX_EPOCH,
        };
        for part in [StepPart::Began(Box::new(record)), ended] {
            self.0.push(StepLine { step: id, part });
        }
        self
    }

    fn fix(self, told: Vec<Open>, trees: [&str; 2], result: StepResult) -> Self {
        let before = Before {
            tree: Some(tree(trees[0])),
            told,
            ..Before::default()
        };
        self.step(Step::Fix, before, result)
    }

    /// The agent was told of the first note and says this about it.
    fn says(self, trees: [&str; 2], how: Settled) -> Self {
        let answer = Answer {
            point: note(1),
            how,
        };
        let files = files(trees[1], vec![answer], Vec::new());
        self.fix(vec![note(1)], trees, done(files))
    }

    fn commit(self, name: &str) -> Self {
        let commit = Yield::Commit(Some(sha(name)));
        self.step(Step::Commit, Before::default(), done(commit))
    }

    fn ends(&self, work: &Work) -> Vec<NoteEnd> {
        let (notes, _) = seen_notes(work, &self.0);
        notes.into_iter().map(|note| note.end).collect()
    }
}

fn files(name: &str, answers: Vec<Answer>, not_told: Vec<Open>) -> Yield {
    Yield::Files {
        tree: tree(name),
        answers,
        not_told,
        to_know: None,
    }
}

fn done(what: Yield) -> StepResult {
    StepResult::Said(StepEnd::Done(what))
}

fn work() -> Work {
    let (id, story) = (WorkId(Uuid::from_u128(1)), StoryKey("PAY-1".into()));
    let (repo, branch) = ("shop/pay".into(), "feat/pay-1".into());
    Work::new(id, story, repo, branch, Timestamp::UNIX_EPOCH)
}

/// It has carried out the first note.
fn done_work() -> Work {
    Work {
        done_notes: vec![WHO],
        ..work()
    }
}

fn claims(words: &str) -> Settled {
    Settled::Changed(words.into())
}

fn changed(words: &str, commit: &str) -> NoteEnd {
    NoteEnd::Changed {
        words: Some(words.into()),
        commit: Some(commit.into()),
    }
}

/// Later commits are about something else.
#[test]
fn a_note_names_the_first_commit_after_it() {
    let steps = Steps::default().commit("0000000");
    let steps = steps.says(["a", "b"], claims("Done."));
    let steps = steps.commit("1111111").commit("2222222");
    assert_eq!(steps.ends(&done_work()), [changed("Done.", "1111111")]);
}

/// The user can agree to what a merge lacks while the agent does a note in the same round.
#[test]
fn a_commit_that_lacks_something_on_purpose_is_named_too() {
    let steps = Steps::default().says(["a", "b"], claims("Done."));
    let without = Yield::CommitWithout {
        commit: sha("1111111"),
        left_out: Vec::new(),
    };
    let steps = steps.step(Step::Commit, Before::default(), done(without));
    let steps = steps.commit("2222222");
    assert_eq!(steps.ends(&done_work()), [changed("Done.", "1111111")]);
}

/// The second one only finishes what the first one had begun.
#[test]
fn an_agent_that_was_cut_short_may_have_changed_it() {
    let cut = StepResult::Said(StepEnd::Stopped);
    let steps = Steps::default().fix(vec![note(1)], ["a", "b"], cut);
    let steps = steps.says(["b", "b"], claims("It is there."));
    let steps = steps.commit("1111111");
    let expected = [changed("It is there.", "1111111")];
    assert_eq!(steps.ends(&done_work()), expected);
}

/// Only the work knows whether files have changed for it, and whether they still are that way.
#[test]
fn a_claim_proves_nothing() {
    let steps = Steps::default().says(["a", "b"], claims("Done."));
    assert_eq!(steps.ends(&work()), [NoteEnd::Dropped]);
    let carried_out = Work {
        carried_out: vec![note(1)],
        ..work()
    };
    let not_yet = NoteEnd::Changed {
        words: Some("Done.".into()),
        commit: None,
    };
    assert_eq!(steps.ends(&carried_out), [not_yet]);
    assert_eq!(steps.commit("1111111").ends(&work()), [NoteEnd::Dropped]);
}

/// The first change was taken back, so its commit says nothing about the second one.
#[test]
fn a_note_that_was_done_again_names_the_later_commit() {
    let steps = Steps::default().says(["a", "b"], claims("Done."));
    let steps = steps.commit("1111111");
    let steps = steps.says(["a", "c"], claims("Done anew."));
    let steps = steps.commit("2222222");
    let expected = [changed("Done anew.", "2222222")];
    assert_eq!(steps.ends(&done_work()), expected);
}

/// Otherwise it would look as if the agent had kept something from the user.
#[test]
fn a_note_that_no_agent_heard_of_has_no_answer() {
    let end = done(files("b", Vec::new(), vec![note(1)]));
    let steps = Steps::default().fix(vec![note(1)], ["a", "b"], end);
    assert_eq!(steps.ends(&work()), [NoteEnd::Dropped]);
}

#[test]
fn nothing_is_open_in_a_work_that_is_over() {
    let mut work = work();
    work.open = vec![note(1)];
    assert_eq!(Steps::default().ends(&work), [NoteEnd::Open]);
    work.phase = Phase::Merged;
    assert_eq!(Steps::default().ends(&work), [NoteEnd::Dropped]);
}

#[test]
fn the_newest_notes_are_shown_and_the_others_counted() {
    let told = (1..=32).map(note).collect();
    let end = done(files("b", Vec::new(), Vec::new()));
    let steps = Steps::default().fix(told, ["a", "b"], end);
    let (notes, earlier) = seen_notes(&work(), &steps.0);
    assert_eq!((notes.len(), earlier), (30, 2));
    assert_eq!(notes[0].text, "Rename 3");
}

/// The code can have changed between two tries.
#[test]
fn a_note_has_the_doubt_that_it_had_last() {
    let mut later = note(1);
    if let Open::Noted { note, .. } = &mut later {
        note.may_not_fit = true;
    }
    let mut first = note(1);
    if let Open::Noted { note, .. } = &mut first {
        note.may_not_fit = false;
    }
    let end = || StepResult::Said(StepEnd::Stopped);
    let steps = Steps::default().fix(vec![first], ["a", "a"], end());
    let steps = steps.fix(vec![later], ["a", "a"], end());
    let (notes, _) = seen_notes(&work(), &steps.0);
    let place = &notes[0].place;
    assert!(place.ends_with(" (the code may have changed)"), "{place}");
}

/// What was saved can be damaged, so nobody trusts that it was cleaned before.
#[test]
fn nothing_of_a_note_can_control_the_terminal() {
    const EVIL: &str = "a\u{1b}[2J\u{202e}b";
    let mut evil = note(1);
    if let Open::Noted { note, .. } = &mut evil {
        note.note.body = EVIL.into();
        note.note.path = EVIL.into();
    }
    let Open::Noted { note, .. } = evil.clone() else {
        panic!("a note");
    };
    let answers = [
        Settled::Changed(EVIL.into()),
        Settled::Rejected(EVIL.into()),
    ];
    let mut all = Vec::new();
    for how in answers {
        let answer = Answer {
            point: evil.clone(),
            how,
        };
        let end = done(files("b", vec![answer], Vec::new()));
        let steps = Steps::default().fix(vec![evil.clone()], ["a", "b"], end);
        all.extend(seen_notes(&done_work(), &steps.0).0);
    }
    let mut asks = work();
    asks.refused_notes = vec![RefusedNote {
        id: WHO,
        note,
        reason: Some(EVIL.into()),
    }];
    let steps = Steps::default().fix(vec![evil], ["a", "a"], StepResult::Unknown);
    all.extend(seen_notes(&asks, &steps.0).0);
    assert_eq!(all.len(), 3);
    assert_eq!(all[2].end, NoteEnd::Refused(Some("a[2Jb".into())));
    let json = serde_json::to_string(&all).expect("JSON");
    for hidden in ["\\u001b", "\u{202e}"] {
        assert!(!json.contains(hidden), "{json}");
    }
}
