use super::super::summary::{AppTrial, SummaryFacts, TestsRun, summary};
use super::*;
use crate::domain::Sha;
use crate::domain::pr_text::private::nothing_private;
use crate::domain::review::{
    About, Decision, Described, FindingPlace, FindingState, LeftOut, PlaceFound, Weight,
};
use crate::domain::work::FindingId;

fn words(text: &str) -> Said {
    Said::of(text).expect("some words")
}

fn finding(state: FindingState, decision: Option<Decision>) -> AiFinding {
    AiFinding {
        id: FindingId("f1".into()),
        about: About::Code,
        criterion: None,
        place: Some(FindingPlace {
            path: "src/pay.rs".into(),
            line: Some(3),
            found: PlaceFound::Yes,
        }),
        words: words("The number gets into the log"),
        weight: Weight::High,
        state,
        decision,
        seen: Sha("c1".into()),
        more: None,
    }
}

fn rejected(reply: Reply) -> FindingState {
    FindingState::Rejected {
        reason: words("It is a test number"),
        reply,
    }
}

fn answer(findings: Vec<AiFinding>) -> ReviewAnswer {
    ReviewAnswer {
        commit: Sha("c1".into()),
        criteria: Vec::new(),
        description: Some(Described::Fits),
        findings,
        checked: vec![words("The form"), words("The log")],
        left_out: LeftOut::default(),
    }
}

fn told(answer: &ReviewAnswer) -> Reviewed {
    reviewed(answer, Shown::Words, &|text| text.to_string())
}

fn said(answer: &ReviewAnswer) -> String {
    let told = told(answer);
    let facts = SummaryFacts {
        commit: &Sha("c1".into()),
        tests: TestsRun::Passed,
        review: SecondReview::Done(told.count),
        proven: None,
        reviewed: Some(&told.text),
        trial: AppTrial::NoCommand,
        lacks_copilot: false,
        is_clean: true,
        said: None,
        is_withheld: false,
    };
    summary(&facts, &nothing_private())
}

#[test]
fn each_finding_is_counted_as_what_it_is() {
    let one = Count {
        found: 1,
        ..Count::default()
    };
    let cases = [
        (FindingState::Open, None, Count { open: 1, ..one }, "Open."),
        // Only a claim until the next review.
        (
            FindingState::Fixed(Sha("c2".into())),
            None,
            Count { open: 1, ..one },
            "The agent that wrote the change says that it is fixed. Nobody has checked that yet.",
        ),
        (
            FindingState::Gone {
                fixed: Some(Sha("c2".into())),
            },
            None,
            Count { fixed: 1, ..one },
            "",
        ),
        // Nobody says that it was fixed.
        (
            FindingState::Gone { fixed: None },
            None,
            Count { settled: 1, ..one },
            "",
        ),
        (
            rejected(Reply::Agrees),
            None,
            Count { rejected: 1, ..one },
            "Rejected by the agent that wrote the change, and the reviewer agrees: \
             `It is a test number`",
        ),
        (
            rejected(Reply::No),
            None,
            Count { disputed: 1, ..one },
            "Rejected by the agent that wrote the change, but the reviewer still sees it: \
             `It is a test number`",
        ),
        (
            rejected(Reply::NotYet),
            None,
            Count { disputed: 1, ..one },
            "Rejected by the agent that wrote the change, and the reviewer hasn't answered yet: \
             `It is a test number`",
        ),
        (
            rejected(Reply::No),
            Some(Decision::Rejects(words("Nobody reads that log"))),
            Count {
                dismissed: 1,
                ..one
            },
            "Rejected by the person who started the agent: `Nobody reads that log`",
        ),
        (
            rejected(Reply::Agrees),
            Some(Decision::Wants),
            Count { open: 1, ..one },
            "Open. The person who started the agent wants it fixed.",
        ),
    ];
    for (state, decision, count, line) in cases {
        let told = told(&answer(vec![finding(state.clone(), decision.clone())]));
        assert_eq!(told.count, count, "{state:?} {decision:?}");
        let place = "* `The number gets into the log` (`src/pay.rs`, line 3). ";
        let expected = format!("{place}{line}\n");
        assert_eq!(told.text.contains(place), !line.is_empty(), "{}", told.text);
        assert!(
            line.is_empty() || told.text.contains(&expected),
            "{}",
            told.text
        );
    }
}

