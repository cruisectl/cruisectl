//! What belongs to a question and has no room in its words.

use super::support::*;
use crate::domain::work::*;
use crate::domain::{Gap, Readiness, ReadyAnswer, RemarkId, Sha};

fn many() -> Vec<Open> {
    let remark = |id: &str| Open::Remark(RemarkId(id.into()));
    vec![
        open_check("lint"),
        open_check("lint"),
        open_check(&"x".repeat(150)),
        remark("a"),
        remark("b"),
        Open::Finding(FindingId("f".into())),
        order(1, "Use the mock"),
    ]
}

fn named() -> Vec<String> {
    vec![
        "the check \"lint\"".into(),
        "the check \"lint\"".into(),
        format!("the check \"{}\"", "x".repeat(150)),
        "2 comments of AIs".into(),
        "a finding of our review".into(),
    ]
}

#[test]
fn all_that_is_open_has_a_name() {
    for need in [
        Need::RoundsUsed(many()),
        Need::NotCleanWithTeam(many()),
        Need::Disputed(many()),
        Need::NoProgress {
            sign: Standstill::SameFailure,
            open: many(),
        },
        Need::NotFinished {
            left: LeftOver::default(),
            points: many(),
        },
    ] {
        let hold = Hold::Needs(need);
        assert_eq!(hold.details(), named(), "{hold}");
    }
    assert_eq!(
        Hold::Needs(Need::RoundsUsed(many())).unsaid(),
        ["Use the mock"]
    );
}

/// Its question has room for the start of a command only.
#[test]
fn the_whole_command_to_log_in_is_there_for_both_agents() {
    let command = format!("CLAUDE_CONFIG_DIR={} claude", "x".repeat(400));
    for need in [
        Need::Login(command.clone()),
        Need::ReviewerLogin(command.clone()),
    ] {
        assert_eq!(Hold::Needs(need).unsaid(), [command.as_str()]);
    }
}

/// The question has the page of the first one only, and counts the others.
#[test]
fn every_failed_check_that_is_no_run_is_named() {
    let hold = |name: &str, more: &[&str]| {
        Hold::Needs(Need::CheckElsewhere {
            name: name.into(),
            page: None,
            more: more.iter().map(|name| (*name).into()).collect(),
        })
    };
    let two = hold("sonar", &["vercel"]);
    assert_eq!(
        two.details(),
        ["the check \"sonar\"", "the check \"vercel\""]
    );
    let one = hold("sonar", &[]);
    assert_eq!((one.details(), one.unsaid()), (Vec::new(), Vec::new()));
    // It ends in what sets it apart from others.
    let long = format!("{}end", "sonar ".repeat(40));
    assert_eq!(hold(&long, &[]).unsaid(), [long]);
}

#[test]
fn every_reason_why_nobody_can_prove_it_is_named() {
    let gaps = vec![
        Gap::CheckStale("lint".into()),
        Gap::RequiredMissing("deploy".into()),
    ];
    let texts: Vec<String> = gaps.iter().map(ToString::to_string).collect();
    assert_eq!(Hold::Needs(Need::Unproven(gaps.clone())).details(), texts);
    // The question has the only one already.
    let one = Hold::Needs(Need::Unproven(gaps[..1].to_vec()));
    assert!(one.to_string().contains(&texts[0]));
    assert_eq!(one.details(), Vec::<String>::new());
}

#[test]
fn a_question_that_names_everything_repeats_nothing() {
    let left = LeftOver {
        commit: Some(Sha("a1".into())),
        change: Change::Yes,
        ..LeftOver::default()
    };
    let hold = Hold::Needs(Need::NotFinished {
        left: left.clone(),
        points: Vec::new(),
    });
    assert_eq!(hold.details(), Vec::<String>::new());
    assert_eq!(left.details(), Vec::<String>::new());
}

/// Otherwise the user would throw away something that nobody has told them about.
#[test]
fn what_is_left_behind_is_named_as_a_whole() {
    let long = "x".repeat(300);
    let left = LeftOver {
        orders: vec![order(1, "one"), order(2, &long)],
        done: vec![order(3, "three"), order(4, "four"), order(5, "five")],
        commit: Some(Sha("a1".into())),
        change: Change::Yes,
        is_incomplete: false,
    };
    assert_eq!(left.details(), ["the commit \"a1\"", "uncommitted changes"]);
    let unsaid = left.unsaid();
    assert!(unsaid.contains(&long), "{unsaid:?}");
    for text in ["one", "three", "four", "five"] {
        let is_said = left.to_string().contains(&format!("\"{text}\""));
        assert!(is_said || unsaid.contains(&text.into()), "{text}: {left}");
    }
}

