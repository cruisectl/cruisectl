use pulldown_cmark::{Event, Options, Parser, Tag};

use super::*;

const HEAD: &str = "day,story,title,who,what,link,minutes\r\n";
const HEAD_FOR_CLIENT: &str = "day,story,title,what,link,minutes\r\n";

fn as_markdown(facts: Facts, detail: Detail) -> String {
    markdown(&whole(facts), detail, &zone())
}

fn as_csv(facts: Facts, detail: Detail) -> String {
    csv(&whole(facts), detail, &zone())
}

/// Something of everything.
fn full() -> Facts {
    let link = |path: &str| Some(format!("https://github.com/shop/pay/{path}"));
    let title = || "Try again after an error".to_string();
    let without_story = Item {
        story: None,
        ..item("2026-12-08T09:00:00Z", reviewed(9, Verdict::Approved))
    };
    let all = vec![
        item("2026-12-07T10:00:00Z", moved("In Review")),
        Item {
            link: link("pull/7"),
            ..item("2026-12-08T10:00:00Z", opened(7))
        },
        by(
            Who::With("claude".into()),
            item("2026-12-08T11:00:00Z", Done::Answered(Place::Pr(pr(7)))),
        ),
        item("2026-12-08T12:00:00Z", Done::Answered(Place::Story)),
        item(
            "2026-12-08T13:00:00Z",
            Done::Merged {
                pr: pr(7),
                title: title(),
            },
        ),
        Item {
            at: None,
            ..item("2026-12-08T10:00:00Z", deployed(&["test", "prod"]))
        },
        by(
            agent(),
            Item {
                link: link("commit/abcdef0123456789"),
                ..item("2026-12-07T11:00:00Z", commit("abcdef0123456789"))
            },
        ),
        without_story,
    ];
    Facts {
        stories: vec![story("PAY-1", "Pay by card")],
        items: all,
        undone: Vec::new(),
        hours: vec![
            logged("PAY-1", "2026-12-07T10:00:00Z", 90),
            Hours {
                day: Day::On(date("2026-12-08")),
                source: HoursSource::Typed,
                ..logged("PAY-1", "2026-12-08T10:00:00Z", 45)
            },
        ],
        agent_time: vec![ran("2026-12-07T10:00:00Z", 3900)],
        unread: vec![unread()],
        names: Vec::new(),
    }
}

