use super::*;
use crate::domain::Likeness;
use crate::domain::fixtures::{at, key};

const WHAT: &str = "The refund rounds to whole francs";
const WHY: &str = "Customers get too little back.";
const REFUND: &str = "src/refund.rs";

fn one(file: Value, line: Value, what: &str) -> Value {
    let parts = [
        ("file", file),
        ("line", line),
        ("what", what.into()),
        ("why", WHY.into()),
    ];
    parts.into_iter().collect()
}

fn origin(step: u128, second: i64) -> Origin {
    Origin {
        site: Some("example.atlassian.net".into()),
        repo: "shop/pay".into(),
        story: key("PAY-7"),
        step: Uuid::from_u128(step),
        at: at(second),
    }
}

fn read(noticed: &Value) -> Claims {
    Claims::read(noticed, str::to_owned)
}

fn there(_: &str) -> InCommit {
    InCommit::Yes { lines: Some(40) }
}

fn said(text: &str) -> Said {
    Said::of(text).expect("words")
}

fn place(path: &str, line: Option<u32>) -> FilePlace {
    FilePlace {
        path: path.into(),
        line,
    }
}

/// The file of the only one, if the commit says this about it.
fn file_of(file: Value, line: Value, in_commit: InCommit) -> NoticedFile {
    let claims = read(&json!([one(file, line, WHAT)]));
    let kept = claims.keep(&origin(1, 1), |_| in_commit);
    assert_eq!(kept.len(), 1);
    kept[0].file.clone()
}

mod reading {
    use super::*;

    #[test]
    fn what_an_agent_noticed_is_kept_with_its_file_and_reason() {
        let claims = read(&json!([one(json!(REFUND), json!(12), WHAT)]));
        assert_eq!(claims.left_out, Some(0));
        assert_eq!(claims.paths(), [REFUND]);

        let expected = Noticed {
            from: origin(1, 1),
            nth: 0,
            file: NoticedFile::There(place(REFUND, Some(12))),
            what: said(WHAT),
            why: Some(said(WHY)),
        };
        assert_eq!(claims.keep(&origin(1, 1), there), [expected]);
    }

    #[test]
    fn only_an_empty_list_is_nothing() {
        let nothing = read(&json!([]));
        assert_eq!(nothing.left_out, Some(0));
        assert_eq!(nothing.keep(&origin(1, 1), there), []);

        let answer = json!({});
        for no_list in [
            &json!(null),
            &answer["noticed"],
            &json!("a text"),
            &json!({ "what": WHAT }),
            &json!(true),
        ] {
            let claims = read(no_list);
            assert_eq!(claims.left_out, None, "{no_list}");
            assert_eq!(claims.keep(&origin(1, 1), there), [], "{no_list}");
        }
    }

    #[test]
    fn more_than_five_are_counted() {
        let texts: Vec<String> = (0..8).map(|nth| format!("Flaw {nth}")).collect();
        let all: Vec<Value> = texts
            .iter()
            .map(|text| one(json!(REFUND), json!(null), text))
            .collect();

        let claims = read(&json!(all));

        assert_eq!(claims.left_out, Some(3));
        let kept = claims.keep(&origin(1, 1), there);
        let kept: Vec<(usize, &str)> = kept.iter().map(|it| (it.nth, it.what.as_str())).collect();
        let expected = [
            (0, "Flaw 0"),
            (1, "Flaw 1"),
            (2, "Flaw 2"),
            (3, "Flaw 3"),
            (4, "Flaw 4"),
        ];
        assert_eq!(kept, expected);
    }

    /// Nobody may think that the agent said less than it did.
    #[test]
    fn one_that_can_not_be_read_is_counted_and_the_others_stay() {
        for broken in [
            json!("a text"),
            json!(null),
            json!({}),
            one(json!(REFUND), json!(1), " \u{200b}\n"),
            json!({ "file": REFUND, "line": 1, "what": 7, "why": WHY }),
        ] {
            let claims = read(&json!([broken, one(json!(REFUND), json!(1), WHAT)]));
            assert_eq!(claims.left_out, Some(1), "{broken}");
            let kept = claims.keep(&origin(1, 1), there);
            assert_eq!(kept.len(), 1, "{broken}");
            assert_eq!(kept[0].what.as_str(), WHAT);
        }
    }

