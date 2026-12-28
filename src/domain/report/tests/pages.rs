use super::*;

/// The day of each page that has something, with how much.
fn filled(facts: Facts) -> Vec<(Date, usize)> {
    let pages = report(facts).pages(&zone(), Date::MAX).into_iter();
    let of_days = pages.filter_map(|page| match page.span {
        Span::Day(day) => {
            let parts = page.stories.iter();
            Some((
                day,
                parts.map(|part| part.mine.len() + part.agents.len()).sum(),
            ))
        }
        Span::Whole { .. } => None,
    });
    of_days.filter(|(_, count)| *count > 0).collect()
}

#[test]
fn a_day_without_work_has_a_page() {
    let facts = items(vec![item("2026-12-08T10:00:00Z", moved("Done"))]);

    let pages = report(facts).pages(&zone(), Date::MAX);

    let spans: Vec<Span> = pages.iter().map(|page| page.span).collect();
    let (first, last) = (date("2026-12-07"), date("2026-12-09"));
    let days = [last, date("2026-12-08"), first].map(Span::Day);
    assert_eq!(spans[0], Span::Whole { first, last });
    assert_eq!(spans[1..], days);
    assert!(pages[1].stories.is_empty());
    assert_eq!(pages[0].stories, pages[2].stories);
}

#[test]
fn work_at_midnight_stands_on_the_day_of_the_user() {
    let facts = items(vec![
        item("2026-12-07T22:59:59Z", moved("Done")),
        item("2026-12-07T23:00:00Z", moved("To Do")),
    ]);

    let expected = [(date("2026-12-08"), 1), (date("2026-12-07"), 1)];
    assert_eq!(filled(facts), expected);
}

#[test]
fn the_day_the_clock_changes_is_one_day() {
    for (day, hours, last) in [
        ("2026-10-25", 25, "2026-10-25T22:59:59Z"),
        ("2026-03-29", 23, "2026-03-29T21:59:59Z"),
    ] {
        let day = date(day);
        let period = Period::of_days(day, day, &zone()).expect("a day");
        let length = period.ends().duration_since(period.starts());
        assert_eq!(length, SignedDuration::from_hours(hours));

        let facts = items(vec![item(last, moved("Done"))]);
        let pages = Report::new(period, vec![facts]).pages(&zone(), Date::MAX);
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[1].span, Span::Day(day));
        assert_eq!(pages[1].stories.len(), 1);
    }
}

#[test]
fn an_agents_work_never_stands_under_mine() {
    let facts = items(vec![
        item("2026-12-08T10:00:00Z", commit("a")),
        by(agent(), item("2026-12-08T10:01:00Z", commit("b"))),
        by(
            Who::With("claude".into()),
            item("2026-12-08T10:02:00Z", commit("c")),
        ),
    ]);

    let parts = report(facts).pages(&zone(), Date::MAX).into_iter();
    let parts: Vec<StoryPart> = parts.flat_map(|page| page.stories).collect();
    // On the page of the whole and on the one of the day.
    assert_eq!(parts.len(), 2);
    for part in parts {
        assert!(part.mine.iter().all(|item| item.who != agent()));
        assert_eq!(part.mine.len(), 2);
        assert!(part.agents.iter().all(|item| item.who == agent()));
        assert_eq!(part.agents.len(), 1);
    }
}

#[test]
fn agent_time_is_never_in_the_hours() {
    let facts = Facts {
        hours: vec![logged("PAY-1", "2026-12-08T10:00:00Z", 30)],
        agent_time: vec![ran("2026-12-08T10:00:00Z", 7200)],
        ..Facts::default()
    };

    let page = whole(facts);

    assert_eq!(page.minutes(), 30);
    assert_eq!(page.stories[0].minutes(), 30);
    assert_eq!(page.stories[0].agent_time[0].seconds, 7200);
}

#[test]
fn hours_count_on_their_day_only() {
    let typed = |day: &str| Hours {
        day: Day::On(date(day)),
        source: HoursSource::Typed,
        ..logged("PAY-2", "2026-12-08T10:00:00Z", 45)
    };
    let facts = Facts {
        hours: vec![
            logged("PAY-1", "2026-12-07T23:30:00Z", 30),
            typed("2026-12-06"),
            typed("2026-12-08"),
            typed("2026-12-09"),
            typed("2026-12-10"),
        ],
        ..Facts::default()
    };

    let pages = report(facts).pages(&zone(), Date::MAX);

    let minutes: Vec<u32> = pages.iter().map(Page::minutes).collect();
    assert_eq!(minutes, [120, 45, 75, 0]);
}

