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
        "same_as": same_as.unwrap_or(0),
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

/// What holds of an answer about a repo with this guide.
fn read_beside(text: &str, rules: &[Value], removals: &[Value]) -> RuleSuggestions {
    let guide = [GuideFile {
        name: "AGENTS.md".into(),
        text: text.into(),
    }];
    let comments = comments();
    let asked = RuleQuestion::new(&comments, &guide, &[]);
    read_suggestions(&answer(rules, removals), &asked).expect("the right form")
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

    /// Who may steer agents is decided by the stricter one of two copies.
    #[test]
    fn a_comment_does_not_count_through_a_copy() {
        for is_last in [true, false] {
            let mut stranger = comment(2, "d", 4);
            stranger.speaker = CommentSpeaker::Stranger;
            let mut rejected = comment(2, "d", 9);
            rejected.is_rejected = true;
            for copy in [stranger, rejected] {
                let mut comments = comments();
                comments.insert(if is_last { 4 } else { 0 }, copy);
                let asked = RuleQuestion::new(&comments, &[], &[]);
                assert_eq!(asked.comments().count(), 3);
                assert_eq!(how_many_new(&comments, None), 3);
            }
        }
    }

    #[test]
    fn a_repo_is_the_same_in_capitals() {
        let in_capitals = |mut comment: RuleComment| {
            comment.from.pr.repo = comment.from.pr.repo.to_uppercase();
            comment
        };
        let mut all = comments();
        all.truncate(3);
        all.push(in_capitals(comment(1, "d", 4)));
        assert!(!RuleQuestion::new(&all, &[], &[]).has_enough());

        all.push(in_capitals(comment(1, "a", 1)));
        assert_eq!(RuleQuestion::new(&all, &[], &[]).comments().count(), 4);
    }

    #[test]
    fn a_comment_that_is_too_old_to_be_asked_about_is_not_new() {
        let most = i64::try_from(MOST_COMMENTS).expect("small");
        let comments: Vec<RuleComment> = (1..=most + 2)
            .map(|second| {
                let mut comment = comment(1, &second.to_string(), second);
                // The oldest ones were read last.
                comment.kept = at(1_000 - second);
                comment
            })
            .collect();
        assert_eq!(how_many_new(&comments, None), MOST_COMMENTS);
        assert_eq!(how_many_new(&comments, Some(at(997))), 0);
        assert_eq!(how_many_new(&comments, Some(at(996))), 1);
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
            raw["why"] = json!("");
            let found = rules(&[raw]);
            let [RuleSuggestion::Rule(rule)] = &found.good[..] else {
                panic!("one rule for {name}, but got {found:?}");
            };
            assert_eq!(rule.way, way);
        }
    }

    #[test]
    fn a_sentence_has_to_say_why_no_check_can_do_it() {
        for why in ["", " - "] {
            let mut raw = rule("sentence", RULE, &[1, 2, 4]);
            raw["why"] = json!(why);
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
    fn an_odd_number_only_drops_its_own_rule() {
        for odd in [json!(-1), json!(1.5), json!(1e300), json!(-0.5)] {
            let mut raw = rule("linter", RULE, &[1, 2, 4]);
            raw["comments"][0] = odd.clone();
            let good = rule("test", "Every key has a line in the docs", &[1, 2, 4]);
            let found = rules(&[raw, good]);
            assert_eq!(found.good.len(), 1, "{odd}");
            let dropped = BTreeMap::from([(WhyRuleDropped::MadeUp, 1)]);
            assert_eq!(found.dropped, dropped, "{odd}");
        }
    }

    #[test]
    fn a_number_can_be_written_with_a_point() {
        let mut raw = rule("linter", RULE, &[]);
        raw["comments"] = json!([1.0, 2.0, 4.0]);
        assert_eq!(rules(&[raw]).good.len(), 1);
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
        assert!(is_good("test", &long(LONGEST_TASK)));
        assert!(!is_good("test", &long(LONGEST_TASK + 1)));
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
    fn a_sentence_is_known_in_every_kind_of_entry() {
        let first = "Write the test first";
        for guide in [
            "1. Write the test first.",
            "1. Write the test first.\n2. Keep it short.",
            "1. Keep it short.\n12. Write the test first.",
            "Rules:\n1) Write the test first.",
            "# Rules\nWrite the test first.",
            "# Rules\nKeep it short.\n## Tests ##\n  * Write the\ntest first.",
        ] {
            let found = read_beside(guide, &[rule("sentence", first, &[1, 2, 4])], &[]);
            assert_eq!(found, dropped(WhyRuleDropped::InGuide), "{guide}");
        }
        for guide in [
            "We do it so since\n2024. Write the test first.",
            "We did it until\n1999. Write the test first.",
            "#1 Write the test first.",
            "3. Write the test first 3 times.",
        ] {
            let found = read_beside(guide, &[rule("sentence", first, &[1, 2, 4])], &[]);
            assert_eq!(found.good.len(), 1, "{guide}");
        }
    }

    #[test]
    fn the_opposite_of_a_line_in_the_guide_is_shown() {
        for (line, words) in [
            ("- Use tabs, not spaces.", "Use spaces, not tabs"),
            ("- Prefer enums over flags.", "Prefer flags over enums"),
            (
                "- Call the store before the engine.",
                "Call the engine before the store",
            ),
        ] {
            let found = read_beside(line, &[rule("sentence", words, &[1, 2, 4])], &[]);
            assert_eq!(found.good.len(), 1, "{line} / {words}");
        }
    }

    #[test]
    fn long_rules_are_compared_to_their_end() {
        let long = |end: &str| format!("{} {end}", "names ".repeat(40).trim());
        let both = [long("alpha"), long("beta")].map(|words| rule("linter", &words, &[1, 2, 4]));
        assert_eq!(rules(&both).good.len(), 2);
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
    fn a_declined_rule_hides_no_other_one() {
        for (old, new) in [
            (
                "Never call println in the engine",
                "Never call unwrap in the engine",
            ),
            (
                "Write a test for every new function",
                "Write a comment for every new function",
            ),
            ("Never log a token", "Never log a password in an error"),
            (
                "Every action works with a key",
                "Every action works with the mouse",
            ),
            (
                "Keep functions under 50 lines",
                "Keep files under 500 lines",
            ),
            (
                "Do not add new dependencies without asking",
                "Do not change migrations without asking",
            ),
            ("Don't use unwrap in tests", "Use unwrap in tests"),
        ] {
            let declined = sentence(old, &[(8, "x"), (8, "y"), (9, "z")]);
            assert_eq!(again(new, &[1, 2, 4], declined).good.len(), 1, "{new}");
            // One comment that both have, and it is the same thing in other words.
            let declined = sentence(old, &[(1, "a"), (8, "y"), (9, "z")]);
            let found = again(new, &[1, 2, 4], declined);
            assert_eq!(found, dropped(WhyRuleDropped::Declined), "{new}");
        }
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
        old.entry.first = 40;
        old.entry.lines[0].insert_str(0, "  ");
        old.entry.lines.push(String::new());
        let found = read_with(&raw(), &comments(), &[RuleSuggestion::Removal(old.clone())]);
        assert_eq!(found, dropped(WhyRuleDropped::Declined));

        // With something new below it.
        let more = "- Begin with a test.\n  - Always.";
        let guide = [GuideFile {
            name: "AGENTS.md".into(),
            text: more.into(),
        }];
        let comments = comments();
        let declined = [RuleSuggestion::Removal(old.clone())];
        let asked = RuleQuestion::new(&comments, &guide, &declined);
        let whole = answer(&[], &[removal(1, 2, more, None)]);
        let found = read_suggestions(&whole, &asked).expect("the right form");
        assert_eq!(found, dropped(WhyRuleDropped::Declined));

        old.file = "CLAUDE.md".into();
        let found = read_with(&raw(), &comments, &[RuleSuggestion::Removal(old)]);
        assert_eq!(found.good.len(), 1);
    }
}

mod removing {
    use super::*;

    const NESTED: &str = "# Rules\n\n- Never push to main,\n  except for the docs.\n- In tests:\n  \
                          - Use unwrap.\n\n    Not in the engine.\n- Short.\n\nSee also:\n- The docs.\n";

    fn part(first: usize, last: usize) -> Value {
        let lines = NESTED.lines().skip(first - 1).take(last + 1 - first);
        removal(first, last, &lines.collect::<Vec<_>>().join("\n"), None)
    }

    #[test]
    fn an_entry_goes_as_a_whole_or_not_at_all() {
        for (first, last) in [(3, 4), (5, 8), (6, 8), (9, 9), (12, 12)] {
            let found = read_beside(NESTED, &[], &[part(first, last)]);
            assert_eq!(found.good.len(), 1, "{first} to {last}");
        }
        for (first, last) in [
            (1, 1), // A heading
            (3, 3), // Half an entry
            (4, 4),
            (5, 5), // Without what belongs to it
            (6, 6),
            (8, 8), // The second half of an entry
            (8, 9),
            (3, 8), // Two entries
            (1, 12),
            (11, 11), // What comes next belongs to it
        ] {
            let found = read_beside(NESTED, &[], &[part(first, last)]);
            let expected = dropped(WhyRuleDropped::NoWholeEntry);
            assert_eq!(found, expected, "{first} to {last}");
        }
    }

    #[test]
    fn what_leads_a_list_stays() {
        for lead in ["**Never:**", "**Don't**", "Don't", "Never:"] {
            for mark in ["-", "1."] {
                let guide =
                    format!("Always\n- Test first.\n\n{lead}\n\n{mark} Push to main.\n\nShort.");
                let remove = |line: usize, text: &str| {
                    read_beside(&guide, &[], &[removal(line, line, text, None)])
                };
                let found = remove(4, lead);
                assert_eq!(found, dropped(WhyRuleDropped::NoWholeEntry), "{guide}");
                let last = format!("{mark} Push to main.");
                assert_eq!(remove(6, &last).good.len(), 1, "{guide}");
                assert_eq!(remove(8, "Short.").good.len(), 1, "{guide}");
            }
        }
        let guide = "Run this:\n\n```\nls\n```";
        let found = read_beside(guide, &[], &[removal(1, 1, "Run this:", None)]);
        assert_eq!(found, dropped(WhyRuleDropped::NoWholeEntry));
        // What is above another paragraph or a heading leads nothing.
        for guide in ["One.\n\nTwo.", "One.\n\n# Two"] {
            let found = read_beside(guide, &[], &[removal(1, 1, "One.", None)]);
            assert_eq!(found.good.len(), 1, "{guide}");
        }
    }

    #[test]
    fn what_other_lines_need_stays() {
        for (guide, last) in [
            ("Rules\n=====\nTest first.", 3),
            ("Rules\n---\nTest first.", 3),
            ("---\nname: rules\n---\n\nShort.", 3),
            ("<!-- Not yet:\n\nPush to main. -->", 1),
            ("<!-- Not yet:\n\nPush to main. -->", 3),
        ] {
            let first = if last == 3 && guide.starts_with("<!--") {
                3
            } else {
                1
            };
            let lines: Vec<&str> = guide
                .lines()
                .skip(first - 1)
                .take(last + 1 - first)
                .collect();
            let raw = removal(first, last, &lines.join("\n"), None);
            let found = read_beside(guide, &[], &[raw]);
            assert_eq!(found, dropped(WhyRuleDropped::NoWholeEntry), "{guide}");
        }
        let whole = "<!-- Old. -->";
        let found = read_beside(whole, &[], &[removal(1, 1, whole, None)]);
        assert_eq!(found.good.len(), 1);
    }

    #[test]
    fn a_block_of_code_is_no_list() {
        let guide = "Run this:\n```\n# all\n\n- one\n```\nand wait.\n\n~~~\na\n\nb\n~~~\n";
        let lines: Vec<&str> = guide.lines().collect();
        let remove = |first: usize, last: usize| {
            let text = lines[first - 1..last].join("\n");
            read_beside(guide, &[], &[removal(first, last, &text, None)])
        };
        for (first, last) in [(1, 7), (9, 13)] {
            assert_eq!(remove(first, last).good.len(), 1, "{first} to {last}");
        }
        for (first, last) in [(3, 3), (5, 5), (5, 6), (10, 10), (12, 13)] {
            let expected = dropped(WhyRuleDropped::NoWholeEntry);
            assert_eq!(remove(first, last), expected, "{first} to {last}");
        }
    }

    #[test]
    fn a_line_that_only_looks_like_code_hides_no_entry() {
        for line in ["~/bin is ours.", "```x``` is code.", "`x` is code."] {
            let guide = format!("{line}\n- Short.");
            let found = read_beside(&guide, &[], &[removal(2, 2, "- Short.", None)]);
            assert_eq!(found.good.len(), 1, "{line}");
        }
    }

    #[test]
    fn a_line_without_words_is_no_reason() {
        let raw = removal(1, 1, "- Short.", Some(3));
        let found = read_beside("- Short.\n\n***\n", &[], &[raw]);
        assert_eq!(found, dropped(WhyRuleDropped::MadeUp));
    }

    #[test]
    fn an_entry_and_a_part_of_it_never_both_go() {
        let guide = "- One.\n  - Two.\n";
        let whole = || removal(1, 2, "- One. - Two.", None);
        let inner = || removal(2, 2, "- Two.", None);
        for both in [[whole(), inner()], [inner(), whole()]] {
            let found = read_beside(guide, &[], &both);
            assert_eq!(found.good.len(), 1);
            let dropped = BTreeMap::from([(WhyRuleDropped::Twice, 1)]);
            assert_eq!(found.dropped, dropped);
        }
    }

    #[test]
    fn empty_lines_around_an_entry_are_left_out() {
        let text = "- One.\n\n- Two.\n\n- Three.\n";
        let found = read_beside(text, &[], &[removal(2, 4, "- Two.", None)]);
        let [RuleSuggestion::Removal(removal)] = &found.good[..] else {
            panic!("a removal, but got {found:?}");
        };
        let entry = GuideEntry {
            first: 3,
            lines: vec!["- Two.".into()],
        };
        assert_eq!(removal.entry, entry);
    }

    #[test]
    fn a_very_long_entry_does_not_go() {
        let long = |length| format!("- {}", "a".repeat(length - 2));
        for (length, is_good) in [(LONGEST_ENTRY, true), (LONGEST_ENTRY + 1, false)] {
            let text = long(length);
            let found = read_beside(&text, &[], &[removal(1, 1, &text, None)]);
            assert_eq!(found.good.len() == 1, is_good, "{length}");
        }
    }

    #[test]
    fn what_is_the_reason_stays_as_a_whole() {
        // Line 4 belongs to the entry that says the same, and the entry at line 6 is a part of it.
        for (same_as, first, last) in [(4, 3, 4), (3, 3, 4), (5, 6, 8)] {
            let mut short = part(9, 9);
            short["same_as"] = json!(same_as);
            let found = read_beside(NESTED, &[], &[short, part(first, last)]);
            assert_eq!(found.good.len(), 1);
            let dropped = BTreeMap::from([(WhyRuleDropped::Twice, 1)]);
            assert_eq!(found.dropped, dropped, "{same_as}");
        }
    }

    #[test]
    fn two_equal_entries_never_both_go() {
        let guide = "- Test first.\n- Short.\n1. test first\n";
        let both = [
            removal(1, 1, "- Test first.", None),
            removal(3, 3, "1. test first", None),
        ];
        let found = read_beside(guide, &[], &both);
        assert_eq!(found.good.len(), 1);
        let dropped = BTreeMap::from([(WhyRuleDropped::Twice, 1)]);
        assert_eq!(found.dropped, dropped);
    }

    #[test]
    fn an_odd_number_only_drops_its_own_removal() {
        let good = || removal(6, 6, "- Begin with a test.", None);
        for name in ["first", "last", "same_as"] {
            for odd in [json!(-1), json!(6.5)] {
                let mut raw = good();
                raw[name] = odd;
                let short = removal(7, 7, "- Keep the README short.", None);
                let found = removals(&[raw, short]);
                assert_eq!(found.good.len(), 1, "{name}");
                let dropped = BTreeMap::from([(WhyRuleDropped::MadeUp, 1)]);
                assert_eq!(found.dropped, dropped, "{name}");
            }
        }
    }

    const LONG: &str = "Never call `unwrap` in the engine, since it ends everything.";

    #[test]
    fn lines_of_the_guide_can_go() {
        let found = removals(&[removal(4, 5, &format!("- {LONG}"), None)]);
        let lines = GUIDE.lines().skip(3).take(2).map(String::from);
        let expected = GuideRemoval {
            file: "AGENTS.md".into(),
            entry: GuideEntry {
                first: 4,
                lines: lines.collect(),
            },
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
        let same = GuideEntry {
            first: 3,
            lines: vec!["- Write the test first.".into()],
        };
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
            removal(6, 6, text, Some(1)),
            removal(6, 6, text, Some(2)),
            removal(6, 6, text, Some(8)),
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
        let entry = || removal(4, 5, &format!("- {LONG}"), None);
        let found = removals(&[entry(), entry()]);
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
        let guide = ["AGENTS.md", "CLAUDE.md"].map(|name| GuideFile {
            name: name.into(),
            text: "- Short.".into(),
        });
        let mut other = removal(1, 1, "- Short.", None);
        other["file"] = json!("CLAUDE.md");
        let comments = comments();
        let asked = RuleQuestion::new(&comments, &guide, &[]);
        let raw = answer(&[], &[removal(1, 1, "- Short.", None), other]);
        let found = read_suggestions(&raw, &asked).expect("the right form");
        assert_eq!(found.good.len(), 2, "{found:?}");
    }

    #[test]
    fn too_many_removals_are_only_counted() {
        let names = ["One", "Two", "Three", "Four", "Five", "Six", "Seven"];
        let guide = [GuideFile {
            name: "AGENTS.md".into(),
            text: names.join("\n\n"),
        }];
        let all = (1..).zip(names);
        let all: Vec<Value> = all
            .map(|(nth, name)| removal(2 * nth - 1, 2 * nth - 1, name, None))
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
            answer(&[json!(["linter", RULE, "", [1, 2, 4]])], &[]),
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

#[test]
fn what_was_declined_meanwhile_is_dropped_from_the_answer() {
    let known = sentence(
        "Read the time only in the engine",
        &[(1, "a"), (2, "b"), (3, "c")],
    );
    let new = sentence(
        "Name the unit of each number",
        &[(4, "d"), (5, "e"), (6, "f")],
    );
    let entry = |first: usize, text: &str| {
        RuleSuggestion::Removal(GuideRemoval {
            file: "AGENTS.md".into(),
            entry: GuideEntry {
                first,
                lines: vec![text.into()],
            },
            same_as: None,
            why: said(WHY),
        })
    };
    let mut answer = RuleSuggestions {
        good: vec![
            known,
            entry(3, "- Be nice"),
            new.clone(),
            entry(9, "- Be fast"),
        ],
        dropped: [(WhyRuleDropped::Declined, 1), (WhyRuleDropped::Twice, 1)].into(),
    };

    let again = sentence(
        "Nobody else reads the clock",
        &[(1, "a"), (2, "b"), (3, "c")],
    );
    answer.drop_declined(&[again, entry(5, "- Be nice")]);

    assert_eq!(answer.good, [new, entry(9, "- Be fast")]);
    let dropped = [(WhyRuleDropped::Declined, 3), (WhyRuleDropped::Twice, 1)];
    assert_eq!(answer.dropped, dropped.into());
    let before = answer.clone();
    answer.drop_declined(&[]);
    assert_eq!(answer, before);
}
