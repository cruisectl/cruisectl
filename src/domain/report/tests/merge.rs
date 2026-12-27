use super::*;

/// What is left of these, in the order of the report.
fn left(all: Vec<Item>) -> Vec<Item> {
    report(items(all)).facts.items
}

#[test]
fn the_same_move_in_both_sources_counts_once() {
    let link = Some("https://example.atlassian.net/browse/PAY-1".to_string());
    let ours = from_log(item("2026-12-08T10:00:05Z", moved("In Review")));
    let theirs = Item {
        link,
        ..item("2026-12-08T10:00:00Z", moved("In Review"))
    };

    assert_eq!(left(vec![ours, theirs.clone()]), [theirs]);
}

#[test]
fn the_source_that_comes_first_makes_no_difference() {
    let ours = from_log(item("2026-12-08T10:00:05Z", moved("In Review")));
    let theirs = item("2026-12-08T10:00:00Z", moved("In Review"));

    let period = period();
    let log = || items(vec![ours.clone()]);
    let service = || items(vec![theirs.clone()]);
    let one = Report::new(period, vec![log(), service()]);
    assert_eq!(one, Report::new(period, vec![service(), log()]));
    assert_eq!(one.facts.items, [theirs]);
}

#[test]
fn two_moves_to_the_same_status_later_count_twice() {
    let ours = from_log(item("2026-12-08T10:00:00Z", moved("Done")));
    let just_in_time = item("2026-12-08T10:02:00Z", moved("Done"));
    let later = item("2026-12-08T10:02:01Z", moved("Done"));

    assert_eq!(left(vec![ours.clone(), just_in_time]).len(), 1);
    assert_eq!(left(vec![ours, later]).len(), 2);
}

#[test]
fn moves_of_other_stories_and_to_other_statuses_stay() {
    let ours = from_log(item("2026-12-08T10:00:00Z", moved("Done")));
    let other_story = Item {
        story: Some(key("PAY-2")),
        ..item("2026-12-08T10:00:00Z", moved("Done"))
    };
    let unknown_story = Item {
        story: None,
        ..other_story.clone()
    };
    let other_status = item("2026-12-08T10:00:00Z", moved("In Review"));

    let all = vec![ours, other_story, unknown_story, other_status];
    assert_eq!(left(all).len(), 4);
}

#[test]
fn one_entry_of_a_service_swallows_only_one_of_the_log() {
    let ours = |when| from_log(item(when, moved("Done")));
    let theirs = item("2026-12-08T10:00:00Z", moved("Done"));
    let all = vec![
        ours("2026-12-08T10:00:01Z"),
        ours("2026-12-08T10:01:00Z"),
        theirs,
    ];

    assert_eq!(left(all).len(), 2);
}

/// Whoever takes the nearest one first leaves one of the others alone.
#[test]
fn as_many_as_possible_are_found_twice() {
    let ours = |when| from_log(item(when, moved("Done")));
    let theirs = |when| item(when, moved("Done"));
    let all = vec![
        ours("2026-12-08T10:01:40Z"),
        ours("2026-12-08T10:03:20Z"),
        theirs("2026-12-08T10:00:00Z"),
        theirs("2026-12-08T10:03:00Z"),
    ];

    assert_eq!(left(all).len(), 2);
}

#[test]
fn the_order_in_which_a_source_tells_makes_no_difference() {
    let ours = |when| from_log(item(when, moved("Done")));
    let theirs = |when| item(when, moved("Done"));
    let late_first = vec![
        ours("2026-12-08T10:02:00Z"),
        ours("2026-12-08T10:00:00Z"),
        theirs("2026-12-08T10:01:00Z"),
        theirs("2026-12-08T10:03:30Z"),
    ];
    assert_eq!(left(late_first).len(), 2);

    let late_first = vec![
        ours("2026-12-08T10:00:00Z"),
        ours("2026-12-08T10:03:00Z"),
        theirs("2026-12-08T10:01:30Z"),
        theirs("2026-12-08T10:00:30Z"),
    ];
    assert_eq!(left(late_first).len(), 2);
}

#[test]
fn a_status_is_the_same_however_it_is_written() {
    let ours = from_log(item("2026-12-08T10:00:00Z", moved(" in review")));
    let theirs = item("2026-12-08T10:00:00Z", moved("In Review"));

    assert_eq!(left(vec![ours, theirs.clone()]), [theirs]);
}

#[test]
fn a_service_that_tells_of_two_moves_is_right() {
    let theirs = |when| item(when, moved("Done"));
    let all = vec![
        theirs("2026-12-08T10:00:00Z"),
        theirs("2026-12-08T10:00:30Z"),
    ];

    assert_eq!(left(all).len(), 2);
}

#[test]
fn a_commit_in_two_places_counts_once() {
    let on_the_branch = item("2026-12-08T10:00:00Z", commit("abc"));
    let on_main = Item {
        story: None,
        ..on_the_branch.clone()
    };
    let other = item("2026-12-08T10:00:00Z", commit("def"));

    let left = left(vec![on_main, on_the_branch, other]);
    assert_eq!(left.len(), 2);
    assert!(left.iter().all(|item| item.story == Some(key("PAY-1"))));
}

