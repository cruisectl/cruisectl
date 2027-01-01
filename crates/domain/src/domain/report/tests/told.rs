use super::*;

fn told(sentences: &[(&str, &[usize])]) -> ToldPage {
    let sentence = |(text, from): &(&str, &[usize])| ToldSentence {
        text: (*text).into(),
        from: from.to_vec(),
    };
    ToldPage {
        by: "Claude Code".into(),
        sentences: sentences.iter().map(sentence).collect(),
        left_out: 0,
    }
}

fn linked_to(path: &str, item: Item) -> Item {
    Item {
        link: Some(format!("https://github.com/shop/pay/{path}")),
        ..item
    }
}

fn names(number: u32, keys: &[&str]) -> PrNames {
    PrNames {
        pr: pr(number),
        commits: vec![Sha("abcdef0123".into())],
        keys: keys.iter().map(|name| key(name)).collect(),
        sure: Vec::new(),
        is_whole: true,
    }
}

/// Two entries of a story, and a review that belongs to none.
fn facts() -> Facts {
    let review = Item {
        story: None,
        ..item("2026-12-08T12:00:00Z", reviewed(9, Verdict::Approved))
    };
    Facts {
        stories: vec![story("PAY-1", "Pay by card")],
        hours: vec![logged("PAY-1", "2026-12-08T10:00:00Z", 90)],
        agent_time: vec![ran("2026-12-08T10:00:00Z", 7200)],
        ..items(vec![
            linked_to("pull/7", item("2026-12-08T10:00:00Z", opened(7))),
            by(
                agent(),
                linked_to(
                    "commit/abcdef0123",
                    item("2026-12-08T11:00:00Z", commit("abcdef0123")),
                ),
            ),
            linked_to("pull/9", review),
        ])
    }
}