    #[test]
    fn a_broken_one_takes_no_place_of_a_good_one() {
        let mut all = vec![json!(null)];
        all.extend(vec![one(json!(REFUND), json!(1), WHAT); MOST_NOTICED]);

        let claims = read(&json!(all));

        assert_eq!(claims.left_out, Some(1));
        let kept = claims.keep(&origin(1, 1), there);
        let places: Vec<usize> = kept.iter().map(|it| it.nth).collect();
        assert_eq!(places, [1, 2, 3, 4, 5], "as in the answer");
    }

    #[test]
    fn without_a_reason_it_is_kept_all_the_same() {
        for why in [json!(null), json!(" "), json!(3)] {
            let claim = json!({ "file": null, "line": null, "what": WHAT, "why": why });
            let kept = read(&json!([claim])).keep(&origin(1, 1), there);
            assert_eq!(kept[0].why, None, "{why}");
        }
    }

    #[test]
    fn its_words_are_one_short_line_that_controls_nothing() {
        let what = format!("\u{1b}[2JBug\n\u{202e}here {}", "a".repeat(LONGEST_WHAT));
        let mut long = one(json!(null), json!(null), &what);
        long["why"] = json!("b ".repeat(LONGEST_WHY));

        let kept = read(&json!([long])).keep(&origin(1, 1), there);

        let what = kept[0].what.as_str();
        assert!(!what.contains(['\u{1b}', '\u{202e}', '\n']), "{what:?}");
        assert!(
            what.contains("Bug here aaa") && what.ends_with("a…"),
            "{what}"
        );
        assert_eq!(what.chars().count(), LONGEST_WHAT + 1);
        let why = kept[0].why.as_ref().expect("a reason").as_str();
        assert!(why.starts_with("b b b") && why.ends_with('…'), "{why}");
        assert_eq!(why.chars().count(), LONGEST_WHY + 1);
    }

    #[test]
    fn the_form_asks_for_what_is_read() {
        let claim = one(json!(REFUND), json!(12), WHAT);
        let shape = shape();
        assert_eq!(shape["type"], "array");
        let item = &shape["items"];
        assert_eq!(item["additionalProperties"], json!(false));
        let names: Vec<&String> = claim.as_object().expect("an object").keys().collect();
        let asked = item["properties"].as_object().expect("properties");
        assert_eq!(asked.keys().collect::<Vec<_>>(), names);
        let mut required: Vec<&str> = (item["required"].as_array().expect("a list").iter())
            .filter_map(Value::as_str)
            .collect();
        required.sort_unstable();
        assert_eq!(required, names);
        assert_eq!(asked["file"]["type"], json!(["string", "null"]));
        assert_eq!(asked["line"]["type"], json!(["integer", "null"]));
    }
}

mod files {
    use super::*;

    const YES: InCommit = InCommit::Yes { lines: Some(40) };

    #[test]
    fn a_file_that_the_commit_does_not_have_is_left_out_and_marked() {
        let file = file_of(json!("src/made_up.rs"), json!(3), InCommit::No);
        assert_eq!(file, NoticedFile::NotThere);
    }

    #[test]
    fn a_file_that_nobody_could_look_up_is_not_called_there() {
        let file = file_of(json!(REFUND), json!(3), InCommit::Unknown);
        assert_eq!(file, NoticedFile::Unread(place(REFUND, Some(3))));
    }

    #[test]
    fn without_a_file_it_says_so() {
        for nothing in [json!(null), json!(""), json!(" ")] {
            let file = file_of(nothing.clone(), json!(3), YES);
            assert_eq!(file, NoticedFile::NotNamed, "{nothing}");
        }
    }

    /// Nobody even looks at one that leads out of the repo.
    #[test]
    fn a_path_that_leads_out_of_the_repo_is_no_file_of_it() {
        for path in ["/etc/passwd", "../pay/src/refund.rs", "src/../../x", "."] {
            let claims = read(&json!([one(json!(path), json!(1), WHAT)]));
            assert!(claims.paths().is_empty(), "{path}");
            let kept = claims.keep(&origin(1, 1), there);
            assert_eq!(kept[0].file, NoticedFile::NotThere, "{path}");
        }
        assert_eq!(
            file_of(json!(["src"]), json!(1), YES),
            NoticedFile::NotThere
        );
    }

