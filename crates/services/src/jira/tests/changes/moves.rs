//! Stories that go to another status.

use super::*;

const WAYS: &str = "/rest/api/3/issue/10001/transitions";

fn add_way(data: &mut Data, way: Way) {
    data.writes.ways.push(way);
}

#[tokio::test(start_paused = true)]
async fn a_story_moves_along_the_only_way() {
    let (reader, _) = Reader::once(Data::scrum()).await;
    let start = reader.fake.seen().len();

    let now = reader
        .jira
        .move_story(&to_status(1, TO_DO, &IN_PROGRESS))
        .await;

    assert_eq!(now, Ok(StoryMoved::to(named_status("2", "In Progress"))));
    assert_eq!(reader.status_of(1), "2");
    assert_eq!(reader.changes(), [json!({"transition": {"id": "21"}})]);
    let requests = [
        format!("GET {WAYS}"),
        format!("GET {STORY}"),
        format!("POST {WAYS}"),
        format!("GET {STORY}"),
    ];
    assert_eq!(reader.requests_since(start), requests);
}

/// Also if it's where we want it: then an undo of ours must not move it.
#[tokio::test(start_paused = true)]
async fn a_colleagues_change_is_never_overwritten() {
    for (theirs, name) in [("4", "Done"), ("2", "In Progress")] {
        let (reader, _) = Reader::once(Data::scrum()).await;
        let status = json!({"id": theirs, "name": name});
        reader.fake.edit(|data| data.set(1, "status", status));

        let now = reader
            .jira
            .move_story(&to_status(1, TO_DO, &IN_PROGRESS))
            .await;

        assert_eq!(now, Err(PortError::Changed { now: name.into() }));
        assert_eq!(reader.status_of(1), theirs);
        assert_eq!(reader.changes(), Vec::<Value>::new());
    }
}

#[tokio::test(start_paused = true)]
async fn a_story_that_is_there_already_stays() {
    let (reader, _) = Reader::once(Data::scrum()).await;

    let now = reader.jira.move_story(&to_status(1, TO_DO, &[TO_DO])).await;

    assert_eq!(now, Ok(StoryMoved::to(named_status(TO_DO, "To Do"))));
    assert_eq!(reader.changes(), Vec::<Value>::new());
}

#[tokio::test(start_paused = true)]
async fn two_ways_ask_which_one() {
    let mut data = Data::scrum();
    add_way(
        &mut data,
        way("22", "Skip", Some("1"), ("3", "In\u{202e} Review")),
    );
    let (reader, _) = Reader::once(data).await;
    let mut change = to_status(1, TO_DO, &IN_PROGRESS);

    let asked = reader.jira.move_story(&change).await;

    let Err(PortError::Choose(options)) = asked else {
        panic!("{asked:?}");
    };
    let labels: Vec<&str> = options.iter().map(|x| x.label.as_str()).collect();
    assert_eq!(labels, ["Start (to In Progress)", "Skip (to In Review)"]);
    assert_eq!(reader.changes(), Vec::<Value>::new());
    change.via = Some(options[1].via.clone());
    let now = reader.jira.move_story(&change).await.expect("should move");
    assert_eq!(now.status.id.0, "3");
}

#[tokio::test(start_paused = true)]
async fn two_ways_to_one_status_have_plain_names() {
    let mut data = Data::scrum();
    add_way(&mut data, way("42", "Reject", None, ("4", "Done")));
    let (reader, _) = Reader::once(data).await;

    let asked = reader.jira.move_story(&to_status(1, TO_DO, &["4"])).await;

    let text = "Jira knows several ways: Finish, Reject.";
    assert_eq!(asked.expect_err("asks").to_string(), text);
}

/// The way exists in both statuses, but the user saw it in the first one only.
#[tokio::test(start_paused = true)]
async fn a_chosen_way_counts_only_for_its_status() {
    let mut data = Data::scrum();
    add_way(&mut data, way("42", "Reject", None, ("4", "Done")));
    let (reader, _) = Reader::once(data).await;
    let asked = reader.jira.move_story(&to_status(1, TO_DO, &["4"])).await;
    let Err(PortError::Choose(options)) = asked else {
        panic!("{asked:?}");
    };
    let status = json!({"id": "2", "name": "In Progress"});
    reader.fake.edit(|data| data.set(1, "status", status));
    let via = Some(options[1].via.clone());

    let change = StatusMove {
        via,
        ..to_status(1, "2", &["4"])
    };
    let moved = reader.jira.move_story(&change).await;

    let text = "The way that you chose for PAY-1 is gone. Move it again.";
    assert_eq!(moved, refused(text));
    assert_eq!(reader.changes(), Vec::<Value>::new());
}

#[tokio::test(start_paused = true)]
async fn no_way_says_so() {
    let (reader, _) = Reader::once(Data::scrum()).await;
    let looped = Way {
        looped: true,
        ..way("51", "Comment", Some("1"), ("3", "In Review"))
    };
    reader.fake.edit(|data| {
        data.writes.ways.retain(|x| x.id != "21");
        add_way(data, looped);
    });

    let moved = reader
        .jira
        .move_story(&to_status(1, TO_DO, &IN_PROGRESS))
        .await;

    let text =
        "Jira's workflow has no way from To Do to In Progress. From To Do, it can go to Done.";
    assert_eq!(moved, refused(text));
}

