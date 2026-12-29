use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use super::*;

fn slide() -> Slide {
    Slide {
        for_whom: "customers without cash".into(),
        details: vec!["All cards work".into(), "A refund takes a day".into()],
        show: "Pay with a test card\nRefund it".into(),
        prs: vec![PrLine {
            pr: PrId {
                repo: "shop/pay".into(),
                number: 7,
            },
            link: Some("https://github.com/shop/pay/pull/7".into()),
        }],
        by_agent: true,
        ..Slide::of(&done("PAY-1", "Pay by card"))
    }
}

fn full() -> Deck {
    Deck {
        title: "Sprint 12".into(),
        goal: Some("Customers pay without cash".into()),
        slides: vec![slide()],
        also: vec![line("PAY-2", "Print a bill")],
        next: vec![line("PAY-3", "Pay by phone")],
        unknown: Vec::new(),
        dropped: Vec::new(),
        unread: Vec::new(),
    }
}

fn written(deck: &Deck) -> String {
    deck.markdown(AgentsOnSlides::LeftOut)
}

fn with(change: impl FnOnce(&mut Slide)) -> String {
    let mut deck = full();
    change(&mut deck.slides[0]);
    written(&deck)
}

/// What a reader shows of each heading, and of all other text.
fn read(markdown: &str) -> (Vec<String>, Vec<String>) {
    let (mut headings, mut texts) = (Vec::new(), Vec::new());
    let mut is_heading = false;
    let mut text = String::new();
    for event in Parser::new_ext(markdown, Options::all()) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                assert_eq!(level, HeadingLevel::H1);
                is_heading = true;
            }
            Event::Text(part) | Event::Code(part) => text.push_str(&part),
            Event::SoftBreak => text.push('\n'),
            Event::End(TagEnd::Heading(_) | TagEnd::Paragraph | TagEnd::Item) => {
                let to = if is_heading {
                    &mut headings
                } else {
                    &mut texts
                };
                to.push(std::mem::take(&mut text));
                is_heading = false;
            }
            _ => {}
        }
    }
    (headings, texts)
}