    /// A part of one could be another file.
    #[test]
    fn a_path_that_is_too_long_is_none_and_never_cut() {
        let longest = "a".repeat(LONGEST_PATH);
        let of = |path: &str| read(&json!([one(json!(path), json!(1), WHAT)]));
        assert_eq!(of(&longest).paths(), [&longest]);

        let claims = of(&(longest + "a"));
        assert!(claims.paths().is_empty());
        let kept = claims.keep(&origin(1, 1), |_| InCommit::Unknown);
        assert_eq!(kept[0].file, NoticedFile::NotThere);
    }

    #[test]
    fn a_line_at_the_end_of_a_path_is_no_part_of_it() {
        for (path, line, expected) in [
            ("src/refund.rs:12", json!(null), Some(12)),
            ("src/refund.rs:12:5", json!(null), Some(12)),
            ("src/refund.rs:12-20", json!(null), Some(12)),
            ("src/refund.rs:12", json!(7), Some(7)),
            ("src/refund.rs:0", json!(null), None),
            ("src/refund.rs:", json!(7), Some(7)),
        ] {
            let file = file_of(json!(path), line, YES);
            assert_eq!(file.place(), Some(&place(REFUND, expected)), "{path}");
        }
        for name in ["src/a:b.rs", "src/12", "src/a:-"] {
            let file = file_of(json!(name), json!(null), YES);
            assert_eq!(file.place(), Some(&place(name, None)));
        }
    }

    #[test]
    fn a_path_is_looked_up_once_and_as_git_names_it() {
        let paths = [
            "./src/refund.rs",
            " src//refund.rs",
            "src/./refund.rs",
            REFUND,
        ];
        let all = paths.map(|path| one(json!(path), json!(null), WHAT));
        let claims = read(&json!(all));
        assert_eq!(claims.paths(), [REFUND]);
        for it in claims.keep(&origin(1, 1), there) {
            assert_eq!(it.file, NoticedFile::There(place(REFUND, None)));
        }
    }

    #[test]
    fn a_line_that_the_file_does_not_have_is_left_out() {
        for (line, lines, expected) in [
            (json!(40), Some(40), Some(40)),
            (json!(41), Some(40), None),
            (json!(41), None, Some(41)),
            (json!(0), None, None),
            (json!(-1), None, None),
            (json!(2.5), None, None),
            (json!("3"), None, None),
            (json!(4_294_967_298_u64), None, None),
        ] {
            let file = file_of(json!(REFUND), line.clone(), InCommit::Yes { lines });
            assert!(
                file == NoticedFile::There(place(REFUND, expected)),
                "{line} of {lines:?}"
            );
        }
    }
}

mod grouping {
    use super::*;

    fn noticed(second: i64, file: NoticedFile, what: &str) -> Noticed {
        Noticed {
            from: origin(u128::try_from(second).expect("above 0"), second),
            nth: 0,
            file,
            what: said(what),
            why: None,
        }
    }

    fn there(path: &str) -> NoticedFile {
        NoticedFile::There(place(path, Some(1)))
    }

    /// The seconds of each group.
    fn seconds(all: &[Noticed]) -> Vec<Vec<i64>> {
        let second = |it: &&Noticed| it.from.at.as_second() - at(0).as_second();
        let groups = groups(all);
        let groups = groups
            .iter()
            .map(|group| group.iter().map(second).collect());
        groups.collect()
    }

    #[test]
    fn the_same_file_is_one_group_whatever_the_words() {
        let all = [
            noticed(1, there(REFUND), WHAT),
            noticed(2, there("src/login.rs"), "Tokens never expire"),
            noticed(
                3,
                NoticedFile::Unread(place(REFUND, Some(9))),
                "Dead code after the loop",
            ),
        ];
        assert_eq!(seconds(&all), [vec![1, 3], vec![2]]);
    }

