//! A comment of a person that the user gives to the agent.

use super::support::*;
use crate::domain::pr_text::code_without_secrets;
use crate::domain::work::*;
use crate::domain::{FilePlace, RemarkId, samples};

fn comment(name: &str) -> Picked {
    Picked {
        remark: RemarkId(name.into()),
        text: format!("Rename {name}."),
        place: Some(FilePlace {
            path: "src/pay.rs".into(),
            line: Some(4),
        }),
        is_cut: false,
    }
}

fn point(number: u64, name: &str) -> Open {
    Open::Picked {
        id: OrderId(number),
        comment: comment(name),
    }
}

fn pick(work: &Work, name: &str) -> Next {
    wish(work, Wish::Pick(comment(name)))
}

fn clean_work() -> Work {
    all_fine(&checking(queued()))
}

/// GitHub has nothing against it any more.
fn all_fine(work: &Work) -> Work {
    let mut work = work.clone();
    for _ in 0..50 {
        work = match (&work.step, work.phase) {
            (None, Phase::Clean) => return work,
            (None, _) => told(&work, facts(&work)).work,
            (Some(_), _) => send(&work, &well(&work)).work,
        };
    }
    panic!("it never gets clean: {work:?}");
}

/// The agent has begun, so it doesn't hear of anything new.
fn running(work: Work) -> Work {
    let mut work = until(work, Step::Fix);
    while work.step.as_ref().is_some_and(|record| record.attempt == 0) {
        work = send(&work, &well(&work)).work;
    }
    work
}

#[test]
fn a_picked_comment_starts_new_rounds() {
    let work = checking(queued());
    let next = told(&work, failing(&work, "lint", "bad"));
    let work = checking(next.work);
    assert_eq!(work.round, 1);
    let clean = clean_work();
    assert_eq!(clean.phase, Phase::Clean);
    for work in [work, clean] {
        let next = pick(&work, "a");
        assert_eq!(next.work.phase, Phase::Doing(Step::Fix));
        assert_eq!(next.work.round, 1, "the first of the new ones");
        assert_eq!(next.work.open, [point(1, "a")]);
        assert!(next.work.waits_for_agent());
        let done = checking(next.work);
        assert_eq!(done.open, [], "the agent was told");
    }
}

#[test]
fn a_comment_that_is_picked_during_a_step_is_for_the_next_agent() {
    let fixing = running(pick(&clean_work(), "a").work);
    let testing = until(fixing.clone(), Step::Test);
    let pushing = until(fixing.clone(), Step::Push);
    for work in [fixing, testing, pushing] {
        let next = pick(&work, "b");
        assert_eq!(next.order, None, "{:?}", work.phase);
        assert_eq!((next.work.phase, &next.work.step), (work.phase, &work.step));

        let done = checking(next.work);
        assert_eq!(done.open, [point(2, "b")], "{:?}", work.phase);
        let again = told(&done, facts(&done)).work;
        assert_eq!(again.phase, Phase::Doing(Step::Fix));
        let done = checking(again);
        assert_eq!(done.open, []);
        assert_eq!(all_fine(&done).phase, Phase::Clean);
    }
}

/// Otherwise it would be a question at once, although the user has just asked for more.
#[test]
fn a_comment_that_is_picked_during_the_last_round_gets_new_ones() {
    let mut work = running(pick(&clean_work(), "a").work);
    work.round = ROUNDS;
    let done = checking(pick(&work, "b").work);
    let again = told(&done, facts(&done)).work;
    assert_eq!((again.phase, again.round), (Phase::Doing(Step::Fix), 2));

    let mut work = until(pick(&clean_work(), "a").work, Step::Push);
    work.round = ROUNDS;
    let done = checking(pick(&work, "b").work);
    let again = told(&done, facts(&done)).work;
    assert_eq!((again.phase, again.round), (Phase::Doing(Step::Fix), 1));
}

#[test]
fn a_picked_comment_answers_a_question() {
    let mut work = clean_work();
    work.hold = Some(Hold::Needs(Need::CheckNeedsYou("deploy".into())));
    let next = pick(&work, "a").work;
    assert_eq!((next.phase, next.hold), (Phase::Doing(Step::Fix), None));
    assert_eq!(next.open, [point(1, "a")]);
}

#[test]
fn a_comment_picked_from_what_the_team_has_is_finished_for_them() {
    let work = wish(&clean_work(), Wish::Sent(Told::default())).work;
    assert_eq!(work.phase, Phase::WithTeam);
    let next = pick(&work, "a").work;
    assert_eq!(next.phase, Phase::Doing(Step::Fix));
    assert!(next.is_finishing);
}

