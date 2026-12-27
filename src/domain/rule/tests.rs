use std::slice;

use serde_json::{Value, json};

use super::*;
use crate::domain::fixtures::{at, pr_id};

const RULE: &str = "Read the time only in the engine";
const WHY: &str = "Only a person sees which code belongs to the engine.";
const GUIDE: &str = "# Rules\n\n- Write the test first.\n- Never call `unwrap` in the engine,\n  \
                     since it ends everything.\n- Begin with a test.\n- Keep the README short.\n";

fn said(text: &str) -> Said {
    Said::of(text).expect("words")
}

fn source(pr: u32, id: &str) -> CommentSource {
    CommentSource {
        pr: pr_id(pr),
        id: CommentSourceId::Remark(RemarkId(id.into())),
    }
}

fn comment(pr: u32, id: &str, second: i64) -> RuleComment {
    RuleComment {
        from: source(pr, id),
        speaker: CommentSpeaker::Colleague,
        words: said("Don't read the clock here."),
        place: None,
        at: at(second),
        kept: at(second),
        is_rejected: false,
    }
}

/// Four comments in two pull requests.
fn comments() -> Vec<RuleComment> {
    vec![
        comment(1, "a", 1),
        comment(1, "b", 2),
        comment(1, "c", 3),
        comment(2, "d", 4),
    ]
}

fn guide() -> Vec<GuideFile> {
    let file = |name: &str, text: &str| GuideFile {
        name: name.into(),
        text: text.into(),
    };
    vec![file("CLAUDE.md", "@AGENTS.md\n"), file("AGENTS.md", GUIDE)]
}

fn rule(way: &str, words: &str, comments: &[u64]) -> Value {
    json!({ "way": way, "words": words, "why": WHY, "comments": comments })
}

fn removal(first: usize, last: usize, text: &str, same_as: Option<usize>) -> Value {
    json!({
        "file": "AGENTS.md",
        "first": first,
        "last": last,
        "text": text,
        "same_as": same_as,
        "why": "Line 3 says it.",
    })
}

fn answer(rules: &[Value], removals: &[Value]) -> Value {
    json!({ "rules": rules, "removals": removals })
}

/// What holds of an answer about these comments.
fn read_with(
    answer: &Value,
    comments: &[RuleComment],
    declined: &[RuleSuggestion],
) -> RuleSuggestions {
    let guide = guide();
    let asked = RuleQuestion::new(comments, &guide, declined);
    read_suggestions(answer, &asked).expect("the right form")
}

fn rules(rules: &[Value]) -> RuleSuggestions {
    read_with(&answer(rules, &[]), &comments(), &[])
}

fn removals(removals: &[Value]) -> RuleSuggestions {
    read_with(&answer(&[], removals), &comments(), &[])
}

fn sentence(words: &str, comments: &[(u32, &str)]) -> RuleSuggestion {
    let comments = comments.iter().map(|(pr, id)| source(*pr, id));
    RuleSuggestion::Rule(SuggestedRule {
        way: RuleWay::Sentence { why: said(WHY) },
        words: said(words),
        comments: comments.collect(),
    })
}

fn only(good: RuleSuggestion) -> RuleSuggestions {
    RuleSuggestions {
        good: vec![good],
        dropped: BTreeMap::new(),
    }
}

fn dropped(why: WhyRuleDropped) -> RuleSuggestions {
    RuleSuggestions {
        good: Vec::new(),
        dropped: BTreeMap::from([(why, 1)]),
    }
}

mod asking {
    use super::*;

    fn ids(asked: &RuleQuestion<'_>) -> Vec<(usize, CommentSource)> {
        let comments = asked.comments();
        comments.map(|(nth, it)| (nth, it.from.clone())).collect()
    }

    #[test]
    fn a_stranger_never_makes_a_rule() {
        let mut comments = comments();
        comments[1].speaker = CommentSpeaker::Stranger;
        comments[2].speaker = CommentSpeaker::Reviewer;
        let asked = RuleQuestion::new(&comments, &[], &[]);

        let expected = [
            (1, source(1, "a")),
            (2, source(1, "c")),
            (3, source(2, "d")),
        ];
        assert_eq!(ids(&asked), expected);
        assert_eq!(asked.left_out(), 0);
        assert_eq!(how_many_new(&comments, None), 3);
    }