/// A workflow can let a story go nearly everywhere.
#[tokio::test(start_paused = true)]
async fn of_many_other_ways_only_some_are_named() {
    let column = |id: &str, name: &str| json!({"name": name, "statuses": [{"id": id}]});
    let mut data = Data::scrum();
    data.columns = json!([
        column("1", "To Do"),
        column("61", "Blocked"),
        column("63", "Planned"),
        column("64", "Testing"),
        column("65", "On hold"),
        column("66", "Dropped"),
        column("4", "Done"),
    ]);
    let (reader, _) = Reader::once(data).await;
    let gone = Way {
        looped: true,
        ..way("60", "Hidden", None, ("60", "Nowhere"))
    };
    reader.fake.edit(|data| {
        data.writes.ways = vec![
            gone,
            way("61", "Block", None, ("61", "Blocked")),
            way("62", "Wait", None, ("61", "Blocked")),
            way("63", "Plan", None, ("63", "Planned")),
            way("64", "Test", None, ("64", "Testing")),
        ];
    });
    let change = to_status(1, TO_DO, &["4"]);

    let few = reader.jira.move_story(&change).await;
    let hold = way("65", "Hold", None, ("65", "On hold"));
    reader.fake.edit(|data| add_way(data, hold));
    let four = reader.jira.move_story(&change).await;
    let drop = way("66", "Drop", None, ("66", "Dropped"));
    reader.fake.edit(|data| add_way(data, drop));
    let many = reader.jira.move_story(&change).await;

    let text = "Jira's workflow has no way from To Do to Done. From To Do, it can go to \
        Blocked, Planned or Testing.";
    assert_eq!(few, refused(text));
    let text = "Jira's workflow has no way from To Do to Done. From To Do, it can go to \
        Blocked, Planned, Testing or On hold.";
    assert_eq!(four, refused(text));
    let text = "Jira's workflow has no way from To Do to Done. From To Do, it can go to \
        Blocked, Planned, Testing or 2 others.";
    assert_eq!(many, refused(text));
}

/// No key and no mouse moves a card inside its column, or to a status without a column.
#[tokio::test(start_paused = true)]
async fn what_the_board_cannot_do_is_named_only_if_there_is_nothing_else() {
    let (reader, _) = Reader::once(Data::scrum()).await;
    let review = json!({"id": "3", "name": "In Review"});
    let ways = vec![
        way("31", "Back", None, ("2", "In Progress")),
        way("61", "Block", None, ("61", "Blocked")),
        way("62", "Drop", None, ("62", "Dropped")),
        way("63", "Wait", None, ("63", "Waiting")),
    ];
    reader.fake.edit(|data| {
        data.set(1, "status", review);
        data.writes.ways = ways;
    });
    let change = to_status(1, "3", &["4"]);

    let none = reader.jira.move_story(&change).await;
    // The last one in Jira's answer.
    let stop = way("11", "Stop", None, ("1", "To Do"));
    reader.fake.edit(|data| add_way(data, stop));
    let one = reader.jira.move_story(&change).await;

    let text = "Jira's workflow has no way from In Review to Done. In Jira, it can go to \
        In Progress, Blocked, Dropped or Waiting.";
    assert_eq!(none, refused(text));
    let text = "Jira's workflow has no way from In Review to Done. From In Review, it can go to \
        To Do.";
    assert_eq!(one, refused(text));
}

#[tokio::test(start_paused = true)]
async fn a_status_is_named_with_its_column_if_that_has_another_name() {
    let mut data = Data::scrum();
    data.columns = json!([
        {"name": "TO DO", "statuses": [{"id": "1"}]},
        {"name": "Doing", "statuses": [{"id": "2"}, {"id": "3"}]},
        {"name": "Closed", "statuses": [{"id": "4"}]},
    ]);
    // Only stories tell what a status is called.
    data.set(2, "status", json!({"id": "4", "name": "Done"}));
    let (reader, _) = Reader::once(data).await;
    let only = |ways: Vec<Way>| reader.fake.edit(|data| data.writes.ways = ways);

    only(vec![way("41", "Finish", None, ("4", "Done"))]);
    let doing = reader
        .jira
        .move_story(&to_status(1, TO_DO, &IN_PROGRESS))
        .await;
    only(vec![way("21", "Start", None, ("2", "In Progress"))]);
    let done = reader.jira.move_story(&to_status(1, TO_DO, &["4"])).await;
    only(vec![way("11", "Stop", None, ("1", "To Do"))]);
    let back = reader
        .jira
        .move_story(&to_status(2, "4", &IN_PROGRESS))
        .await;

    let text = "Jira's workflow has no way from To Do to Doing. From To Do, it can go to Done \
        (column Closed).";
    assert_eq!(doing, refused(text));
    let text = "Jira's workflow has no way from To Do to Done (column Closed). From To Do, it can \
        go to In Progress (column Doing).";
    assert_eq!(done, refused(text));
    // The column TO DO only has other capitals.
    let text = "Jira's workflow has no way from Done to Doing. From Done, it can go to To Do.";
    assert_eq!(back, refused(text));
}