#[test]
fn slides_are_written_as_pandoc_reads_them() {
    let expected = "\
# Sprint 12

Customers pay without cash

- Pay by card

# Pay by card

For customers without cash

- All cards work
- A refund takes a day

::: notes

Show live:

- Pay with a test card
- Refund it

Story: [PAY-1](https://shop.example/browse/PAY-1)

Pull request: [shop/pay#7](https://github.com/shop/pay/pull/7)

:::

# What else was done, and what comes next

:::::: columns

::::: column

Also done:

- Print a bill (PAY-2)

:::::

::::: column

Next:

- Pay by phone (PAY-3)

:::::

::::::

::: notes

Also done:

- [PAY-2](https://shop.example/browse/PAY-2): Print a bill

Next:

- [PAY-3](https://shop.example/browse/PAY-3): Pay by phone

:::
";
    assert_eq!(written(&full()), expected);
}

#[test]
fn agents_are_named_only_if_wanted() {
    let mut deck = full();
    assert!(!written(&deck).to_lowercase().contains("agent"));
    let named = deck.markdown(AgentsOnSlides::Named);
    assert!(
        named.contains("\n\nBuilt with a coding agent\n\n"),
        "{named}"
    );
    deck.slides[0].by_agent = false;
    assert_eq!(deck.markdown(AgentsOnSlides::Named), written(&deck));
}

fn gap(what: Missing) -> Unread {
    Unread {
        what,
        place: Some("Claude's log".into()),
        why: "The log says: start claude.".into(),
    }
}

/// These notes go along with the slides.
#[test]
fn a_gap_does_not_name_agents_either() {
    let about_agents = vec![gap(Missing::WhoDidIt), gap(Missing::RunningTime)];
    let mut deck = full();
    deck.unread = about_agents.clone();
    assert_eq!(written(&deck), written(&full()));

    let mut others = about_agents;
    others.extend([gap(Missing::Something), gap(Missing::Stories)]);
    // Two places can lack the same.
    others.push(gap(Missing::Stories));
    deck.unread = others;
    let markdown = written(&deck);
    let expected = "Not everything could be read:\n\n- Some of the work\n- Stories\n\n:::\n";
    assert!(markdown.ends_with(expected), "{markdown}");

    let named = deck.markdown(AgentsOnSlides::Named);
    let expected = "\
Not everything could be read:

- What was done by agents and what by you in Claude's log: The log says: start claude.
- Some of the work in Claude's log: The log says: start claude.
- Stories in Claude's log: The log says: start claude.

:::
";
    assert!(named.ends_with(expected), "{named}");
}

/// Such as the logged time, which no slide shows.
#[test]
fn only_gaps_in_what_the_slides_show_are_named() {
    let mut deck = full();
    deck.also.clear();
    deck.next.clear();
    let without = written(&deck);
    for what in [
        Missing::Moves,
        Missing::Commits,
        Missing::Reviews,
        Missing::Answers,
        Missing::Deployments,
        Missing::Hours,
        Missing::RunningTime,
    ] {
        deck.unread = vec![gap(what)];
        assert_eq!(written(&deck), without, "{what:?}");
        let named = deck.markdown(AgentsOnSlides::Named);
        assert!(!named.contains("could be read"), "{named}");
    }
    for what in [Missing::Stories, Missing::PullRequests, Missing::Something] {
        deck.unread = vec![gap(what)];
        assert!(written(&deck).contains("\n\nNot everything could be read.\n"));
    }
    deck.unread = vec![gap(Missing::WhoDidIt)];
    assert_eq!(written(&deck), without);
    let named = deck.markdown(AgentsOnSlides::Named);
    assert!(named.contains("\n\nNot everything could be read.\n"));
}

/// pandoc puts pictures into the file, wherever they are.
#[test]
fn no_text_from_outside_is_more_than_text() {
    let bad = "![x](/some/file)\n\n[y](https://b.example)\n# z";
    let clean = "![x](/some/file) [y](https://b.example) # z";
    let story = |title: Option<&str>| StoryLine {
        key: StoryKey(bad.into()),
        title: title.map(Into::into),
        link: None,
    };
    let mut slide = slide();
    slide.story = story(Some(bad));
    slide.better = String::new();
    slide.for_whom = bad.into();
    slide.details = vec![bad.into()];
    slide.show = "Pay".into();
    slide.prs[0].pr.repo = bad.into();
    slide.prs[0].link = None;
    let deck = Deck {
        title: bad.into(),
        goal: Some(bad.into()),
        slides: vec![slide],
        also: vec![story(Some(bad))],
        next: vec![story(None)],
        unknown: vec![story(Some(bad))],
        dropped: Vec::new(),
        unread: vec![Unread {
            what: Missing::Stories,
            place: Some(bad.into()),
            why: bad.into(),
        }],
    };
    let markdown = deck.markdown(AgentsOnSlides::Named);
    for event in Parser::new_ext(&markdown, Options::all()) {
        let is_more = matches!(event, Event::Start(Tag::Image { .. } | Tag::Link { .. }));
        assert!(!is_more, "{event:?}\n{markdown}");
    }
    let (headings, texts) = read(&markdown);
    let last = "What else was done, and what comes next";
    assert_eq!(headings, [clean, clean, last], "{markdown}");
    let expected = [
        clean.to_string(),
        format!("For {clean}"),
        clean.to_string(),
        format!("Story: {clean}"),
        format!("Pull request: {clean}#7"),
        format!("![x](/some/file… ({clean})"),
        format!("{clean}: {clean}"),
        format!("Stories in {clean}: {clean}"),
    ];
    for text in expected {
        let is_there = texts.iter().any(|other| other.starts_with(&text));
        assert!(is_there, "{text}\n{markdown}");
    }
}

#[test]
fn a_title_can_not_start_a_new_slide() {
    for title in [
        "One\n# Two",
        "One\n\n---\n\nTwo",
        "One\r# Two",
        "One\u{2028}# Two",
    ] {
        let markdown = with(|slide| slide.for_whom = title.into());
        assert_eq!(read(&markdown).0.len(), 3, "{markdown}");
        let mut deck = full();
        deck.title = title.into();
        deck.goal = Some(title.into());
        deck.also[0].title = Some(title.into());
        deck.slides[0].details = vec![title.into()];
        let markdown = written(&deck);
        assert_eq!(read(&markdown).0.len(), 3, "{markdown}");
    }
}

#[test]
fn a_title_can_not_end_the_notes() {
    let mut deck = full();
    let bad = "x\n:::\n:::::: columns\n# y";
    deck.slides[0].better = bad.into();
    deck.slides[0].show = bad.into();
    deck.slides[0].details = vec![bad.into(), ":::".into()];
    deck.slides[0].for_whom = ":::".into();
    deck.also[0].title = Some(":::".into());
    deck.goal = Some("::: notes".into());
    let fences = |text: &str| {
        let lines = text.lines().map(ToString::to_string);
        lines
            .filter(|line| line.trim_start().starts_with(":::"))
            .collect::<Vec<_>>()
    };
    assert_eq!(fences(&written(&deck)), fences(&written(&full())));
}

#[test]
fn a_text_reads_as_it_was_written() {
    let texts = [
        "# not a title #",
        "Learn C# and F#",
        "- no entry",
        "+ no entry",
        "* no entry",
        "1. no number",
        "2026)",
        "(iv) no number",
        "a) no number",
        ": no definition",
        "snake_case and _this_ and *that* and `code`",
        "Use --demo or --- or -",
        "[a](https://b.example) ![c](d.png) <b>e</b> &amp; &lt;",
        "$x$ H~2~O 2^10^ ~~old~~ {.big} | a | b |",
        r"C:\new\*",
        "=====",
        "somebody@shop.example and @somebody",
        "Done. Now (really) 1.5 times as fast.",
        "a[^1] \\",
    ];
    for text in texts {
        let mut deck = full();
        deck.title = text.into();
        deck.goal = Some(text.into());
        deck.slides[0].details = vec![text.into()];
        deck.slides[0].show = text.into();
        let markdown = written(&deck);
        let (headings, others) = read(&markdown);
        assert_eq!(headings[0], text, "{markdown}");
        let same = others.iter().filter(|other| *other == text).count();
        assert_eq!(same, 3, "{text}\n{markdown}");
    }
}

/// `pulldown_cmark` doesn't know these, but pandoc does.
#[test]
fn signs_that_only_pandoc_knows_are_escaped() {
    let start = |text: &str| {
        let markdown = with(|slide| slide.for_whom = text.into());
        let (_, rest) = markdown.split_once("\n\nFor ").expect("for whom");
        let mut deck = full();
        deck.goal = Some(text.into());
        let goal = written(&deck);
        let goal = goal.lines().nth(2).expect("a goal").to_string();
        (rest.lines().next().expect("a line").to_string(), goal)
    };
    let cases = [
        // Lists.
        ("(iv) x", r"(iv\) x"),
        ("B) x", r"B\) x"),
        ("i. x", r"i\. x"),
        ("(12) x", r"(12\) x"),
        ("#. x", r"\#. x"),
        ("(#) x", r"(#\) x"),
        // One long dash instead of two short ones.
        ("--demo", r"\-\-demo"),
        ("Use --demo", r"Use \-\-demo"),
        // Boxes to tick.
        ("[ ] todo", r"\[ \]&#32;todo"),
        ("[x] done it", r"\[x\]&#32;done it"),
        ("[X] done", r"\[X\]&#32;done"),
        ("a [x] b", r"a \[x\] b"),
        // The end of a title.
        ("Learn C#", r"Learn C\#"),
        ("Learn C# now", "Learn C# now"),
        // The names of sources.
        ("@x", r"\@x"),
        // Definitions and the end of notes.
        (":x", r"\:x"),
        ("Done. x", "Done. x"),
        ("e.g. x", "e.g. x"),
        ("a-b: c", "a-b: c"),
    ];
    for (text, expected) in cases {
        assert_eq!(start(text).1, expected);
    }
    // Within a line, nothing starts there.
    assert_eq!(start("i. x").0, "i. x");
}

#[test]
fn only_harmless_addresses_become_links() {
    let mut deck = full();
    let bad = "https://a.example/x) [y](https://b.example";
    deck.slides[0].story.link = Some(bad.into());
    deck.slides[0].prs[0].link = Some("javascript:alert(1)".into());
    deck.also[0].link = Some(bad.into());
    deck.next[0].link = None;
    let markdown = written(&deck);
    assert!(!markdown.contains("]("), "{markdown}");
    assert!(markdown.contains("\nStory: PAY-1\n"));
    assert!(markdown.contains("\nPull request: shop/pay#7\n"));
}

#[test]
fn a_picture_stands_beside_the_text() {
    let markdown = with(|slide| slide.picture = Some("shots/my shop.png".into()));
    let expected = "\
# Pay by card

:::::: columns

::::: column

For customers without cash

- All cards work
- A refund takes a day

:::::

::::: column

![](shots/my%20shop.png)

:::::

::::::

::: notes
";
    assert!(markdown.contains(expected), "{markdown}");
    for nothing in ["", "  "] {
        let markdown = with(|slide| slide.picture = Some(nothing.into()));
        assert_eq!(markdown, written(&full()));
    }
}

/// pandoc fetches what looks like an address.
#[test]
fn a_picture_is_only_ever_a_file() {
    let of = |path: &str| {
        let markdown = with(|slide| slide.picture = Some(path.into()));
        let (_, rest) = markdown.split_once("![](").expect("a picture");
        rest.lines().next().expect("a line").to_string()
    };
    assert_eq!(of("https://a.example/x.png"), "https%3A//a.example/x.png)");
    assert_eq!(of("//a.example/x.png"), "/a.example/x.png)");
    assert_eq!(of("a.png) ![](b.png"), "a.png%29%20%21%5B%5D%28b.png)");
    assert_eq!(of("50% ü#1?.png"), "50%25%20%C3%BC%231%3F.png)");
    assert_eq!(of("a\n# b"), "a%0A%23%20b)");
}

#[test]
fn a_slide_without_texts_still_has_a_title() {
    let markdown = with(|slide| {
        slide.better = "\n \n".into();
        slide.for_whom = " ".into();
        slide.details = vec![" ".into()];
        slide.show = "\n".into();
        slide.prs.clear();
        slide.story.title = None;
    });
    let expected = "\
# PAY-1

::: notes

Story: [PAY-1](https://shop.example/browse/PAY-1)

:::
";
    assert!(markdown.contains(expected), "{markdown}");
}

#[test]
fn the_first_line_is_the_title_and_the_rest_stands_below() {
    let markdown = with(|slide| slide.better = "\nPay by card\n\nIn all shops\nSince May".into());
    let below = "\n# Pay by card\n\nIn all shops\n\nSince May\n\nFor customers";
    assert!(markdown.contains(below), "{markdown}");
}

#[test]
fn a_story_without_a_title_is_named_by_its_key() {
    for title in [None, Some(" ".to_string())] {
        let mut deck = full();
        deck.also[0].title = title;
        let markdown = written(&deck);
        assert!(markdown.contains("\n- PAY-2\n"), "{markdown}");
        let link = "\n- [PAY-2](https://shop.example/browse/PAY-2)\n";
        assert!(markdown.contains(link), "{markdown}");
    }
}

#[test]
fn several_pull_requests_are_all_named() {
    let markdown = with(|slide| {
        let mut other = slide.prs[0].clone();
        other.pr.number = 8;
        other.link = None;
        slide.prs.push(other);
    });
    let prs = "Pull requests: [shop/pay#7](https://github.com/shop/pay/pull/7), shop/pay#8\n";
    assert!(markdown.contains(prs), "{markdown}");
}

#[test]
fn long_lists_are_cut_on_the_last_slide_but_not_in_its_notes() {
    let mut deck = full();
    let lines = |from: u32, to: u32| (from..=to).map(|at| line(&format!("PAY-{at}"), "Bill"));
    deck.also = lines(10, 17).collect();
    deck.next = lines(20, 25).collect();
    let markdown = written(&deck);
    let (_, last) = markdown.split_once("# What else").expect("the last slide");
    let (slide, notes) = last.split_once("::: notes").expect("notes");
    assert!(slide.contains("- Bill (PAY-15)\n- and 2 more\n"), "{slide}");
    assert!(!slide.contains("PAY-16"));
    assert!(slide.contains("- Bill (PAY-25)\n\n"), "{slide}");
    assert_eq!(slide.matches("more").count(), 1);
    assert_eq!(notes.matches("Bill").count(), 14);
}

#[test]
fn the_last_slide_promises_only_what_is_on_it() {
    let heading = |also: bool, next: bool| {
        let mut deck = full();
        if !also {
            deck.also.clear();
        }
        if !next {
            deck.next.clear();
        }
        read(&written(&deck)).0.get(2).cloned()
    };
    let both = "What else was done, and what comes next";
    assert_eq!(heading(true, true).as_deref(), Some(both));
    assert_eq!(heading(true, false).as_deref(), Some("What else was done"));
    assert_eq!(heading(false, true).as_deref(), Some("What comes next"));
    assert_eq!(heading(false, false), None);
}

#[test]
fn a_sprint_without_finished_stories_says_so() {
    let mut deck = full();
    deck.slides.clear();
    let markdown = written(&deck);
    // Something was finished, only without a slide.
    assert!(!markdown.contains("No "), "{markdown}");
    deck.also.clear();
    let markdown = written(&deck);
    assert!(
        markdown.contains("\n\nNo story was finished.\n\nNext:\n"),
        "{markdown}"
    );
    deck.next.clear();
    let markdown = written(&deck);
    let slide = "# What was done\n\nNo story was finished.\n";
    assert!(markdown.ends_with(slide), "{markdown}");
}

#[test]
fn what_is_not_known_is_in_the_notes() {
    let mut deck = full();
    deck.unknown = vec![line("PAY-4", "Pay by post")];
    deck.unread = vec![Unread {
        place: Some("shop/pay".into()),
        ..unread_stories()
    }];
    let markdown = deck.markdown(AgentsOnSlides::Named);
    let expected = "\
Not counted as finished:

- [PAY-4](https://shop.example/browse/PAY-4): Pay by post

Not everything could be read:

- Stories in shop/pay: Jira didn't answer.

:::
";
    assert!(markdown.ends_with(expected), "{markdown}");
}

/// The reason names no agent.
#[test]
fn why_a_story_does_not_count_is_told_without_agents_too() {
    let mut deck = full();
    deck.unknown = vec![line("PAY-4", "Pay by post")];
    deck.unread = vec![Unread {
        what: Missing::Finished,
        place: None,
        why: "Only after the end of the sprint, somebody finished PAY-4.".into(),
    }];
    let why = "- Whether stories are finished: Only after the end of the sprint, somebody \
        finished PAY-4.";
    for agents in [AgentsOnSlides::Named, AgentsOnSlides::LeftOut] {
        let markdown = deck.markdown(agents);
        assert!(markdown.contains(why), "{markdown}");
    }
}

#[test]
fn nothing_found_is_not_nothing_finished_if_something_was_not_read() {
    let mut deck = full();
    deck.slides.clear();
    deck.also.clear();
    deck.next.clear();
    deck.unknown = vec![line("PAY-4", "Pay by post")];
    let slide =
        "# What was done\n\nNo finished story was found in what could be read.\n\n::: notes";
    let unknown = written(&deck);
    assert!(unknown.contains(slide), "{unknown}");
    deck.unknown.clear();
    deck.unread = vec![unread_stories()];
    let unread = written(&deck);
    assert!(unread.contains(slide), "{unread}");
}

/// Else the slides would look complete.
#[test]
fn a_gap_alone_gets_a_last_slide_too() {
    let mut deck = full();
    deck.also.clear();
    deck.next.clear();
    deck.unknown = vec![line("PAY-4", "Pay by post")];
    assert!(written(&deck).contains("\n\nNot everything could be read.\n\n::: notes"));
    deck.unknown.clear();
    deck.unread = vec![unread_stories()];
    let markdown = written(&deck);
    let slide = "# What else was done, and what comes next\n\nNot everything could be read.\n";
    assert!(markdown.contains(slide), "{markdown}");
    assert!(markdown.contains("\n\n- Stories\n"));
}

#[test]
fn slides_have_a_title_without_a_name_and_a_goal() {
    let mut deck = full();
    deck.title = " ".into();
    deck.goal = Some("\n".into());
    assert!(written(&deck).starts_with("# Demo\n\n- Pay by card\n\n# Pay by card\n"));
}

const LONG: &str = "Customers pay with the card of any bank in every country and get their receipt \
                    by email within a minute";

fn criterion(at: usize) -> String {
    format!("{at}: {}", ["wonderful"; 11].join(" "))
}

/// The slide and its notes.
fn first_story(deck: &Deck) -> (String, String) {
    let markdown = deck.markdown(AgentsOnSlides::Named);
    let slides: Vec<_> = markdown.split("\n# ").collect();
    let (slide, notes) = slides[1].split_once("::: notes").expect("notes");
    (slide.into(), notes.into())
}

#[test]
fn what_does_not_fit_on_a_slide_is_whole_in_the_notes() {
    let mut deck = full();
    let slide = &mut deck.slides[0];
    slide.details = (1..=5).map(criterion).collect();
    let (shown, notes) = first_story(&deck);
    // Two lines are taken by the others.
    assert!(
        shown.contains(&format!("- {}\n- and 4 more\n", criterion(1))),
        "{shown}"
    );
    assert!(
        shown.ends_with("\n\nBuilt with a coding agent\n\n"),
        "{shown}"
    );
    let rest: Vec<_> = (2..=5).map(|at| format!("- {}", criterion(at))).collect();
    let rest = format!("Not whole on the slide:\n\n{}\n\n:::", rest.join("\n"));
    assert!(notes.contains(&rest), "{notes}");

    // One of which only the start fits.
    let long = ["wonderful"; 60].join(" ");
    deck.slides[0].details = vec![long.clone()];
    let (shown, notes) = first_story(&deck);
    assert!(shown.contains(" wonderful…\n"), "{shown}");
    assert!(notes.contains(&format!("\n- {long}\n")), "{notes}");

    // The speaker reads them there already.
    deck.slides[0].show = deck.slides[0].details.join("\n");
    let (_, notes) = first_story(&deck);
    assert!(!notes.contains("Not whole"), "{notes}");
}

/// Long words leave gaps, so counting letters isn't enough.
#[test]
fn a_title_takes_two_lines_at_most() {
    let title = |text: &str| {
        let markdown = with(|slide| slide.better = text.into());
        let shown = read(&markdown).0[1].clone();
        let whole = format!("Not whole on the slide:\n\n- {text}\n");
        assert_eq!(markdown.contains(&whole), shown != text, "{markdown}");
        shown
    };
    for fits in [
        "Zahlungen im Geschäftskundenkonto und Benachrichtigungen",
        "Customers pay with the card of any bank in every country",
    ] {
        assert_eq!(title(fits), fits);
    }
    assert_eq!(
        title("Kreditkartenabrechnungen in Fremdwährungsumrechnungen für Geschäftskunden"),
        "Kreditkartenabrechnungen in Fremdwährungsumrechnungen für…"
    );
    // Twice as wide, and without spaces.
    assert_eq!(title(&"字".repeat(37)), "字".repeat(35) + "…");
    let start = title(&format!("iPhone {}", "字".repeat(40)));
    assert!(start.starts_with("iPhone 字字字字字字字字字字"), "{start}");
}

/// Else nobody who looks at the slide knows how many there are.
#[test]
fn the_number_of_criteria_that_are_not_shown_is_true() {
    let mut story = done("PAY-1", "Pay by card");
    story.criteria = (1..=9).map(criterion).collect();
    let mut deck = full();
    deck.slides = vec![Slide::of(&story)];
    let (shown, _) = first_story(&deck);
    let expected = format!("- {}\n- and 7 more\n", criterion(2));
    assert!(shown.contains(&expected), "{shown}");
}

#[test]
fn beside_a_picture_is_less_room() {
    let mut deck = full();
    let details: Vec<String> = (1..=5)
        .map(|at| format!("Card {at} works in all shops"))
        .collect();
    deck.slides[0].details = details;
    let (whole, _) = first_story(&deck);
    assert!(!whole.contains("more"), "{whole}");
    deck.slides[0].picture = Some("shop.png".into());
    let (half, notes) = first_story(&deck);
    assert!(
        half.contains("- Card 1 works in all shops\n- and 4 more\n"),
        "{half}"
    );
    assert!(notes.contains("- Card 2 works in all shops\n"), "{notes}");
}

#[test]
fn words_of_the_user_that_do_not_fit_are_in_the_notes_too() {
    let mut deck = full();
    let slide = &mut deck.slides[0];
    slide.better = format!("{LONG}\n{LONG}, {LONG}, {LONG}\nOne more line");
    slide.for_whom = LONG.into();
    let (shown, notes) = first_story(&deck);
    let title = "Customers pay with the card of any bank in every country and get their…\n";
    assert!(shown.starts_with(title), "{shown}");
    let for_whom = "\n\nFor Customers pay with the card of any bank in every country and get their receipt by email…\n";
    assert!(shown.contains(for_whom), "{shown}");
    assert!(shown.contains(&format!("\n\n{LONG}, Customers")), "{shown}");
    assert!(!shown.contains("One more line"), "{shown}");
    // Nothing of the list is there, so there is nothing to add to.
    assert!(!shown.contains("and 2 more"), "{shown}");
    for text in [
        format!("- {LONG}\n"),
        format!("- For {LONG}\n"),
        format!("- {LONG}, {LONG}, {LONG}\n"),
        "- One more line\n".into(),
        "- All cards work\n".into(),
    ] {
        assert!(notes.contains(&text), "{text}\n{notes}");
    }
}

#[test]
fn the_first_slide_lists_the_stories() {
    let mut deck = full();
    deck.goal = Some(format!("{LONG}, {LONG}"));
    let mut other = slide();
    other.better = LONG.into();
    let short = slide();
    deck.slides = vec![short.clone(), other, short.clone(), short.clone(), short];
    let expected = format!(
        "\
# Sprint 12

Customers pay with the card of any bank in every country and get their receipt by email within a…

- Pay by card
- Customers pay with the card of any bank in…
- Pay by card
- Pay by card
- Pay by card

::: notes

Not whole on the slide:

- {LONG}, {LONG}

All stories:

- Pay by card
- {LONG}
- Pay by card
- Pay by card
- Pay by card

:::

# Pay by card
"
    );
    let markdown = written(&deck);
    assert!(markdown.starts_with(&expected), "{markdown}");
}

#[test]
fn stories_that_the_first_slide_lacks_are_in_its_notes() {
    let mut deck = full();
    let notes = |deck: &Deck| {
        let markdown = written(deck);
        let (_, notes) = markdown.split_once("All stories:").unwrap_or_default();
        notes.split(":::").next().unwrap_or_default().to_string()
    };
    deck.goal = None;
    deck.slides = vec![slide(); 7];
    assert_eq!(notes(&deck).matches("- Pay by card\n").count(), 0);
    deck.slides.push(slide());
    assert_eq!(notes(&deck).matches("- Pay by card\n").count(), 8);
}

#[test]
fn what_stands_above_a_list_takes_room_from_it() {
    let mut deck = full();
    let entries = |deck: &Deck| written(deck).matches("\n- Bill (").count();
    deck.also = (1..=8)
        .map(|at| line(&format!("PAY-{at}"), "Bill"))
        .collect();
    deck.next.clear();
    assert_eq!(entries(&deck), 5);
    // Now there is also the sentence that nothing was finished.
    std::mem::swap(&mut deck.also, &mut deck.next);
    deck.slides.clear();
    assert_eq!(entries(&deck), 4);
}

#[test]
fn a_long_title_on_the_last_slide_keeps_its_key() {
    let mut deck = full();
    deck.next.clear();
    deck.also = vec![line("PAY-2", LONG)];
    let markdown = written(&deck);
    let entry = "\n\nAlso done:\n\n- Customers pay with the card of any… (PAY-2)\n\n::: notes";
    assert!(markdown.contains(entry), "{markdown}");
    assert!(markdown.contains(&format!(": {LONG}\n")), "{markdown}");

    deck.also = vec![line(&"shop/payments-of-all-shops#1234".repeat(2), LONG)];
    let markdown = written(&deck);
    assert!(markdown.contains("\n- Customers pay… (shop/"), "{markdown}");
}