#[test]
fn an_approval_without_a_time_is_on_no_day() {
    let facts = || {
        items(vec![Item {
            at: None,
            ..item("2026-12-08T10:00:00Z", deployed(&["prod"]))
        }])
    };

    assert_eq!(filled(facts()), []);
    assert_eq!(whole(facts()).stories[0].mine.len(), 1);
}

#[test]
fn stories_keep_their_order_and_the_rest_comes_last() {
    let of = |name: Option<&str>| Item {
        story: name.map(key),
        ..item("2026-12-08T10:00:00Z", moved("Done"))
    };
    let facts = Facts {
        stories: vec![
            story("PAY-9", "Pay by card"),
            story("PAY-1", "Show the total"),
            story("PAY-5", "Nothing was done here"),
        ],
        items: vec![
            of(None),
            of(Some("PAY-3")),
            of(Some("PAY-1")),
            of(Some("PAY-9")),
        ],
        ..Facts::default()
    };

    let parts = whole(facts).stories.into_iter();

    let names = parts.map(|part| part.story.map(|story| (story.key.0, story.title)));
    let names: Vec<_> = names.collect();
    let known = |name: &str, title: &str| Some((name.to_string(), Some(title.to_string())));
    let expected = [
        known("PAY-9", "Pay by card"),
        known("PAY-1", "Show the total"),
        Some(("PAY-3".to_string(), None)),
        None,
    ];
    assert_eq!(names, expected);
}

#[test]
fn work_is_in_the_order_in_which_it_was_done() {
    let facts = items(vec![
        Item {
            at: None,
            ..item("2026-12-08T10:00:00Z", deployed(&["prod"]))
        },
        item("2026-12-08T12:00:00Z", moved("Done")),
        item("2026-12-07T12:00:00Z", moved("In Review")),
    ]);

    let page = whole(facts);

    let times: Vec<_> = page.stories[0].mine.iter().map(|item| item.at).collect();
    let expected = [
        Some(at("2026-12-07T12:00:00Z")),
        Some(at("2026-12-08T12:00:00Z")),
        None,
    ];
    assert_eq!(times, expected);
}

#[test]
fn an_unread_source_is_on_every_page() {
    let facts = Facts {
        unread: vec![unread()],
        ..Facts::default()
    };

    let pages = report(facts).pages(&zone(), Date::MAX);

    assert_eq!(pages.len(), 4);
    assert!(pages.iter().all(|page| page.unread == [unread()]));
}

#[test]
fn hours_that_nobody_can_have_worked_break_nothing() {
    let most = || logged("PAY-1", "2026-12-08T10:00:00Z", u32::MAX);
    let facts = Facts {
        hours: vec![most(), most()],
        ..Facts::default()
    };

    let page = whole(facts);

    assert_eq!(page.minutes(), u32::MAX);
    let text = csv(&page, Detail::All, &zone());
    assert!(text.contains(&u32::MAX.to_string()), "{text}");
}

#[test]
fn a_page_knows_whether_its_days_had_come() {
    let of = |made: &str| {
        let pages = report(Facts::default()).pages(&zone(), date(made));
        let come: Vec<bool> = pages.iter().map(|page| page.has_come).collect();
        let nothing = pages.iter().map(|page| page.nothing(Detail::All));
        (come, nothing.collect::<Vec<_>>())
    };
    let (come, nothing) = of("2026-12-08");
    assert_eq!(come, [true, false, true, true]);
    let found = "Nothing was found.";
    let not_yet = "This day hadn't come yet when the report was made.";
    assert_eq!(nothing, [found, not_yet, found, found]);

    let (come, nothing) = of("2026-12-06");
    assert_eq!(come, [false; 4]);
    assert_eq!(
        nothing[0],
        "These days hadn't come yet when the report was made."
    );
}

#[test]
fn days_of_another_zone_are_named_as_a_gap() {
    let gaps = |zone: &TimeZone| {
        let pages = report(Facts::default()).pages(zone, Date::MAX);
        pages
            .iter()
            .map(|page| page.unread.len())
            .collect::<Vec<_>>()
    };
    assert_eq!(gaps(&zone()), [0; 4]);
    // The same hours are parts of four days there.
    assert_eq!(gaps(&TimeZone::UTC), [1; 5]);
}

#[test]
fn a_zone_is_found_by_its_name() {
    for zone in [
        TimeZone::UTC,
        zone(),
        TimeZone::fixed(jiff::tz::Offset::constant(-11)),
    ] {
        assert_eq!(Zone::of(&zone).find(), Some(zone));
    }
    assert_eq!(Zone(None).find(), None);
    assert_eq!(Zone(Some("Not/There".into())).find(), None);
}