    #[test]
    fn a_rejected_comment_makes_no_rule() {
        let mut comments = comments();
        comments[0].is_rejected = true;
        assert_eq!(RuleQuestion::new(&comments, &[], &[]).comments().count(), 3);
        assert_eq!(how_many_new(&comments, None), 3);
    }

    #[test]
    fn the_newest_comments_are_asked_about_and_the_others_counted() {
        let most = i64::try_from(MOST_COMMENTS).expect("small");
        let newest_first = (1..=most + 2).rev();
        let comments: Vec<RuleComment> = newest_first
            .map(|second| comment(1, &second.to_string(), second))
            .collect();
        let asked = RuleQuestion::new(&comments, &[], &[]);

        let ids = ids(&asked);
        assert_eq!(ids.len(), MOST_COMMENTS);
        assert_eq!(ids[0], (1, source(1, "3")), "the oldest one of them first");
        assert_eq!(asked.left_out(), 2);
    }

    #[test]
    fn the_same_comment_is_only_asked_about_once() {
        let mut comments = comments();
        comments.push(comment(2, "d", 9));
        assert_eq!(RuleQuestion::new(&comments, &[], &[]).comments().count(), 4);
        assert_eq!(how_many_new(&comments, None), 4);
    }

    #[test]
    fn a_comment_is_new_from_when_it_was_kept() {
        let mut comments = comments();
        comments[0].kept = at(9);
        assert_eq!(how_many_new(&comments, Some(at(4))), 1);
        assert_eq!(how_many_new(&comments, Some(at(9))), 0);
        assert_eq!(how_many_new(&comments, None), 4);
    }

    #[test]
    fn nobody_pays_for_a_question_that_can_have_no_answer() {
        let all = comments();
        let has_enough =
            |comments: &[RuleComment]| RuleQuestion::new(comments, &[], &[]).has_enough();
        assert!(has_enough(&all[1..]));
        assert!(!has_enough(&all[2..]), "two comments");
        assert!(!has_enough(&all[..3]), "one pull request");
    }
}

mod rules_from_comments {
    use super::*;

    #[test]
    fn a_rule_keeps_the_comments_that_it_comes_from() {
        let found = rules(&[rule("sentence", RULE, &[4, 1, 2])]);
        let expected = sentence(RULE, &[(1, "a"), (1, "b"), (2, "d")]);
        assert_eq!(found, only(expected));
    }

    #[test]
    fn a_linter_and_a_test_need_no_reason() {
        for (name, way) in [("linter", RuleWay::Linter), ("test", RuleWay::Test)] {
            let mut raw = rule(name, RULE, &[1, 2, 4]);
            raw["why"] = Value::Null;
            let found = rules(&[raw]);
            let [RuleSuggestion::Rule(rule)] = &found.good[..] else {
                panic!("one rule for {name}, but got {found:?}");
            };
            assert_eq!(rule.way, way);
        }
    }

    #[test]
    fn a_sentence_has_to_say_why_no_check_can_do_it() {
        for why in [Value::Null, json!(" - ")] {
            let mut raw = rule("sentence", RULE, &[1, 2, 4]);
            raw["why"] = why;
            assert_eq!(rules(&[raw]), dropped(WhyRuleDropped::Unclear));
        }
    }

    #[test]
    fn a_rule_with_a_made_up_comment_is_dropped() {
        for made_up in [0, 5, u64::MAX] {
            let found = rules(&[rule("linter", RULE, &[1, 2, 4, made_up])]);
            assert_eq!(found, dropped(WhyRuleDropped::MadeUp), "{made_up}");
        }
    }

    #[test]
    fn three_comments_of_one_pull_request_are_no_pattern() {
        let found = rules(&[rule("linter", RULE, &[1, 2, 3])]);
        assert_eq!(found, dropped(WhyRuleDropped::TooFew));
    }

    #[test]
    fn a_comment_that_is_named_twice_counts_once() {
        let found = rules(&[rule("linter", RULE, &[1, 4, 4])]);
        assert_eq!(found, dropped(WhyRuleDropped::TooFew));
    }

    #[test]
    fn a_rule_that_is_too_long_or_says_nothing_is_dropped_and_not_cut() {
        let long = |length| "a".repeat(length);
        let is_good = |way: &str, words: &str| {
            let found = rules(&[rule(way, words, &[1, 2, 4])]);
            if found.good.is_empty() {
                assert_eq!(found, dropped(WhyRuleDropped::Unclear));
            }
            !found.good.is_empty()
        };
        assert!(is_good("sentence", &long(LONGEST_SENTENCE)));
        assert!(!is_good("sentence", &long(LONGEST_SENTENCE + 1)));
        assert!(is_good("test", &long(LONGEST_WORDS)));
        assert!(!is_good("test", &long(LONGEST_WORDS + 1)));
        assert!(!is_good("linter", " ... "));
    }