#[test]
fn findings_that_were_left_out_are_open() {
    let mut answer = answer(vec![finding(FindingState::Open, None)]);
    answer.left_out.high = 2;
    answer.left_out.low = 3;
    let told = told(&answer);
    assert_eq!((told.count.found, told.count.open), (6, 6));
    assert!(
        told.text.contains("\n* 5 more that aren't listed here\n"),
        "{}",
        told.text
    );
    // Then nobody says that nothing is left.
    assert!(!said(&answer).contains("nothing that is left to do"));
}

#[test]
fn a_review_that_found_nothing_says_what_it_has_checked() {
    let text = said(&answer(Vec::new()));
    assert!(
        text.contains("* Another agent has reviewed it and found nothing to change.\n"),
        "{text}"
    );
    assert!(text.contains("* cruisectl found nothing that is left to do.\n"));
    assert!(
        text.contains("\nIt has checked:\n\n* `The form`\n* `The log`\n"),
        "{text}"
    );
}

#[test]
fn a_doubt_about_the_description_is_told() {
    let mut answer = answer(Vec::new());
    for (described, is_told) in [
        (Some(Described::Fits), false),
        (Some(Described::Differs), false),
        (Some(Described::Unsure), true),
        (None, false),
    ] {
        answer.description = described;
        let text = told(&answer).text;
        let line = "It can't tell whether the title and the description fit the change.\n";
        assert_eq!(text.contains(line), is_told, "{text}");
    }
}

/// The words come from agents, and `Said` leaves names and numbers in them.
#[test]
fn no_word_of_a_review_does_anything_on_github() {
    let mut one = finding(
        rejected(Reply::Agrees),
        Some(Decision::Rejects(words("fixes #12, says @lena"))),
    );
    one.words = words("@anna fixes #12 in /secret/work/src/a.rs ` ``");
    let mut answer = answer(vec![one]);
    answer.checked = vec![words("[a](https://a.example) @anna")];
    let clean = |text: &str| text.replace("/secret/work/", "");
    let text = reviewed(&answer, Shown::Words, &clean).text;
    assert!(!text.contains("/secret/work"), "{text}");
    assert!(!text.contains("fixes #12"), "{text}");
    for line in text.lines().filter(|line| line.contains('@')) {
        let is_code = |at: usize| line[..at].matches('`').count() > 0;
        assert!(line.match_indices('@').all(|(at, _)| is_code(at)), "{line}");
    }
}

/// What stands around each of them counts too.
#[test]
fn many_short_points_have_an_end() {
    let mut answer = answer(Vec::new());
    answer.checked = vec![words("a"); 2_000];
    let text = told(&answer).text;
    let (_, checked) = text.split_once("It has checked:").expect("a list");
    assert!(checked.chars().count() < MOST + 100, "{}", checked.len());
}

#[test]
fn a_long_review_has_an_end() {
    let long = "word ".repeat(400);
    let mut one = finding(FindingState::Open, None);
    one.words = words(&long);
    let mut answer = answer(vec![one; 50]);
    answer.checked = vec![words(&long); 30];
    let told = told(&answer);
    assert!(told.text.chars().count() < 6_500);
    assert_eq!(told.count.open, 50);
    assert!(
        told.text.contains(" more that aren't listed here\n"),
        "{}",
        told.text
    );
}