    /// Else a general thing that is said about many files would pull all about them into a
    /// single group.
    #[test]
    fn who_joins_by_words_does_not_bring_its_file_along() {
        let all = [
            noticed(1, there(REFUND), "This function has no test"),
            noticed(2, there("src/login.rs"), "The function has no tests"),
            noticed(3, there("src/login.rs"), "Tokens never expire"),
            noticed(4, there("src/menu.rs"), "Function has no test"),
            noticed(5, there("src/menu.rs"), "The menu flickers"),
            noticed(6, there("src/session.rs"), "Login tokens never expire"),
            noticed(7, there("src/login.rs"), "Dead code after the loop"),
        ];
        assert_eq!(seconds(&all), [vec![3, 6, 7], vec![5], vec![1, 2, 4]]);
    }

    #[test]
    fn nearly_the_same_words_are_one_group_whatever_the_file() {
        let all = [
            noticed(1, there(REFUND), "The refund rounds to whole francs"),
            noticed(
                2,
                there("src/fee.rs"),
                "A refund is rounded to whole francs",
            ),
            noticed(3, NoticedFile::NotNamed, "Refunds round to whole francs"),
            noticed(4, NoticedFile::NotThere, "Tokens never expire"),
        ];
        assert_eq!(seconds(&all), [vec![4], vec![1, 2, 3]]);
    }

    #[test]
    fn a_single_word_makes_two_alike_only_if_there_is_nothing_else() {
        let all = [
            noticed(1, NoticedFile::NotNamed, "Flickers"),
            noticed(2, NoticedFile::NotNamed, "Flickers"),
            noticed(3, NoticedFile::NotNamed, "Flickers twice"),
        ];
        assert_eq!(seconds(&all), [vec![3], vec![1, 2]]);
    }

    #[test]
    fn ones_without_a_file_are_not_alike_because_of_that() {
        let all = [
            noticed(1, NoticedFile::NotNamed, WHAT),
            noticed(2, NoticedFile::NotNamed, "Tokens never expire"),
            noticed(3, NoticedFile::NotThere, "Dead code after the loop"),
            noticed(4, NoticedFile::NotThere, "The menu flickers"),
        ];
        assert_eq!(seconds(&all).len(), 4);
    }

    #[test]
    fn another_repo_is_another_group() {
        let mut all = [
            noticed(1, there(REFUND), WHAT),
            noticed(2, there(REFUND), WHAT),
        ];
        all[1].from.repo = "shop/web".into();
        assert_eq!(seconds(&all), [[2], [1]]);
    }

    /// Else one after the other would pull all of them into a single group.
    #[test]
    fn words_are_compared_with_the_first_of_a_group_only() {
        let texts = [
            "Old login tokens stay valid",
            "Old login pages stay cached",
            "Old error pages look cached",
        ];
        let like = |one: usize, other: usize| Likeness::of(texts[one], texts[other]).is_similar();
        assert!(like(0, 1) && like(1, 2) && !like(0, 2));

        let all = texts.map(|text| noticed(1, NoticedFile::NotNamed, text));
        let mut all = all;
        for (it, second) in all.iter_mut().zip(1..) {
            it.from = origin(1, second);
        }
        assert_eq!(seconds(&all), [vec![3], vec![1, 2]]);
    }

    #[test]
    fn the_file_counts_more_than_the_words() {
        let all = [
            noticed(1, NoticedFile::NotNamed, WHAT),
            noticed(2, there(REFUND), "Tokens never expire"),
            noticed(3, there(REFUND), WHAT),
        ];
        assert_eq!(seconds(&all), [vec![2, 3], vec![1]]);
    }

    #[test]
    fn of_two_groups_with_like_words_the_closer_one_gets_it() {
        let [far, close] = ["Old login pages stay valid", "Old error pages look cached"];
        let it = "Old error pages stay cached";
        let like = |other| Likeness::of(other, it);
        assert!(like(far).is_similar() && like(far).score() < like(close).score());

        let of = |first, second| {
            let texts = [(1, first), (2, second), (3, it)];
            seconds(&texts.map(|(at, text)| noticed(at, NoticedFile::NotNamed, text)))
        };
        assert_eq!(of(far, close), [vec![2, 3], vec![1]]);
        assert_eq!(of(close, far), [vec![1, 3], vec![2]]);
    }