    #[test]
    fn a_rule_is_one_line_that_can_not_control_a_terminal() {
        let found = rules(&[rule(
            "linter",
            "Use\n\u{1b}[31mno\u{202e} clock",
            &[1, 2, 4],
        )]);
        let [RuleSuggestion::Rule(rule)] = &found.good[..] else {
            panic!("one rule, but got {found:?}");
        };
        let words = rule.words.as_str();
        assert!(!words.contains(['\n', '\u{1b}', '\u{202e}']), "{words:?}");
    }

    #[test]
    fn a_sentence_that_the_guide_has_is_dropped() {
        let wrapped = "Never call unwrap in the engine, since it ends everything";
        for words in ["Write the test first", "Keep README short.", wrapped] {
            let found = rules(&[rule("sentence", words, &[1, 2, 4])]);
            assert_eq!(found, dropped(WhyRuleDropped::InGuide), "{words}");
        }
        // An empty line ends a passage.
        let guide = [GuideFile {
            name: "AGENTS.md".into(),
            text: "Keep it short.\n\nWrite the test first.".into(),
        }];
        let comments = comments();
        let asked = RuleQuestion::new(&comments, &guide, &[]);
        let raw = answer(&[rule("sentence", "Write the test first", &[1, 2, 4])], &[]);
        let found = read_suggestions(&raw, &asked).expect("the right form");
        assert_eq!(found, dropped(WhyRuleDropped::InGuide));
        // A linter that watches over a rule of the guide is what we want.
        let found = rules(&[rule("linter", "Keep the README short", &[1, 2, 4])]);
        assert_eq!(found.good.len(), 1);
    }

    #[test]
    fn the_same_rule_twice_is_one() {
        let same = rule("linter", "Only read the time in the engine", &[1, 2, 3, 4]);
        let other = rule("test", "Every key has a line in the docs", &[1, 2, 4]);
        let found = rules(&[rule("sentence", RULE, &[1, 2, 4]), same, other]);
        assert_eq!(found.good.len(), 2);
        assert_eq!(found.dropped, BTreeMap::from([(WhyRuleDropped::Twice, 1)]));
    }

    #[test]
    fn too_many_rules_are_only_counted() {
        let names = [
            "clock", "keys", "colors", "names", "paths", "errors", "locks",
        ];
        let all = names.map(|name| rule("linter", &format!("{name} {name}{name}"), &[1, 2, 4]));
        let found = rules(&all);
        assert_eq!(found.good.len(), MOST_SUGGESTIONS);
        assert_eq!(
            found.dropped,
            BTreeMap::from([(WhyRuleDropped::TooMany, 2)])
        );
    }
}

mod declined {
    use super::*;

    fn again(words: &str, numbers: &[u64], declined: RuleSuggestion) -> RuleSuggestions {
        let answer = answer(&[rule("linter", words, numbers)], &[]);
        let mut comments = comments();
        comments.extend([comment(3, "e", 5), comment(3, "f", 6), comment(4, "g", 7)]);
        read_with(&answer, &comments, &[declined])
    }

    #[test]
    fn a_declined_rule_does_not_come_back_in_other_words() {
        let declined = sentence(RULE, &[(8, "x"), (8, "y"), (9, "z")]);
        let found = again("Only the engine reads the time", &[1, 2, 4], declined);
        assert_eq!(found, dropped(WhyRuleDropped::Declined));
    }

    #[test]
    fn a_declined_rule_does_not_come_back_from_the_same_comments() {
        let old = || sentence(RULE, &[(1, "a"), (1, "b"), (2, "d")]);
        let words = "Pass a timestamp to each function";
        let found = again(words, &[1, 2, 4, 5], old());
        assert_eq!(found, dropped(WhyRuleDropped::Declined));

        let found = again(words, &[1, 2, 5, 6], old());
        assert_eq!(found.good.len(), 1, "half of the comments are new");
    }