#[test]
fn an_agent_gets_only_comments_that_it_can_do_something_about() {
    let work = clean_work();
    let refuses = |work: &Work, comment: Picked, why: NotPicked| {
        assert_eq!(work.why_not_picked(&comment), Some(why));
        let next = wish(work, Wish::Pick(comment));
        assert_eq!(next, Next::rest(work.clone()), "{why:?}");
    };
    assert_eq!(work.why_not_picked(&comment("a")), None);

    let blank = Picked {
        text: " \n\u{200b}".into(),
        ..comment("a")
    };
    refuses(&work, blank, NotPicked::Empty);

    let taken = wish(&work, Wish::TakeOver).work;
    refuses(&taken, comment("a"), NotPicked::NotNow);
    let over = wish(&work, Wish::Drop).work;
    refuses(&over, comment("a"), NotPicked::NotNow);
    refuses(
        &until(queued(), Step::Build),
        comment("a"),
        NotPicked::NotNow,
    );

    let without_pr = Work {
        pr: None,
        ..work.clone()
    };
    refuses(&without_pr, comment("a"), NotPicked::NotNow);

    let mut full = pick(&work, "a").work;
    refuses(&full, comment("a"), NotPicked::Known);
    let edited = Picked {
        text: "Rename it to b.".into(),
        ..comment("a")
    };
    assert_eq!(full.why_not_picked(&edited), None);
    for number in 1..MOST_PICKED {
        full = pick(&full, &format!("more {number}")).work;
    }
    assert_eq!(full.open.len(), MOST_PICKED);
    refuses(&full, comment("z"), NotPicked::TooMany);
}

/// Whoever knows of the question has read what was picked, also after a restart.
#[test]
fn a_question_shows_the_words_of_a_picked_comment() {
    let hold = Hold::Needs(Need::RoundsUsed(vec![point(1, "a"), point(2, "b")]));
    assert_eq!(hold.unsaid(), ["Rename a.", "Rename b."]);
    let named = "a comment that you picked";
    assert!(
        hold.details()
            .concat()
            .contains("2 comments that you picked")
    );
    let left = LeftOver {
        orders: vec![point(1, "a")],
        ..LeftOver::default()
    };
    assert!(left.to_string().contains(named), "{left}");
    assert_eq!(left.unsaid(), ["Rename a."]);
}

#[test]
fn an_agent_gets_what_the_user_could_read() {
    let long = "é".repeat(5_000);
    let raw = Picked {
        text: format!("\u{1b}[31mRed\u{202e}\n\tline {long}"),
        place: Some(FilePlace {
            path: "src/\u{1b}[2Jpay.rs".into(),
            line: None,
        }),
        ..comment("a")
    };
    let tidy = raw.tidy();
    assert!(!tidy.text.contains(['\u{1b}', '\u{202e}']), "{}", tidy.text);
    assert!(tidy.text.contains('\n'));
    assert_eq!(tidy.text.chars().count(), 4_001, "with a mark at the end");
    assert!(tidy.is_cut && tidy.text.ends_with('…'));
    let path = tidy.place.as_ref().map(|place| place.path.as_str());
    assert!(!path.is_some_and(|path| path.contains('\u{1b}')));
    assert_eq!(tidy.clone().tidy(), tidy);
    assert_eq!(comment("a").tidy(), comment("a"));
}

/// Half of a secret is found by nobody later.
#[test]
fn a_comment_is_cut_before_a_secret_and_not_within_it() {
    let password = "postgres://shop:pa55word@db.example/pay";
    let end = samples::key_edge("END");
    let key = format!("{}{end}", format!("{}\n", "a1B2".repeat(16)).repeat(3));
    let escaped = samples::token().replace('_', "\\_");
    for secret in [samples::token(), password.into(), escaped, key] {
        for before in [3_960, 3_980, 3_990] {
            let start = format!("{}words", "word ".repeat(before / 5 - 1));
            let raw = Picked {
                text: format!("{start}\n{secret} is there"),
                ..comment("a")
            };
            let tidy = raw.tidy();
            assert!(tidy.text.starts_with(&start), "{}", tidy.text);
            let safe = code_without_secrets(&tidy.text);
            for part in ["a1B2", "pa5"] {
                assert!(!safe.contains(part), "{before} {part}: {}", &safe[3_950..]);
            }
            assert!(tidy.is_cut && tidy.text.ends_with('…'));
            assert_eq!(tidy.clone().tidy(), tidy);
        }
    }
}

/// The agent then hears that the rest was hidden with it.
#[test]
fn a_comment_can_be_cut_within_a_key_that_has_begun() {
    let begin = samples::key_edge("BEGIN");
    let text = format!("{begin}\n{}", "a1B2\n".repeat(1_000));
    let raw = Picked {
        text,
        ..comment("a")
    };
    assert!(raw.tidy().text.starts_with(&format!("{begin}\na1B2")));
}

/// Or an agent takes a comment for whole that goes on.
#[test]
fn a_comment_is_only_marked_as_cut_if_something_is_missing() {
    let tidy = |length| {
        let text = "é".repeat(length);
        Picked {
            text,
            ..comment("a")
        }
        .tidy()
    };
    let whole = tidy(4_000);
    assert_eq!((whole.text, whole.is_cut), ("é".repeat(4_000), false));
    let cut = tidy(4_001);
    assert_eq!((cut.text, cut.is_cut), ("é".repeat(4_000) + "…", true));
}