#[tokio::test(start_paused = true)]
async fn a_way_that_is_not_available_is_neither_taken_nor_named() {
    let (reader, _) = Reader::once(Data::scrum()).await;
    let way = |id, name, is_available| {
        json!({
            "id": id, "name": name, "to": {"id": id, "name": name},
            "isAvailable": is_available,
        })
    };
    let ways = [
        way("4", "Done", false),
        way("61", "Blocked", false),
        way("62", "Planned", true),
    ];
    let ways = Reply::json(200, &json!({"transitions": ways}));
    reader.fake.edit(|data| data.once(WAYS, ways));

    let moved = reader.jira.move_story(&to_status(1, TO_DO, &["4"])).await;

    let text = "Jira's workflow has no way from To Do to Done. In Jira, it can go to Planned.";
    assert_eq!(moved, refused(text));
}

/// After a restart, the engine has stories before the first fetch is done.
#[tokio::test(start_paused = true)]
async fn without_a_fetch_the_board_is_read_for_the_name_of_the_target() {
    let reader = Reader::new(Data::scrum());
    reader.fake.edit(|data| data.writes.ways.clear());
    reader
        .fake
        .edit(|data| add_way(data, way("11", "Stop", None, ("1", "To Do"))));

    let moved = reader.jira.move_story(&to_status(1, TO_DO, &["4"])).await;

    let text = "Jira's workflow has no way from To Do to Done. Look at the story in Jira.";
    assert_eq!(moved, refused(text));
}

#[tokio::test(start_paused = true)]
async fn without_the_permission_there_is_no_way_at_all() {
    let (reader, _) = Reader::once(Data::scrum()).await;
    reader.fake.edit(|data| data.writes.can_move = false);

    let moved = reader
        .jira
        .move_story(&to_status(1, TO_DO, &IN_PROGRESS))
        .await;

    let text = "Jira offers you no way out of To Do. You may lack the permission to move stories. \
        Ask a Jira administrator.";
    assert_eq!(moved, refused(text));
}

#[tokio::test(start_paused = true)]
async fn at_a_change_at_the_same_moment_only_one_wins() {
    let same = "Someone else changed PAY-1 at the same moment, so it wasn't moved. Try again.";
    let too_late = "This transition is not valid.";
    let changed = PortError::Changed { now: "Done".into() };
    let refused = |text: &str| PortError::Refused(text.into());
    let (reader, _) = Reader::once(Data::scrum()).await;
    let theirs = json!({"fields": {"status": {"id": "4", "name": "Done"}}});
    let ours = json!({"fields": {"status": {"id": "1", "name": "To Do"}}});
    let change = to_status(1, TO_DO, &IN_PROGRESS);
    for (status, after, error) in [
        (409, &theirs, changed.clone()),
        (409, &ours, refused(same)),
        (400, &theirs, changed),
        (
            400,
            &ours,
            refused(&format!("{too_late} Look at the story in Jira.")),
        ),
    ] {
        let way = json!({"id": "21", "name": "Start", "to": {"id": "2", "name": "In Progress"}});
        reader.fake.edit(|data| {
            // The answers for a path are given one by one, whatever the method.
            data.once(WAYS, Reply::json(200, &json!({"transitions": [way]})));
            data.once(WAYS, Reply::error(status, too_late));
            data.once(STORY, Reply::json(200, &ours));
            data.once(STORY, Reply::json(200, after));
        });

        assert_eq!(reader.jira.move_story(&change).await, Err(error));
    }
}

/// An automation in Jira can move it on at once.
#[tokio::test(start_paused = true)]
async fn the_status_that_jira_has_afterwards_counts() {
    for (then, name) in [
        (
            Reply::json(
                200,
                &json!({"fields": {"status": {"id": "3", "name": "In Review"}}}),
            ),
            "In Review",
        ),
        (Reply::text(500, ""), "In Progress"),
    ] {
        let (reader, _) = Reader::once(Data::scrum()).await;
        let before = json!({"fields": {"status": {"id": "1", "name": "To Do"}}});
        reader.fake.edit(|data| {
            data.once(STORY, Reply::json(200, &before));
            data.once(STORY, then);
        });

        let now = reader
            .jira
            .move_story(&to_status(1, TO_DO, &IN_PROGRESS))
            .await;

        assert_eq!(now.expect("should move").status.name, name);
    }
}

#[tokio::test(start_paused = true)]
async fn a_story_without_a_readable_status_is_not_moved() {
    let (reader, _) = Reader::once(Data::scrum()).await;
    reader
        .fake
        .edit(|data| data.once(STORY, Reply::json(200, &json!({"fields": {}}))));

    let moved = reader
        .jira
        .move_story(&to_status(1, TO_DO, &IN_PROGRESS))
        .await;

    let text = "Jira didn't tell the status of the story.";
    assert_eq!(moved, Err(PortError::NotSent(text.into())));
}