    #[test]
    fn declined_lines_stay_in_the_guide() {
        let raw = || answer(&[], &[removal(6, 6, "- Begin with a test.", Some(3))]);
        let mut found = read_with(&raw(), &comments(), &[]).good;
        let Some(RuleSuggestion::Removal(mut old)) = found.pop() else {
            panic!("a removal");
        };
        // The lines have moved since, also to the side.
        old.first = 40;
        old.lines[0].insert_str(0, "  ");
        let found = read_with(&raw(), &comments(), &[RuleSuggestion::Removal(old.clone())]);
        assert_eq!(found, dropped(WhyRuleDropped::Declined));

        old.file = "CLAUDE.md".into();
        let found = read_with(&raw(), &comments(), &[RuleSuggestion::Removal(old)]);
        assert_eq!(found.good.len(), 1);
    }
}

mod removing {
    use super::*;

    const LONG: &str = "Never call `unwrap` in the engine, since it ends everything.";

    #[test]
    fn lines_of_the_guide_can_go() {
        let found = removals(&[removal(4, 5, &format!("- {LONG}"), None)]);
        let lines = GUIDE.lines().skip(3).take(2).map(String::from);
        let expected = GuideRemoval {
            file: "AGENTS.md".into(),
            first: 4,
            lines: lines.collect(),
            same_as: None,
            why: said("Line 3 says it."),
        };
        assert_eq!(found, only(RuleSuggestion::Removal(expected)));
    }

    #[test]
    fn the_line_that_says_the_same_is_shown() {
        let found = removals(&[removal(6, 6, "- Begin with a test.", Some(3))]);
        let [RuleSuggestion::Removal(removal)] = &found.good[..] else {
            panic!("a removal, but got {found:?}");
        };
        let same = (3, String::from("- Write the test first."));
        assert_eq!(removal.same_as, Some(same));
    }

    #[test]
    fn a_line_that_is_not_in_the_guide_is_not_removed() {
        let text = "- Begin with a test.";
        let mut other_file = removal(6, 6, text, None);
        other_file["file"] = json!("CONTRIBUTING.md");
        let wrong = [
            other_file,
            removal(3, 3, text, None),
            removal(6, 6, "- Begin with tests.", None),
            removal(6, 7, text, None),
            removal(7, 6, text, None),
            removal(0, 0, text, None),
            removal(7, 8, "- Keep the README short.", None),
            removal(2, 2, "", None),
            removal(6, 6, text, Some(2)),
            removal(6, 6, text, Some(8)),
            removal(6, 6, text, Some(0)),
        ];
        for raw in wrong {
            let found = removals(slice::from_ref(&raw));
            assert_eq!(found, dropped(WhyRuleDropped::MadeUp), "{raw}");
        }
    }

    #[test]
    fn a_line_is_no_reason_to_remove_itself() {
        let found = removals(&[removal(6, 6, "- Begin with a test.", Some(6))]);
        assert_eq!(found, dropped(WhyRuleDropped::Twice));
    }

    #[test]
    fn two_lines_that_say_the_same_never_both_go() {
        let first = || removal(3, 3, "- Write the test first.", Some(6));
        let second = || removal(6, 6, "- Begin with a test.", Some(3));
        let outdated = removal(6, 6, "- Begin with a test.", None);
        for both in [
            [first(), second()],
            [second(), first()],
            [first(), outdated],
        ] {
            let found = removals(&both);
            assert_eq!(found.good.len(), 1);
            assert_eq!(found.dropped, BTreeMap::from([(WhyRuleDropped::Twice, 1)]));
        }
    }

    #[test]
    fn no_line_goes_twice() {
        let part = removal(5, 5, "since it ends everything.", None);
        let found = removals(&[removal(4, 5, &format!("- {LONG}"), None), part]);
        assert_eq!(found.good.len(), 1);
        assert_eq!(found.dropped, BTreeMap::from([(WhyRuleDropped::Twice, 1)]));
    }

    /// Whatever the AI says why each of them can go.
    #[test]
    fn a_line_does_not_go_because_of_one_that_goes_already() {
        let second = removal(6, 6, "- Begin with a test.", None);
        let first = removal(3, 3, "- Write the test first.", Some(6));
        let found = removals(&[second, first]);
        assert_eq!(found.good.len(), 1);
        assert_eq!(found.dropped, BTreeMap::from([(WhyRuleDropped::Twice, 1)]));
    }

    #[test]
    fn the_same_line_of_two_files_can_go() {
        let mut other = removal(1, 1, "@AGENTS.md", None);
        other["file"] = json!("CLAUDE.md");
        let guide = guide();
        let title = guide[1].text.lines().next().expect("a line");
        let found = removals(&[removal(1, 1, title, None), other]);
        assert_eq!(found.good.len(), 2, "{found:?}");
    }