/// What an agent has written can always quote the story.
#[test]
fn without_words_only_places_and_states_are_told() {
    let mut unseen = finding(rejected(Reply::No), None);
    unseen.place = Some(FindingPlace {
        path: "visa works".into(),
        line: Some(3),
        found: PlaceFound::NoFile,
    });
    let of_user = Decision::Rejects(words("Visa works"));
    let review = answer(vec![
        finding(FindingState::Open, None),
        finding(rejected(Reply::Agrees), None),
        finding(FindingState::Open, Some(of_user)),
        unseen,
    ]);

    let told = reviewed(&review, Shown::Places, &|text| text.to_string());

    let expected = "\
Its points that nobody has fixed:

* `src/pay.rs`, line 3. Open.
* `src/pay.rs`, line 3. Rejected by the agent that wrote the change, and the reviewer agrees.
* `src/pay.rs`, line 3. Rejected by the person who started the agent.
* No place in the change. Rejected by the agent that wrote the change, but the reviewer still \
sees it.

Everybody can see this repository, so what the agents say about this stays with the person who \
started them.
";
    assert_eq!(told.text, expected);
    assert_eq!(told.count.found, 4);
}

#[test]
fn a_review_without_any_words_leaves_none_out() {
    let mut review = answer(Vec::new());
    review.checked.clear();
    let told = reviewed(&review, Shown::Places, &|text| text.to_string());
    assert!(!told.text.contains("stays with"), "{}", told.text);
}

/// The path is in the change, and only the line can be wrong.
#[test]
fn a_file_of_the_change_is_named_without_a_line_that_nobody_found() {
    for (found, expected) in [
        (PlaceFound::Yes, "* `src/pay.rs`, line 3. Open.\n"),
        (PlaceFound::NoLine, "* `src/pay.rs`. Open.\n"),
        (PlaceFound::Unread, "* `src/pay.rs`. Open.\n"),
        (PlaceFound::NoFile, "* No place in the change. Open.\n"),
    ] {
        let mut one = finding(FindingState::Open, None);
        one.place = Some(FindingPlace {
            path: "src/pay.rs".into(),
            line: Some(3),
            found,
        });
        let review = answer(vec![one]);
        let told = reviewed(&review, Shown::Places, &|text| text.to_string());
        assert!(told.text.contains(expected), "{found:?}: {}", told.text);
    }
}

/// The words of such a part may only name it, and what is wrong comes first.
#[test]
fn what_the_story_does_not_need_is_called_that() {
    let export = AiFinding {
        about: About::NotNeeded,
        words: words("An export of all payments"),
        weight: Weight::Low,
        ..finding(FindingState::Open, None)
    };
    let wrong = finding(FindingState::Open, None);
    let answer = answer(vec![export, wrong]);

    let said = said(&answer);
    let line = "* `An export of all payments` (`src/pay.rs`, line 3). The reviewer says that the \
        story doesn't need this. Open.\n";
    let at = said.find(line).expect("the part");
    assert!(
        said.find("gets into the log").expect("the mistake") < at,
        "{said}"
    );

    let places = reviewed(&answer, Shown::Places, &|text| text.to_string());
    let line =
        "* `src/pay.rs`, line 3. The reviewer says that the story doesn't need this. Open.\n";
    assert!(places.text.contains(line), "{}", places.text);
    assert_eq!(places.text.matches("doesn't need").count(), 1);
}

/// A short one, whose first line has signs of Markdown in it. A reader still sees it.
fn key(name: &str) -> String {
    let dashes = "-----";
    let lines = "a1B2".repeat(16);
    format!("{dashes}BEGIN {name}{dashes} {lines} {dashes}END {name}{dashes}")
}

#[test]
fn words_with_a_private_key_are_left_out() {
    for name in [
        "**PRIVATE KEY**",
        "PRIVATE&#32;KEY",
        "`PRIVATE` KEY",
        "PRIVATE KEY",
    ] {
        let mut one = finding(rejected(Reply::No), None);
        one.words = words(&format!("It logs {}", key(name)));
        let mut answer = answer(vec![one]);
        answer.checked = vec![words(&key(name)), words("The form")];

        let told = said(&answer);

        assert!(!told.contains("a1B2a1B2"), "{told}");
        assert!(told.contains("* `The form`"), "{told}");
        assert!(told.contains("It is a test number"), "{told}");
    }
}
