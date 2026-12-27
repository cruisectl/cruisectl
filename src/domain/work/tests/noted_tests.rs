//! Notes of the user on lines, which go back to the agent together.

use uuid::Uuid;

use super::support::*;
use crate::domain::samples::noted;
use crate::domain::work::*;
use crate::domain::{LineRemark, Sha};

/// Each number is another note.
pub fn noted_at(number: u64) -> Noted {
    let note = LineRemark {
        id: Uuid::from_u128(u128::from(number)),
        body: format!("Rename {number}."),
        ..noted().note
    };
    Noted {
        note,
        commit: Some(Sha("a1b2c3".into())),
        may_not_fit: false,
    }
}

fn point(order: u64, number: u64) -> Open {
    Open::Noted {
        id: OrderId(order),
        note: noted_at(number),
    }
}

fn send(text: &str, notes: impl IntoIterator<Item = u64>) -> Wish {
    Wish::SendNotes {
        text: text.into(),
        notes: notes.into_iter().map(noted_at).collect(),
    }
}

fn clean_work() -> Work {
    let mut work = checking(queued());
    for _ in 0..50 {
        work = match (&work.step, work.phase) {
            (None, Phase::Clean) => return work,
            (None, _) => told(&work, facts(&work)).work,
            (Some(_), _) => super::support::send(&work, &well(&work)).work,
        };
    }
    panic!("it never gets clean: {work:?}");
}

#[test]
fn notes_go_to_the_agent_together_with_the_text() {
    let next = wish(&clean_work(), send("Also for Visa", [7, 8])).work;
    let text = Open::Wish {
        id: OrderId(1),
        text: "Also for Visa".into(),
    };
    assert_eq!(next.open, [text, point(2, 7), point(3, 8)]);
    assert_eq!((next.phase, next.round), (Phase::Doing(Step::Fix), 1));
    let done = checking(next);
    assert_eq!(done.open, [], "the agent was told");
}

#[test]
fn notes_need_no_text() {
    for blank in ["", " \n\u{200b}"] {
        let next = wish(&clean_work(), send(blank, [7])).work;
        assert_eq!(next.open, [point(1, 7)]);
        assert_eq!(next.phase, Phase::Doing(Step::Fix));
    }
    let work = clean_work();
    assert_eq!(wish(&work, send(" ", [])), Next::rest(work));
}

/// The engine can end between saving the work and taking the notes off the list of the user.
#[test]
fn an_agent_gets_the_same_note_only_once() {
    let sent = wish(&clean_work(), send("", [7])).work;
    let paused = wish(&sent, Wish::Pause).work;
    let changed = Noted {
        note: LineRemark {
            body: "Rename it all.".into(),
            ..noted_at(7).note
        },
        ..noted_at(7)
    };
    assert_eq!(
        paused.new_notes(vec![noted_at(7), noted_at(8), changed.clone()]),
        [noted_at(8), changed]
    );
    let again = wish(&paused, send("Go on", [7, 8])).work;
    let orders = again.open.iter().filter(|open| open.order().is_some());
    assert_eq!(orders.count(), 3, "{:?}", again.open);
}

#[test]
fn notes_are_refused_if_the_agent_can_do_nothing_about_them() {
    let work = clean_work();
    let refuses = |work: &Work, notes: &[Noted], why: NotNoted| {
        assert_eq!(work.why_not_noted(notes), Some(why), "{:?}", work.phase);
        let notes = notes.to_vec();
        let text = "Also this".into();
        let next = wish(work, Wish::SendNotes { text, notes });
        assert_eq!(next, Next::rest(work.clone()), "{why:?}");
    };
    let one = [noted_at(7)];
    assert_eq!(work.why_not_noted(&one), None);

    refuses(&wish(&work, Wish::TakeOver).work, &one, NotNoted::NotNow);
    refuses(&wish(&work, Wish::Drop).work, &one, NotNoted::NotNow);
    refuses(&until(queued(), Step::Build), &one, NotNoted::NotNow);
    let without_pr = Work {
        pr: None,
        ..work.clone()
    };
    refuses(&without_pr, &one, NotNoted::NotNow);
    let not_pushed = Work {
        pushed: None,
        ..work.clone()
    };
    refuses(&not_pushed, &one, NotNoted::NotNow);

    let most = u64::try_from(MOST_NOTED).expect("small");
    let many: Vec<Noted> = (0..most).map(noted_at).collect();
    assert_eq!(work.why_not_noted(&many), None);
    let more: Vec<Noted> = (0..=most).map(noted_at).collect();
    refuses(&work, &more, NotNoted::TooMany);

    let long = |letters: usize| {
        let mut one = noted_at(7);
        one.note.body = "é".repeat(letters);
        one
    };
    assert_eq!(work.why_not_noted(&[long(LONGEST_NOTED)]), None);
    refuses(&work, &[long(LONGEST_NOTED + 1)], NotNoted::TooLong);
}

/// Those that it hasn't done yet count too.
#[test]
fn notes_that_are_still_open_count_for_the_limits() {
    let sent = wish(&clean_work(), send("", [7])).work;
    let paused = wish(&sent, Wish::Pause).work;
    let most = u64::try_from(MOST_NOTED).expect("small");
    let many: Vec<Noted> = (100..100 + most).map(noted_at).collect();
    assert_eq!(paused.why_not_noted(&many), Some(NotNoted::TooMany));
    assert_eq!(paused.why_not_noted(&many[1..]), None);
}

#[test]
fn notes_on_what_the_team_has_are_finished_for_them() {
    let work = wish(&clean_work(), Wish::Sent(Told::default())).work;
    let next = wish(&work, send("", [7])).work;
    assert_eq!(next.phase, Phase::Doing(Step::Fix));
    assert!(next.is_finishing);
}

#[test]
fn a_question_shows_the_words_of_a_note() {
    let hold = Hold::Needs(Need::RoundsUsed(vec![point(1, 7), point(2, 8)]));
    assert_eq!(hold.unsaid(), ["Rename 7.", "Rename 8."]);
    let details = hold.details().concat();
    assert!(details.contains("2 notes of yours on lines"), "{details}");
    let left = LeftOver {
        orders: vec![point(1, 7)],
        ..LeftOver::default()
    };
    assert!(
        left.to_string().contains("a note of yours on a line"),
        "{left}"
    );
    assert_eq!(left.unsaid(), ["Rename 7."]);
}