    #[test]
    fn too_many_removals_are_only_counted() {
        let names = ["One", "Two", "Three", "Four", "Five", "Six", "Seven"];
        let guide = [GuideFile {
            name: "AGENTS.md".into(),
            text: names.join("\n"),
        }];
        let all = (1..).zip(names);
        let all: Vec<Value> = all
            .map(|(nth, name)| removal(nth, nth, name, None))
            .collect();
        let comments = comments();
        let asked = RuleQuestion::new(&comments, &guide, &[]);
        let found = read_suggestions(&answer(&[], &all), &asked).expect("the right form");
        assert_eq!(found.good.len(), MOST_SUGGESTIONS);
        assert_eq!(
            found.dropped,
            BTreeMap::from([(WhyRuleDropped::TooMany, 2)])
        );
    }

    #[test]
    fn it_needs_a_reason() {
        let mut raw = removal(6, 6, "- Begin with a test.", None);
        raw["why"] = json!("?");
        assert_eq!(removals(&[raw]), dropped(WhyRuleDropped::Unclear));
    }

    #[test]
    fn rules_and_removals_do_not_take_each_others_room() {
        let names = ["clock", "keys", "colors", "names", "paths"];
        let all = names.map(|name| rule("linter", &format!("{name} {name}{name}"), &[1, 2, 4]));
        let answer = answer(&all, &[removal(6, 6, "- Begin with a test.", None)]);
        let found = read_with(&answer, &comments(), &[]);
        assert_eq!(found.good.len(), MOST_SUGGESTIONS + 1);
        assert_eq!(found.dropped, BTreeMap::new());
    }
}

mod forms {
    use super::*;

    #[test]
    fn an_answer_in_another_form_is_none() {
        let comments = comments();
        let asked = RuleQuestion::new(&comments, &[], &[]);
        let wrong = [
            json!(null),
            json!([]),
            json!({ "rules": [] }),
            json!({ "rules": [], "removals": {} }),
            json!({ "rules": [], "removals": [], "more": 1 }),
            json!([[], []]),
            answer(&[json!(["linter", RULE, null, [1, 2, 4]])], &[]),
            answer(&[Value::Null], &[]),
            answer(&[rule("wish", RULE, &[1, 2, 4])], &[]),
        ];
        for raw in wrong {
            assert_eq!(
                read_suggestions(&raw, &asked),
                Err(NoRuleSuggestions),
                "{raw}"
            );
        }
    }

    #[test]
    fn nothing_to_suggest_is_an_answer() {
        assert_eq!(rules(&[]), RuleSuggestions::default());
    }

    #[test]
    fn the_form_asks_for_every_part() {
        let shape = shape();
        for (list, part) in [
            ("rules", rule("test", RULE, &[1])),
            ("removals", removal(1, 1, "a", None)),
        ] {
            let items = &shape["properties"][list]["items"];
            let asked: BTreeSet<&String> = items["properties"]
                .as_object()
                .expect("parts")
                .keys()
                .collect();
            let given: BTreeSet<&String> = part.as_object().expect("parts").keys().collect();
            assert_eq!(asked, given, "{list}");
            assert_eq!(
                items["required"].as_array().map(Vec::len),
                Some(given.len())
            );
        }
    }

    #[test]
    fn suggestions_can_be_saved() {
        let raw = answer(
            &[rule("sentence", RULE, &[1, 2, 4]), rule("test", RULE, &[1])],
            &[removal(6, 6, "- Begin with a test.", Some(3))],
        );
        let found = read_with(&raw, &comments(), &[]);
        let json = serde_json::to_string(&(&found, comments())).expect("JSON");
        let back: (RuleSuggestions, Vec<RuleComment>) =
            serde_json::from_str(&json).expect("the same");
        assert_eq!(back, (found, comments()));
    }

    #[test]
    fn debug_shows_no_text() {
        let raw = answer(
            &[rule("sentence", RULE, &[1, 2, 4])],
            &[removal(6, 6, "- Begin with a test.", Some(3))],
        );
        let found = read_with(&raw, &comments(), &[]);
        let shown = format!("{found:?} {:?} {:?}", comments(), guide());
        for text in ["engine", "clock", "test."] {
            assert!(!shown.contains(text), "{shown}");
        }
    }
}