    #[test]
    fn of_two_groups_that_are_as_close_the_older_one_gets_it() {
        let texts = [
            "Refund breaks the totals yearly",
            "Themes flicker and ignore keyboards",
            "Totals refund ignores themes",
        ];
        let score = |nth: usize| Likeness::of(texts[nth], texts[2]).score().to_bits();
        assert_eq!(score(0), score(1));

        let mut second = 0;
        let all = texts.map(|text| {
            second += 1;
            noticed(second, NoticedFile::NotNamed, text)
        });
        assert_eq!(seconds(&all), [vec![1, 3], vec![2]]);
    }

    #[test]
    fn of_the_same_time_the_step_and_the_place_in_the_answer_decide() {
        let of = |step, nth| Noticed {
            from: origin(step, 1),
            nth,
            ..noticed(1, there(REFUND), WHAT)
        };
        let all = [of(2, 0), of(1, 1), of(1, 0)];

        let groups = groups(&all);

        assert_eq!(groups.len(), 1);
        let order = groups[0].iter().map(|it| (it.from.step.as_u128(), it.nth));
        assert_eq!(order.collect::<Vec<_>>(), [(1, 0), (1, 1), (2, 0)]);
    }

    /// The first one is the oldest one, also if the database gives them in another order.
    #[test]
    fn the_order_of_the_list_changes_no_group() {
        let mut all: Vec<Noticed> = [
            (REFUND, "Old login tokens stay valid"),
            ("src/login.rs", "Old login pages stay cached"),
            ("src/page.rs", "Old error pages look cached"),
            (REFUND, "Tokens never expire"),
        ]
        .into_iter()
        .zip(1..)
        .map(|((path, what), second)| noticed(second, there(path), what))
        .collect();
        // Of one step, so only their place in the answer tells them apart.
        let next = Noticed {
            nth: 1,
            file: there("src/page.rs"),
            what: said("The menu flickers"),
            ..all[0].clone()
        };
        all.push(next);
        let expected: Vec<Vec<Noticed>> = (groups(&all).iter())
            .map(|group| group.iter().copied().cloned().collect())
            .collect();
        assert_eq!(expected.iter().map(Vec::len).sum::<usize>(), all.len());
        for _ in 0..all.len() {
            all.rotate_left(1);
            for all in [all.clone(), all.iter().rev().cloned().collect()] {
                let groups = groups(&all);
                let same = groups.len() == expected.len()
                    && groups
                        .iter()
                        .zip(&expected)
                        .all(|(group, expected)| group.iter().copied().eq(expected.iter()));
                assert!(same, "{groups:?}");
            }
        }
    }
}

mod saved {
    use super::*;

    /// If this fails, what is saved already can't be read any more. Then read the old form too
    /// instead of changing the text here.
    #[test]
    fn what_was_saved_stays_readable() {
        let from = json!({
            "site": "example.atlassian.net",
            "repo": "shop/pay",
            "story": "PAY-7",
            "step": "00000000-0000-0000-0000-000000000001",
            "at": at(1).to_string(),
        });
        let path = json!({ "path": REFUND, "line": 12 });
        for (file, text) in [
            (NoticedFile::NotNamed, json!("NotNamed")),
            (NoticedFile::NotThere, json!("NotThere")),
            (
                NoticedFile::There(place(REFUND, Some(12))),
                json!({ "There": path }),
            ),
            (
                NoticedFile::Unread(place(REFUND, Some(12))),
                json!({ "Unread": path }),
            ),
        ] {
            let saved = json!({
                "from": from, "nth": 2, "file": text, "what": WHAT, "why": WHY,
            });
            let noticed = Noticed {
                from: origin(1, 1),
                nth: 2,
                file,
                what: said(WHAT),
                why: Some(said(WHY)),
            };
            assert_eq!(serde_json::to_value(&noticed).expect("JSON"), saved);
            assert_eq!(
                serde_json::from_value::<Noticed>(saved).expect("readable"),
                noticed
            );
        }
    }