#[test]
fn a_pull_request_is_opened_and_merged_only_once() {
    let merged = |when: &str| {
        let title = String::new();
        item(when, Done::Merged { pr: pr(7), title })
    };
    let all = vec![
        from_log(item("2026-12-08T10:00:00Z", opened(7))),
        item("2026-12-08T10:30:00Z", opened(7)),
        from_log(merged("2026-12-08T11:00:00Z")),
        merged("2026-12-08T11:30:00Z"),
        item("2026-12-08T10:00:00Z", opened(8)),
    ];

    assert_eq!(left(all).len(), 3);
}

#[test]
fn the_name_of_a_repo_is_the_same_in_capitals() {
    let mut other = pr(7);
    other.repo = "Shop/Pay".into();
    let title = String::new();
    let ours = Done::Opened { pr: other, title };
    let all = vec![
        from_log(item("2026-12-08T10:00:00Z", ours)),
        item("2026-12-08T10:00:00Z", opened(7)),
    ];

    assert_eq!(left(all).len(), 1);
}

#[test]
fn a_review_that_no_longer_counts_was_still_only_one() {
    let ours = from_log(item("2026-12-08T10:00:00Z", reviewed(7, Verdict::Approved)));
    let theirs = |verdict| item("2026-12-08T10:00:03Z", reviewed(7, verdict));

    let dismissed = left(vec![ours.clone(), theirs(Verdict::Dismissed)]);
    assert_eq!(dismissed, [theirs(Verdict::Dismissed)]);
    let other = left(vec![ours, theirs(Verdict::ChangesRequested)]);
    assert_eq!(other.len(), 2);
}

#[test]
fn an_approval_gets_the_time_that_only_our_log_has() {
    let ours = from_log(item("2026-12-08T10:00:00Z", deployed(&["test", "prod"])));
    let theirs = Item {
        at: None,
        link: Some("https://github.com/shop/pay/actions/runs/7".into()),
        ..item("2026-12-08T10:00:00Z", deployed(&["prod", "test"]))
    };
    let other = Item {
        at: None,
        ..item("2026-12-08T10:00:00Z", deployed(&["prod"]))
    };

    let left = left(vec![ours.clone(), theirs.clone(), other.clone()]);
    let both = Item {
        at: ours.at,
        ..theirs
    };
    assert_eq!(left, [both, other]);
}

#[test]
fn an_approval_that_has_a_time_fits_better_than_one_without() {
    let ours = from_log(item("2026-12-08T10:00:05Z", deployed(&["prod"])));
    let timed = item("2026-12-08T10:00:00Z", deployed(&["prod"]));
    let unknown = Item {
        at: None,
        ..timed.clone()
    };

    let left = left(vec![unknown.clone(), timed.clone(), ours]);
    assert_eq!(left, [timed, unknown]);
}

#[test]
fn who_did_it_is_as_exact_as_possible() {
    let commit = || item("2026-12-08T10:00:00Z", commit("abc"));
    let with = by(Who::With("claude".into()), commit());

    for all in [
        vec![with.clone(), by(agent(), commit())],
        vec![by(agent(), commit()), with],
    ] {
        assert_eq!(left(all), [by(agent(), commit())]);
    }
}

#[test]
fn an_agent_stays_the_one_who_did_it() {
    let theirs = item("2026-12-08T10:00:00Z", commit("abc"));
    for who in [agent(), Who::With("claude".into())] {
        let ours = from_log(by(who.clone(), theirs.clone()));
        for all in [
            vec![ours.clone(), theirs.clone()],
            vec![theirs.clone(), ours],
        ] {
            let left = left(all);
            assert_eq!(left.len(), 1);
            assert_eq!(left[0].who, who);
        }
    }
}

#[test]
fn only_one_source_knows_the_story() {
    let ours = from_log(item("2026-12-08T10:00:00Z", opened(7)));
    let theirs = Item {
        story: None,
        ..item("2026-12-08T10:00:00Z", opened(7))
    };

    let left = left(vec![ours, theirs]);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].story, Some(key("PAY-1")));
}

#[test]
fn what_is_outside_of_the_period_is_left_out() {
    let before = "2026-12-06T22:59:59Z";
    let after = "2026-12-09T23:00:00Z";
    let facts = Facts {
        items: vec![item(before, moved("Done")), item(after, moved("To Do"))],
        hours: vec![logged("PAY-1", before, 30), logged("PAY-1", after, 30)],
        agent_time: vec![ran(before, 60), ran(after, 60)],
        ..Facts::default()
    };

    assert_eq!(report(facts).facts, Facts::default());
}

/// The clocks of both differ a little.
#[test]
fn at_the_edge_of_the_period_the_service_is_right() {
    let ours = from_log(item("2026-12-09T22:59:59Z", moved("Done")));
    let theirs = item("2026-12-09T23:00:01Z", moved("Done"));

    assert_eq!(left(vec![ours, theirs]), []);
}

#[test]
fn a_story_known_twice_keeps_all_that_is_known() {
    let bare = StoryLine {
        title: None,
        link: None,
        ..story("PAY-1", "")
    };
    let full = story("PAY-1", "Pay by card");
    for stories in [
        vec![bare.clone(), full.clone()],
        vec![full.clone(), bare.clone()],
    ] {
        let facts = Facts {
            stories,
            ..Facts::default()
        };
        assert_eq!(report(facts).facts.stories, std::slice::from_ref(&full));
    }
}

#[test]
fn the_same_gap_is_named_once() {
    let facts = || Facts {
        unread: vec![unread()],
        ..Facts::default()
    };
    let report = Report::new(period(), vec![facts(), facts()]);

    assert_eq!(report.facts.unread, [unread()]);
}