#[test]
fn the_markdown_has_everything() {
    let expected = "\
# 2026-12-07 to 2026-12-09

Not everything could be read:

- Reviews in shop/pay: GitHub gave no answer in time.

## [PAY-1](https://example.atlassian.net/browse/PAY-1): Pay by card

Time: 2h 15m (45m of it not logged in Jira)

- 2026-12-07: Moved to In Review
- 2026-12-08: [Opened shop/pay#7](https://github.com/shop/pay/pull/7): Try again after an error
- 2026-12-08: Answered a comment on shop/pay#7 (with claude)
- 2026-12-08: Answered a comment
- 2026-12-08: Merged shop/pay#7: Try again after an error
- Day not known: Approved the deployment of shop/pay to test, prod

By agents:

- 2026-12-07: claude: [Committed abcdef0 in shop/pay](https://github.com/shop/pay/commit/abcdef0123456789): Try again after an error
- 2026-12-07: claude ran for 1h 5m, which is no time of work

## Without a story

- 2026-12-08: Approved shop/pay#9: Show the total
";
    assert_eq!(as_markdown(full(), Detail::All), expected);
}

#[test]
fn a_client_sees_no_agent() {
    let expected = "\
# 2026-12-07 to 2026-12-09

Not everything could be read:

- Reviews

## [PAY-1](https://example.atlassian.net/browse/PAY-1): Pay by card

Time: 2h 15m

- 2026-12-07: Moved to In Review
- 2026-12-07: Committed a change: Try again after an error
- 2026-12-08: Opened a pull request: Try again after an error
- 2026-12-08: Answered a comment on a pull request
- 2026-12-08: Answered a comment
- 2026-12-08: Merged a pull request: Try again after an error
- Day not known: Approved a deployment to test, prod

## Without a story

- 2026-12-08: Approved a pull request: Show the total
";
    assert_eq!(as_markdown(full(), Detail::ForClient), expected);

    let csv = as_csv(full(), Detail::ForClient);
    for inside in ["claude", "abcdef", "shop/pay", "github.com"] {
        assert!(!csv.contains(inside), "{inside} is in it:\n{csv}");
    }
}

#[test]
fn the_page_of_a_day_names_the_day_only_once() {
    let facts = items(vec![item("2026-12-08T10:00:00Z", moved("Done"))]);
    let pages = report(facts).pages(&zone(), Date::MAX);

    let text = markdown(&pages[2], Detail::All, &zone());

    assert_eq!(text, "# 2026-12-08\n\n## PAY-1\n\n- Moved to Done\n");
}

#[test]
fn the_csv_has_everything() {
    let story = "PAY-1,Pay by card";
    let page = "https://example.atlassian.net/browse/PAY-1";
    let pay = "https://github.com/shop/pay";
    let rows = [
        ",,,,Not read: Reviews in shop/pay: GitHub gave no answer in time.,,".to_string(),
        format!("2026-12-07,{story},me,Moved to In Review,{page},"),
        format!("2026-12-08,{story},me,Opened shop/pay#7: Try again after an error,{pay}/pull/7,"),
        format!("2026-12-08,{story},\"me, with claude\",Answered a comment on shop/pay#7,{page},"),
        format!("2026-12-08,{story},me,Answered a comment,{page},"),
        format!("2026-12-08,{story},me,Merged shop/pay#7: Try again after an error,{page},"),
        format!(
            "not known,{story},me,\"Approved the deployment of shop/pay to test, prod\",{page},"
        ),
        format!(
            "2026-12-07,{story},claude,Committed abcdef0 in shop/pay: Try again after an error,\
             {pay}/commit/abcdef0123456789,"
        ),
        format!("2026-12-07,{story},claude,\"Ran for 1h 5m, which is no time of work\",{page},"),
        format!("2026-12-07,{story},me,Time logged in Jira,{page},90"),
        format!("2026-12-08,{story},me,Time not logged in Jira,{page},45"),
        "2026-12-08,,,me,Approved shop/pay#9: Show the total,,".to_string(),
    ];

    let expected = format!("{HEAD}{}\r\n", rows.join("\r\n"));
    assert_eq!(as_csv(full(), Detail::All), expected);
}

#[test]
fn time_of_one_day_is_one_row() {
    let facts = Facts {
        hours: vec![
            logged("PAY-1", "2026-12-08T10:00:00Z", 30),
            logged("PAY-1", "2026-12-07T10:00:00Z", 5),
            logged("PAY-1", "2026-12-08T14:00:00Z", 60),
        ],
        ..Facts::default()
    };

    let rows = "2026-12-07,PAY-1,,Time,,5\r\n2026-12-08,PAY-1,,Time,,90\r\n";
    let expected = format!("{HEAD_FOR_CLIENT}{rows}");
    assert_eq!(as_csv(facts, Detail::ForClient), expected);
}

/// It is in Jira or it isn't, so it is neither logged nor only here.
#[test]
fn time_that_got_lost_on_its_way_says_so() {
    let of = |source, minutes| Hours {
        source,
        ..logged("PAY-1", "2026-12-08T10:00:00Z", minutes)
    };
    let facts = |hours: Vec<Hours>| Facts {
        hours,
        ..Facts::default()
    };
    let both = || {
        facts(vec![
            of(HoursSource::Unclear, 60),
            of(HoursSource::Typed, 45),
            of(HoursSource::Unclear, 60),
        ])
    };
    let expected =
        "Time: 2h 45m (45m of it not logged in Jira, 2h of it unclear whether Jira has it)";
    assert!(as_markdown(both(), Detail::All).contains(expected));
    let table = as_csv(both(), Detail::All);
    assert!(
        table.contains(",\"Time, unclear whether Jira has it\","),
        "{table}"
    );
    assert!(table.ends_with(",120\r\n"), "{table}");
    for text in [
        as_markdown(both(), Detail::ForClient),
        as_csv(both(), Detail::ForClient),
    ] {
        assert!(!text.contains("unclear"), "{text}");
    }
    let only = as_markdown(facts(vec![of(HoursSource::Unclear, 60)]), Detail::All);
    assert!(
        only.contains("Time: 1h (1h of it unclear whether Jira has it)"),
        "{only}"
    );
}

#[test]
fn an_unread_source_is_in_both_exports() {
    let facts = || Facts {
        unread: vec![unread()],
        ..Facts::default()
    };
    for detail in [Detail::All, Detail::ForClient] {
        for text in [as_markdown(facts(), detail), as_csv(facts(), detail)] {
            assert!(text.contains("Reviews"), "{text}");
        }
        let text = as_markdown(facts(), detail);
        let nothing = "Nothing was found in what could be read.";
        assert!(text.contains(nothing), "{text}");
    }
}

#[test]
fn an_empty_page_says_so() {
    let text = as_markdown(Facts::default(), Detail::All);

    let expected = "# 2026-12-07 to 2026-12-09\n\nNothing was found.\n";
    assert_eq!(text, expected);
}

/// One page with a story of this title.
fn titled(title: &str) -> Facts {
    let commit = Done::Committed {
        repo: "shop/pay".into(),
        sha: Sha("abc".into()),
        title: title.into(),
    };
    Facts {
        stories: vec![story("PAY-1", title)],
        items: vec![item("2026-12-08T10:00:00Z", commit)],
        ..Facts::default()
    }
}

#[test]
fn a_title_can_not_run_in_a_spreadsheet() {
    for title in [
        "=1+1",
        "+1",
        "-1",
        "@now",
        " =1",
        "\t=1",
        "\r=1",
        "\u{ff1d}1",
        "\u{ff0b}1",
        "\u{ff0d}1",
        "\u{ff20}1",
        "\u{200b}=1",
    ] {
        let csv = as_csv(titled(title), Detail::All);
        let field = csv.lines().nth(1).and_then(|row| row.split(',').nth(2));
        let field = field.expect("a title");
        assert!(field.starts_with('\''), "{title:?} became {field:?}");
    }
    // Where a comma stands in numbers, a semicolon ends a field.
    let csv = as_csv(titled("a; =1"), Detail::All);
    assert!(csv.contains("\"a; '=1\""), "{csv}");
}

#[test]
fn a_harmless_title_stays_as_it_is() {
    let csv = as_csv(titled("Pay - by card = fast"), Detail::All);

    assert!(csv.contains(",Pay - by card = fast,"), "{csv}");
}

#[test]
fn a_title_can_not_break_a_row() {
    let csv = as_csv(titled("a,b\r\n\"c\"\nd"), Detail::All);

    let field = "\"a,b \"\"c\"\" d\"";
    let what = "\"Committed abc in shop/pay: a,b \"\"c\"\" d\"";
    let page = "https://example.atlassian.net/browse/PAY-1";
    let row = format!("2026-12-08,PAY-1,{field},me,{what},{page},\r\n");
    assert_eq!(csv, format!("{HEAD}{row}"));
}

/// What a reader makes of it: the text, and the kind of everything but plain paragraphs.
fn read(text: &str) -> (String, Vec<String>) {
    let mut shown = String::new();
    let mut kinds = Vec::new();
    // Other quotes and dashes change no form.
    let options = Options::all() - Options::ENABLE_SMART_PUNCTUATION;
    for event in Parser::new_ext(text, options) {
        match event {
            Event::Text(text) => shown.push_str(&text),
            Event::Start(Tag::Paragraph) | Event::End(_) => shown.push('\n'),
            Event::Start(Tag::Link { dest_url, .. }) => kinds.push(format!("link {dest_url}")),
            Event::Start(tag) => kinds.push(format!("{tag:?}")),
            other => kinds.push(format!("{other:?}")),
        }
    }
    (shown, kinds)
}

#[test]
fn a_title_can_not_change_the_form_of_markdown() {
    let (_, plain) = read(&as_markdown(titled("x"), Detail::All));
    for title in [
        "**a** _b_ __c__ ~~d~~ `e`",
        "[a](https://evil.example) ![b](https://evil.example/x.png) [c][d]",
        "<https://evil.example> <img src=x> <!-- a -->",
        "a\n\n# b\n- c\n\n1. d",
        "a ## {#b}",
        "a ##",
        "a #",
        "&lt;b&gt; &amp; &#35;",
        "a | b \\ c \\",
        "$a$ and $$b$$ and ^c^ and ~d~",
        "a[^1] and [[b]]",
    ] {
        let text = as_markdown(titled(title), Detail::All);
        let (shown, kinds) = read(&text);
        assert_eq!(kinds, plain, "{title:?} became:\n{text}");
        let line = title.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(shown.matches(&line).count(), 2, "{line:?} in:\n{shown}");
    }
}

#[test]
fn names_can_not_change_the_form_either() {
    let evil = "a](https://evil.example)\u{1b}[31m\n# b";
    let facts = Facts {
        stories: vec![StoryLine {
            key: key(evil),
            ..story("PAY-1", "x")
        }],
        items: vec![
            Item {
                story: Some(key(evil)),
                ..item("2026-12-08T10:00:00Z", moved(evil))
            },
            by(
                Who::Agent(evil.into()),
                item("2026-12-08T10:00:00Z", deployed(&[evil])),
            ),
            by(
                Who::With(evil.into()),
                item("2026-12-08T10:00:00Z", moved("Done")),
            ),
        ],
        agent_time: vec![AgentTime {
            agent: evil.into(),
            ..ran("2026-12-08T10:00:00Z", 60)
        }],
        unread: vec![Unread {
            place: Some(evil.into()),
            why: evil.into(),
            ..unread()
        }],
        ..Facts::default()
    };

    let text = as_markdown(facts.clone(), Detail::All);
    let (_, kinds) = read(&text);
    let links = kinds.iter().filter(|kind| kind.starts_with("link"));
    let own = "link https://example.atlassian.net/browse/PAY-1";
    assert_eq!(links.collect::<Vec<_>>(), [own], "{text}");
    let headings = kinds.iter().filter(|kind| kind.starts_with("Heading"));
    // The page, the known story and the one without a line of its own.
    assert_eq!(headings.count(), 3, "{text}");
    let csv = as_csv(facts, Detail::All);
    for text in [text, csv] {
        assert!(!text.contains('\u{1b}'), "{text:?}");
    }
}

#[test]
fn an_odd_link_is_only_text() {
    for link in [
        "http://example.com",
        "javascript:alert(1)",
        "https://",
        "https://example.com/a b",
        "https://example.com/a)b",
        "https://example.com/a\nb",
        "https://example.com/\u{202e}a",
        "=1+1",
    ] {
        let facts = Facts {
            stories: vec![StoryLine {
                link: Some(link.into()),
                ..story("PAY-1", "x")
            }],
            items: vec![Item {
                link: Some(link.into()),
                ..item("2026-12-08T10:00:00Z", moved("Done"))
            }],
            ..Facts::default()
        };
        let text = as_markdown(facts.clone(), Detail::All);
        assert!(!text.contains("]("), "{link:?} in:\n{text}");
        let csv = as_csv(facts, Detail::All);
        assert_eq!(
            csv,
            format!("{HEAD}2026-12-08,PAY-1,x,me,Moved to Done,,\r\n")
        );
    }
}

#[test]
fn every_deed_has_its_words() {
    let title = "Show the total";
    for (done, all, client) in [
        (
            reviewed(7, Verdict::Approved),
            "Approved shop/pay#7",
            "Approved a pull request",
        ),
        (
            reviewed(7, Verdict::ChangesRequested),
            "Asked for changes in shop/pay#7",
            "Asked for changes in a pull request",
        ),
        (
            reviewed(7, Verdict::Commented),
            "Reviewed shop/pay#7",
            "Reviewed a pull request",
        ),
        (
            reviewed(7, Verdict::Dismissed),
            "Reviewed shop/pay#7",
            "Reviewed a pull request",
        ),
    ] {
        for (detail, words) in [(Detail::All, all), (Detail::ForClient, client)] {
            let facts = items(vec![item("2026-12-08T10:00:00Z", done.clone())]);
            let text = as_markdown(facts, detail);
            let line = format!("- 2026-12-08: {words}: {title}\n");
            assert!(text.contains(&line), "{line} is not in:\n{text}");
        }
    }
}

#[test]
fn a_client_sees_no_story_on_which_only_an_agent_ran() {
    let facts = Facts {
        agent_time: vec![ran("2026-12-08T10:00:00Z", 60)],
        ..Facts::default()
    };

    let text = as_markdown(facts.clone(), Detail::ForClient);
    let expected = "# 2026-12-07 to 2026-12-09\n\nNothing was found.\n";
    assert_eq!(text, expected);
    assert_eq!(as_csv(facts.clone(), Detail::ForClient), HEAD_FOR_CLIENT);
    assert!(as_markdown(facts, Detail::All).contains("claude ran for 1m"));
}

#[test]
fn quotes_alone_are_written_as_the_format_wants() {
    let csv = as_csv(titled("a \"b\""), Detail::All);

    assert!(csv.contains(",\"a \"\"b\"\"\","), "{csv}");
}

#[test]
fn a_title_without_text_leaves_no_colon() {
    let text = as_markdown(titled(" \n"), Detail::All);

    let story = "## [PAY-1](https://example.atlassian.net/browse/PAY-1)\n";
    assert!(text.contains(story), "{text}");
    assert!(text.ends_with("Committed abc in shop/pay\n"), "{text}");
}

#[test]
fn a_short_run_is_not_zero_minutes() {
    let facts = Facts {
        agent_time: vec![ran("2026-12-08T10:00:00Z", 59)],
        ..Facts::default()
    };

    let text = as_markdown(facts, Detail::All);
    let words = "claude ran for less than a minute, which is no time of work";
    assert!(text.contains(words), "{text}");
}

/// Each cell as a spreadsheet reads it that splits at semicolons.
fn cells(row: &str) -> Vec<String> {
    let mut cells = vec![String::new()];
    let mut is_quoted = false;
    let mut is_start = true;
    let mut signs = row.chars().peekable();
    while let Some(c) = signs.next() {
        let was_start = std::mem::take(&mut is_start);
        let cell = cells.last_mut().expect("a cell");
        match c {
            '"' if was_start => is_quoted = true,
            '"' if is_quoted && signs.next_if_eq(&'"').is_some() => cell.push('"'),
            '"' if is_quoted => is_quoted = false,
            ';' if !is_quoted => {
                cells.push(String::new());
                is_start = true;
            }
            _ => cell.push(c),
        }
    }
    cells
}

#[test]
fn no_part_of_a_title_can_run_where_semicolons_split() {
    let check = |title: &str| {
        let csv = as_csv(titled(title), Detail::All);
        for row in csv.lines() {
            for cell in cells(row) {
                let start = cell.trim_start().chars().next();
                let is_formula = start.is_some_and(|c| "=+-@".contains(c));
                assert!(!is_formula, "{title:?} gives the cell {cell:?} in:\n{csv}");
            }
        }
    };
    for title in [
        "a;\"=1+1;b",
        "a;\"=1",
        "a; \"=1",
        "a;\"\"=1",
        "a;\" \"+1",
        "\"=1;\"-1",
    ] {
        check(title);
    }
    let mut random = fastrand::Rng::with_seed(7);
    for _ in 0..5000 {
        let signs = ['a', ';', '"', '=', '-', ' ', ',', '\''];
        let length = random.usize(1..9);
        let title: String = (0..length).filter_map(|_| random.choice(signs)).collect();
        check(&title);
    }
}

#[test]
fn a_title_calls_nobody_and_closes_nothing_on_github() {
    for (title, expected) in [
        ("Thanks @anna and @shop/pay", "Thanks @ anna and @ shop/pay"),
        ("Ask a@evil.example", "Ask a@ evil.example"),
        ("See https://evil.example/x", "See https\\://evil.example/x"),
        ("See WWW.evil.example", "See WWW\\.evil.example"),
        ("Fixes #12", "Fixes \\# 12"),
        ("Pay @ 9: a.b", "Pay @ 9: a.b"),
    ] {
        let text = as_markdown(titled(title), Detail::All);
        assert_eq!(text.matches(expected).count(), 2, "{title:?} in:\n{text}");
    }
}

#[test]
fn the_name_of_a_repo_makes_no_title_close_an_issue() {
    let done = Done::Committed {
        repo: "shop/fix".into(),
        sha: Sha("abc".into()),
        title: "#12 is done".into(),
    };
    let facts = items(vec![item("2026-12-08T10:00:00Z", done)]);

    let text = as_markdown(facts, Detail::All);

    assert!(text.contains("in shop/fix: \\# 12 is done"), "{text}");
}

#[test]
fn a_name_at_the_start_of_an_entry_begins_no_list() {
    let deed = |name: &str| {
        let deed = item("2026-12-08T10:00:00Z", moved("Done"));
        items(vec![by(Who::Agent(name.into()), deed)])
    };
    let of_the_day = |facts| {
        let pages = report(facts).pages(&zone(), Date::MAX);
        markdown(&pages[2], Detail::All, &zone())
    };
    let (_, plain) = read(&of_the_day(deed("x")));
    for name in ["1. x", "12) x", "- x", "+ x", "* x", "# x", "> x", "[ ] x"] {
        let text = of_the_day(deed(name));
        let (shown, kinds) = read(&text);
        assert_eq!(kinds, plain, "{name:?} became:\n{text}");
        assert!(shown.contains(name), "{name:?} is not in:\n{shown}");
    }
}

#[test]
fn a_client_only_sees_what_kind_of_thing_is_missing() {
    let again = Unread {
        place: Some("shop/web".into()),
        ..unread()
    };
    let facts = Facts {
        unread: vec![unread(), again],
        ..Facts::default()
    };

    let text = as_markdown(facts.clone(), Detail::ForClient);
    let expected = "Not everything could be read:\n\n- Reviews\n\nNothing was found";
    assert!(text.contains(expected), "{text}");
    let csv = as_csv(facts, Detail::ForClient);
    assert_eq!(csv, format!("{HEAD_FOR_CLIENT},,,Not read: Reviews,,\r\n"));
}

#[test]
fn a_gap_that_is_only_about_agents_is_not_for_a_client() {
    for what in [Missing::WhoDidIt, Missing::RunningTime] {
        let text = as_markdown(missing(what), Detail::ForClient);
        assert!(text.ends_with("\n\nNothing was found.\n"), "{text}");
        assert!(!text.contains("Not everything"), "{text}");
        let csv = as_csv(missing(what), Detail::ForClient);
        assert_eq!(csv, HEAD_FOR_CLIENT);
        let text = as_markdown(missing(what), Detail::All);
        assert!(text.contains("in shop/pay: GitHub gave"), "{text}");
    }
}