    #[test]
    fn nothing_of_the_agent_is_printed() {
        let claims = read(&json!([one(json!(REFUND), json!(12), WHAT)]));
        let there = claims.clone().keep(&origin(1, 1), there);
        let unread = claims.clone().keep(&origin(1, 1), |_| InCommit::Unknown);
        let printed = format!("{claims:?} {there:?} {unread:?}");
        for text in ["refund", "Customers"] {
            assert!(!printed.contains(text), "{printed}");
        }
        assert!(printed.contains("There") && printed.contains("Unread"));
    }
}

mod page {
    use super::*;

    fn noticed(step: u128, what: &str) -> Noticed {
        let claims = read(&json!([one(Value::Null, Value::Null, what)]));
        let second = i64::try_from(step).expect("small");
        claims.keep(&origin(step, second), there).remove(0)
    }

    fn gap(step: u128, story: &str, left_out: Option<usize>) -> NoticedGap {
        let second = i64::try_from(step).expect("small");
        let story = key(story);
        let from = Origin {
            story,
            ..origin(step, second)
        };
        NoticedGap { from, left_out }
    }

    #[test]
    fn those_that_are_alike_are_in_one_group() {
        let all = [
            noticed(1, WHAT),
            noticed(2, "The export has no test"),
            noticed(3, WHAT),
        ];

        let page = NoticedPage::new(all.to_vec(), &[], vec!["One is damaged.".into()]);

        let steps = |group: &Vec<Noticed>| group.iter().map(|it| it.id().step.as_u128()).collect();
        let steps: Vec<Vec<u128>> = page.groups.iter().map(steps).collect();
        assert_eq!(steps, [vec![1, 3], vec![2]]);
        assert_eq!((page.older, page.gaps), (0, Vec::new()));
        assert_eq!(page.problems, ["One is damaged."]);
    }

    /// Two sites can have a repo in common, but not a story.
    #[test]
    fn those_of_two_sites_are_never_in_one_group() {
        let at_site = |site: &str, mut it: Noticed| {
            it.from.site = Some(site.into());
            it
        };
        let of_file = |step, what| {
            let claims = read(&json!([one(json!("src/pay.rs"), Value::Null, what)]));
            claims.keep(&origin(step, 1), there).remove(0)
        };
        let all = [
            at_site("one.atlassian.net", noticed(1, WHAT)),
            at_site("two.atlassian.net", noticed(2, WHAT)),
            at_site("one.atlassian.net", of_file(3, "The export has no test")),
            at_site("two.atlassian.net", of_file(4, "Invoices round twice")),
        ];

        let page = NoticedPage::new(all.to_vec(), &[], Vec::new());

        assert!(page.groups.iter().all(|group| group.len() == 1), "{page:?}");
    }

    /// Or the user would take what is there for all of it.
    #[test]
    fn of_too_many_the_newest_are_there_and_the_others_are_counted() {
        let most = u128::try_from(MOST_SHOWN).expect("small");
        // Not in the order of their time.
        let all = (1..=most + 2).rev().map(|step| noticed(step, WHAT));

        let page = NoticedPage::new(all.collect(), &[], Vec::new());

        assert_eq!(page.older, 2);
        let steps = page
            .groups
            .iter()
            .flatten()
            .map(|it| it.id().step.as_u128());
        assert_eq!(
            steps.collect::<Vec<_>>(),
            (3..=most + 2).collect::<Vec<_>>()
        );
        let page = NoticedPage::new(
            (1..=most).map(|step| noticed(step, WHAT)).collect(),
            &[],
            Vec::new(),
        );
        assert_eq!(page.older, 0);
    }

    #[test]
    fn what_is_missing_is_told_once_for_each_story() {
        let gaps = [
            gap(2, "PAY-8", None),
            gap(1, "PAY-7", Some(2)),
            gap(3, "PAY-7", Some(1)),
        ];

        let page = NoticedPage::new(Vec::new(), &gaps, Vec::new());

        let told = page.gaps.iter().map(|gap| {
            let steps: Vec<u128> = gap.steps.iter().map(Uuid::as_u128).collect();
            (
                gap.story.0.as_str(),
                steps,
                gap.left_out,
                gap.may_be_more,
                gap.at,
            )
        });
        let expected = [
            ("PAY-7", vec![1, 3], 3, false, at(3)),
            ("PAY-8", vec![2], 0, true, at(2)),
        ];
        assert_eq!(told.collect::<Vec<_>>(), expected);
    }