#[test]
fn the_links_are_those_of_the_entries() {
    let page = whole(facts());
    let of = page.to_tell(Detail::All, &[]);
    let text = told(&[
        ("Payments are tried again.", &[1, 2]),
        ("The total is there.", &[3]),
    ]);

    let expected = "\
# 2026-12-07 to 2026-12-09

Payments are tried again ([PAY-1](https://example.atlassian.net/browse/PAY-1), \
[shop/pay#7](https://github.com/shop/pay/pull/7), \
[abcdef0](https://github.com/shop/pay/commit/abcdef0123), by claude).

The total is there ([shop/pay#9](https://github.com/shop/pay/pull/9)).
";
    assert_eq!(text.markdown(&page, &of), expected);
}

#[test]
fn a_client_sees_only_the_stories_behind_a_sentence() {
    let page = whole(facts());
    let of = page.to_tell(Detail::ForClient, &[]);
    let text = told(&[
        ("Payments are tried again.", &[1, 2]),
        ("The total is there.", &[3]),
    ]);

    let text = text.markdown(&page, &of);

    let expected = "Payments are tried again \
                    ([PAY-1](https://example.atlassian.net/browse/PAY-1)).\n\nThe total is there.\n";
    assert!(text.ends_with(expected), "{text}");
}

#[test]
fn sentences_about_the_same_story_are_one_paragraph() {
    let page = whole(facts());
    let of = page.to_tell(Detail::ForClient, &[]);
    let text = told(&[("One.", &[1]), ("Two!", &[2]), ("Three.", &[3])]);

    let text = text.markdown(&page, &of);

    let story = "([PAY-1](https://example.atlassian.net/browse/PAY-1))";
    let expected = format!("\n\nOne {story}. Two! {story}\n\nThree.\n");
    assert!(text.ends_with(&expected), "{text}");
}

#[test]
fn a_long_list_of_entries_is_only_counted() {
    let many = (1..=9).map(|number| item("2026-12-08T10:00:00Z", opened(number)));
    let page = whole(items(many.collect()));
    let of = page.to_tell(Detail::All, &[]);
    let all: Vec<usize> = (1..=9).collect();

    let text = told(&[("All of it is there.", &all)]).markdown(&page, &of);

    let expected = "(PAY-1, shop/pay#1, shop/pay#2, shop/pay#3, shop/pay#4, 5 more).\n";
    assert!(text.ends_with(expected), "{text}");
}

#[test]
fn the_text_says_what_could_not_be_read() {
    let page = whole(Facts {
        unread: vec![unread()],
        ..facts()
    });
    let of = page.to_tell(Detail::All, &[]);

    let text = told(&[("One.", &[1])]).markdown(&page, &of);

    let gap = "Not everything could be read:\n\n- Reviews in shop/pay: GitHub gave no answer";
    assert!(text.contains(gap), "{text}");
}

#[test]
fn a_sentence_stays_plain_text() {
    let page = whole(facts());
    let of = page.to_tell(Detail::ForClient, &[]);
    let hostile = "See [it](https://evil.example), @anna\n# Now <b>";

    let text = told(&[(hostile, &[3])]).markdown(&page, &of);

    let expected = "See \\[it\\](https\\://evil.example), @ anna \\# Now \\<b\\>\n";
    assert!(text.ends_with(expected), "{text}");
}

#[test]
fn what_no_sentence_tells_of_is_counted() {
    let of = whole(facts()).to_tell(Detail::All, &[]);

    assert_eq!(told(&[("One.", &[1, 3])]).untold(&of), 1);
    assert_eq!(told(&[("One.", &[1]), ("Two.", &[2, 3])]).untold(&of), 0);
}

#[test]
fn hours_are_nothing_to_tell() {
    let only_hours = Facts {
        items: Vec::new(),
        ..facts()
    };

    assert_eq!(whole(only_hours).to_tell(Detail::All, &[]).stories, []);
}

#[test]
fn the_page_knows_what_its_pull_requests_name() {
    let page = whole(facts());
    let all = [
        names(7, &["OPS-3", "UTF-8"]),
        names(9, &["OPS-3"]),
        names(8, &["NOT-1"]),
    ];

    // The commit came with all three of them.
    let of = page.to_tell(Detail::ForClient, &all);
    assert_eq!(of.named, ["OPS-3", "UTF-8", "NOT-1"].map(key));
    assert!(!of.is_unsure);

    let without_commits = all.map(|names| PrNames {
        commits: Vec::new(),
        ..names
    });
    let of = page.to_tell(Detail::ForClient, &without_commits);
    assert_eq!(of.named, ["OPS-3", "UTF-8"].map(key));

    let of_repo = |repo: &str| PrNames {
        pr: PrId {
            repo: repo.into(),
            number: 7,
        },
        commits: Vec::new(),
        ..names(7, &["OPS-3"])
    };
    let of = page.to_tell(Detail::All, &[of_repo("Shop/Pay")]);
    assert_eq!(of.named, [key("OPS-3")]);
    let of = page.to_tell(Detail::All, &[of_repo("shop/web")]);
    assert_eq!(of.named, []);
}

#[test]
fn a_story_that_nobody_could_read_is_known_to_be_missing() {
    let without_story = |done| {
        items(vec![Item {
            story: None,
            ..item("2026-12-08T10:00:00Z", done)
        }])
    };
    let is_unsure = |facts: Facts, names: &[PrNames]| {
        let page = whole(facts);
        page.to_tell(Detail::All, names).is_unsure
    };
    let in_part = PrNames {
        is_whole: false,
        ..names(7, &[])
    };

    assert!(is_unsure(without_story(opened(7)), &[]));
    assert!(is_unsure(without_story(opened(7)), &[in_part]));
    assert!(!is_unsure(without_story(opened(7)), &[names(7, &[])]));
    // Its own story is known, but nobody knows what else it names.
    let with_story = || items(vec![item("2026-12-08T10:00:00Z", opened(7))]);
    assert!(is_unsure(with_story(), &[]));
    assert!(is_unsure(with_story(), &[in_part_of(7)]));
    assert!(!is_unsure(with_story(), &[names(7, &[])]));
    assert!(!is_unsure(
        items(vec![item("2026-12-08T10:00:00Z", moved("Done"))]),
        &[]
    ));
    // Of these there are enough that really have none.
    assert!(!is_unsure(without_story(commit("a")), &[]));
    assert!(!is_unsure(without_story(deployed(&["prod"])), &[]));
    for what in [Missing::PullRequests, Missing::Commits, Missing::Something] {
        let gap = Facts {
            unread: missing(what).unread,
            ..without_story(commit("a"))
        };
        assert!(is_unsure(gap, &[]), "{what:?}");
    }
    let other_gap = Facts {
        unread: missing(Missing::Hours).unread,
        ..without_story(commit("a"))
    };
    assert!(!is_unsure(other_gap, &[]));
}

fn in_part_of(number: u32) -> PrNames {
    PrNames {
        is_whole: false,
        ..names(number, &[])
    }
}

#[test]
fn what_a_pull_request_is_surely_about_is_known() {
    let page = whole(facts());
    let closes = PrNames {
        sure: vec![key("OPS-3")],
        ..names(7, &["OPS-3", "UTF-8"])
    };

    let of = page.to_tell(Detail::ForClient, &[closes.clone(), closes]);

    assert_eq!(of.named, ["OPS-3", "UTF-8"].map(key));
    assert_eq!(of.sure, [key("OPS-3")]);
}

/// The AI is told so, and "then" would be wrong otherwise.
#[test]
fn the_entries_of_a_story_go_by_time() {
    let no_time = Item {
        at: None,
        ..item("2026-12-08T09:00:00Z", deployed(&["prod"]))
    };
    let page = whole(items(vec![
        by(agent(), item("2026-12-08T09:00:00Z", commit("a"))),
        no_time,
        item("2026-12-08T10:00:00Z", opened(7)),
        by(agent(), item("2026-12-08T11:00:00Z", commit("b"))),
        item("2026-12-08T12:00:00Z", opened(8)),
    ]));

    let of = page.to_tell(Detail::All, &[]);

    let hours: Vec<_> = of.entries().map(|(_, item)| item.at).collect();
    let expected = [9, 10, 11, 12].map(|hour| Some(at(&format!("2026-12-08T{hour:02}:00:00Z"))));
    assert_eq!(hours, [&expected[..], &[None]].concat());
}

/// A link and a name come from outside, as the text of the AI does.
#[test]
fn what_stands_behind_a_sentence_is_plain_too() {
    let hostile = "x](https://evil.example)\n# Now";
    let mut facts = facts();
    facts.stories[0].link = Some("https://evil.example/a) [b](c".into());
    for item in &mut facts.items {
        if item.who != Who::Me {
            item.who = Who::Agent(hostile.into());
        }
    }
    let with = |mut facts: Facts| {
        for item in &mut facts.items {
            if item.who != Who::Me {
                item.who = Who::With(hostile.into());
            }
        }
        facts
    };
    for facts in [facts.clone(), with(facts)] {
        let page = whole(facts);
        let of = page.to_tell(Detail::All, &[]);

        let text = told(&[("One.", &[1, 2])]).markdown(&page, &of);

        assert!(!text.contains("[PAY-1]"), "{text}");
        assert!(!text.contains("[b](c"), "{text}");
        assert!(
            text.contains("x\\](https\\://evil.example) \\# Now"),
            "{text}"
        );
    }
}