#[test]
fn what_the_question_calls_done_is_not_open() {
    let open = vec![
        Open::Undo {
            id: OrderId(1),
            check: WeakId("w1".into()),
        },
        open_check("lint"),
    ];
    let of = |sign| {
        let open = open.clone();
        Hold::Needs(Need::NoProgress { sign, open }).details()
    };
    assert_eq!(of(Standstill::Undone), ["the check \"lint\""]);
    assert_eq!(
        of(Standstill::SameFailure),
        ["the check \"lint\"", "undoing a weakened check"]
    );
}

#[test]
fn a_question_about_the_story_has_its_reason_and_every_question() {
    let long = "x".repeat(300);
    let need = Need::NotReady(ReadyAnswer {
        readiness: Readiness::TooBig(long.clone()),
        questions: vec!["Who pays?".into(), "When?".into()],
    });
    let expected = [long.as_str(), "Who pays?", "When?"];
    assert_eq!(Hold::Needs(need).unsaid(), expected);
    let not_settled = Need::ChecksNotSettled {
        step: Step::Agree,
        why: long.clone(),
    };
    assert_eq!(
        Hold::Needs(not_settled).unsaid(),
        std::slice::from_ref(&long)
    );
    assert_eq!(Hold::Needs(Need::NotChecked(long.clone())).unsaid(), [long]);
}

/// The words of the user come first, since they matter most to them.
#[test]
fn what_an_agent_had_to_do_names_the_wishes_and_the_failed_tests_too() {
    let long = "y".repeat(300);
    let points = [
        open_check("lint"),
        Open::Remark(RemarkId("a".into())),
        Open::Remark(RemarkId("b".into())),
        order(1, "Use the \"mock\""),
        order(2, &long),
    ];
    let expected = [
        "your words \"Use the 'mock'\"".to_owned(),
        format!("your words \"{}…\"", "y".repeat(100)),
        "the tests that failed".into(),
        "the check \"lint\"".into(),
        "2 comments of AIs".into(),
    ];
    assert_eq!(in_few_words(&points, true), expected);
    assert_eq!(in_few_words(&[], true), ["the tests that failed"]);
    assert_eq!(in_few_words(&[], false), Vec::<String>::new());
}

/// A change can break every check of a big repo.
#[test]
fn many_checks_and_wishes_are_counted() {
    let checks = |count: u8| -> Vec<Open> {
        let names = (1..=count).map(|number| format!("c{number}"));
        names.map(|name| open_check(&name)).collect()
    };
    let three = "the checks \"c1\", \"c2\" and \"c3\"";
    assert_eq!(in_few_words(&checks(3), false), [three]);
    // The words "1 more" take as much room as the one that they leave out.
    let four = "the checks \"c1\", \"c2\", \"c3\" and \"c4\"";
    assert_eq!(in_few_words(&checks(4), false), [four]);
    let many = "the checks \"c1\", \"c2\", \"c3\" and 27 more";
    assert_eq!(in_few_words(&checks(30), false), [many]);

    let wishes = |count: u8| -> Vec<Open> {
        let all = 1..=count;
        all.map(|number| order(number.into(), &format!("w{number}")))
            .collect()
    };
    let words = |number: u8| format!("your words \"w{number}\"");
    let named = [1, 2, 3].map(words);
    assert_eq!(in_few_words(&wishes(3), false), named);
    assert_eq!(in_few_words(&wishes(4), false), [1, 2, 3, 4].map(words));
    let more = "2 more things that you told it".to_owned();
    assert_eq!(
        in_few_words(&wishes(5), false),
        [&named[..], &[more]].concat()
    );
}

/// Anybody who can change a workflow chooses them.
#[test]
fn a_long_name_of_a_check_is_cut() {
    let check = open_check(&"x".repeat(320));
    let [text] = &in_few_words(&[check], false)[..] else {
        panic!("one text");
    };
    assert!(text.len() < 100 && text.ends_with("…\""), "{text}");
}