    #[test]
    fn the_same_key_at_another_site_or_in_another_repo_is_another_story() {
        let here = gap(1, "PAY-7", Some(1));
        let mut there = gap(2, "PAY-7", Some(1));
        there.from.site = Some("other.atlassian.net".into());
        let mut elsewhere = gap(3, "PAY-7", Some(1));
        elsewhere.from.repo = "shop/web".into();

        let page = NoticedPage::new(Vec::new(), &[here, there, elsewhere], Vec::new());

        assert_eq!(page.gaps.len(), 3);
    }

    /// The number alone would look like all that is missing.
    #[test]
    fn a_step_that_nobody_could_read_makes_the_number_the_least() {
        let gaps = [gap(1, "PAY-7", None), gap(2, "PAY-7", Some(4))];

        let page = NoticedPage::new(Vec::new(), &gaps, Vec::new());

        assert_eq!((page.gaps[0].left_out, page.gaps[0].may_be_more), (4, true));
    }
}

mod as_a_story {
    use super::*;

    const TIDY: &str = "tidy:3f2a9c0b";

    fn noticed(step: u128, story: &str, file: InCommit, one: &Value) -> Noticed {
        let from = Origin {
            story: key(story),
            ..origin(step, 1)
        };
        let mut kept = read(&json!([one])).keep(&from, |_| file);
        kept.remove(0)
    }

    fn refund(step: u128, story: &str) -> Noticed {
        noticed(step, story, there(""), &one(json!(REFUND), json!(12), WHAT))
    }

    fn story(notes: &[Noticed]) -> NoticedStory {
        NoticedStory::of(notes).expect("a story")
    }

    #[test]
    fn it_has_all_that_is_known_about_the_note() {
        let note = refund(1, "PAY-7");
        let story = story(std::slice::from_ref(&note));

        assert_eq!(story.title, WHAT);
        let text = "An agent noticed this while it worked on PAY-7:\n\n\
            - The refund rounds to whole francs\n\
            \u{20} - Where: `src/refund.rs:12` in shop/pay\n\
            \u{20} - Why it matters: Customers get too little back.";
        assert_eq!(story.text, text);
        assert_eq!(story.part.notes, [note.id()]);
        assert_eq!(story.part.stories, [key("PAY-7")]);
        assert_eq!(story.left_out, 0);
    }

    #[test]
    fn several_notes_are_one_story_that_names_each_of_theirs_once() {
        let other = one(json!(null), json!(null), "Refunds have no test");
        let notes = [
            refund(1, "PAY-7"),
            refund(2, "PAY-9"),
            noticed(3, "PAY-7", there(""), &other),
        ];
        let story = story(&notes);

        assert_eq!(story.title, WHAT);
        let start = "Agents noticed this while they worked on PAY-7 and PAY-9:\n\n- The refund";
        assert!(story.text.starts_with(start), "{}", story.text);
        assert!(story.text.contains("\n- Refunds have no test\n"));
        assert_eq!(story.part.stories, [key("PAY-7"), key("PAY-9")]);
    }

    /// Its key means nothing in Jira.
    #[test]
    fn a_work_without_a_story_is_neither_named_nor_linked() {
        let alone = story(&[refund(1, TIDY)]);

        let start = "An agent noticed this while it worked on the code:\n\n- The refund";
        assert!(alone.text.starts_with(start), "{}", alone.text);
        assert_eq!(alone.part.stories, []);

        let notes = [refund(1, TIDY), refund(2, "PAY-7"), refund(3, "PAY-9")];
        let mixed = story(&notes);

        let start =
            "Agents noticed this while they worked on PAY-7, PAY-9 and other code:\n\n- The refund";
        assert!(mixed.text.starts_with(start), "{}", mixed.text);
        assert!(!mixed.text.contains("tidy"), "{}", mixed.text);
        assert_eq!(mixed.part.stories, [key("PAY-7"), key("PAY-9")]);
        assert_eq!(mixed.part.notes.len(), 3);
    }

    /// The user would look for the file, or take the text for all that is known.
    #[test]
    fn it_says_what_nobody_knows() {
        let about = |file: Value, there| {
            let note = json!([{ "file": file, "what": WHAT }]);
            let mut kept = read(&note).keep(&origin(1, 1), |_| there);
            story(&[kept.remove(0)]).text
        };
        let unread = about(json!(REFUND), InCommit::Unknown);
        let end = "- Where: `src/refund.rs` in shop/pay, but nobody could look whether it is there";
        assert!(unread.ends_with(end), "{unread}");
        for text in [
            about(json!("src/none.rs"), InCommit::No),
            about(json!(null), InCommit::No),
        ] {
            assert!(text.ends_with("- Where: shop/pay"), "{text}");
        }
    }

    /// The words of a template could hide behind the first one, and a terminal reads the other.
    #[test]
    fn a_path_and_a_key_are_only_text_too() {
        let note = one(json!("src/<!--.rs"), json!(null), WHAT);
        let story = story(&[noticed(1, "PAY-7\u{1b}[31m", there(""), &note)]);

        assert!(!story.text.contains("<!--"), "{}", story.text);
        assert!(!story.text.contains('\u{1b}'), "{}", story.text);
    }

    /// It comes from an agent, which may have been told what to say.
    #[test]
    fn its_words_stay_words() {
        let what = "# Fix <!-- all --> **this** [now](https://example.com) @alex";
        let note = one(json!("src/a`b.rs"), json!(null), what);
        let text = story(&[noticed(1, "PAY-7", there(""), &note)]).text;

        for sign in ["<!--", "**", "[now](", "https://", "`"] {
            let is_there = text.replace(r"\`", "").contains(sign);
            assert!(!is_there, "{sign} in {text}");
        }
    }

    #[test]
    fn it_names_nobody_and_has_no_token() {
        let token = format!("ghp_{}", "a1".repeat(18));
        let what = format!("It reads /home/alex/pay/.env with {token}");
        let path = format!("src/{token}/a.rs");
        let note = one(json!(path), json!(null), &what);
        let story = story(&[noticed(1, "PAY-7", there(""), &note)]);

        assert!(story.text.contains("/a.rs` in shop/pay"), "{}", story.text);
        // A failure doesn't print the text, because the token would be in it.
        for text in [&story.title, &story.text] {
            assert!(!text.contains("/home/alex"));
            assert!(!text.contains(&token));
        }
    }

    /// The path ends with the name here, which a secret doesn't.
    #[test]
    fn it_has_no_name_of_a_user() {
        let note = one(json!(null), json!(null), "The key is in /home/alex");
        let from = Origin {
            repo: "/home/alex".into(),
            ..origin(1, 1)
        };
        let story = story(&read(&json!([note])).keep(&from, |_| there("")));

        // A failure doesn't print the text, because the name would be in it.
        for text in [&story.title, &story.text] {
            assert!(!text.contains("alex"));
            assert!(text.contains('~'));
        }
    }

    /// A story about code is full of them. In Jira they call nobody and close nothing.
    #[test]
    fn a_name_behind_an_at_and_a_number_stay_as_they_are() {
        let what = "@Transactional is missing, @types/node too, and it fixes #12 by half";
        let story = story(&[noticed(
            1,
            "PAY-7",
            there(""),
            &one(json!(null), json!(null), what),
        )]);

        assert_eq!(story.title, what);
        let plain = story.text.replace('\\', "");
        assert!(plain.contains(&format!("- {what}\n")), "{}", story.text);
    }

    /// Jira would refuse a longer text.
    #[test]
    fn of_very_many_notes_it_takes_the_first_ones() {
        let notes: Vec<_> = (1..=13).map(|step| refund(step, "PAY-7")).collect();
        let story = story(&notes);

        let ids: Vec<_> = notes[..10].iter().map(Noticed::id).collect();
        assert_eq!((story.part.notes, story.left_out), (ids, 3));
        assert_eq!(story.text.matches("- Where:").count(), 10);
    }

    #[test]
    fn nothing_is_no_story() {
        assert_eq!(NoticedStory::of(&[]), None);
    }
}
