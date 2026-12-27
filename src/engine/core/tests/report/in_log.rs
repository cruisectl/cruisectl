//! What the action log adds: moves of agents, and what was undone.

use super::*;

#[tokio::test(start_paused = true)]
async fn a_move_counts_once_although_jira_has_it_too() {
    let t = synced_engine().await;
    t.write_log(&[line(later(0), "move to Done", STORY)]);
    t.fake.did_in_jira(moves([moved(later(1), "Done")]));

    let facts = t.report().await;

    assert_eq!(facts.items, [moved(later(1), "Done")]);
    assert_eq!(missing(&facts), []);
}

#[tokio::test(start_paused = true)]
async fn a_failed_action_is_not_done() {
    let t = synced_engine().await;
    let failed = LogEntry {
        result: "Jira said no. Nothing was changed.".into(),
        ..line(later(0), "move to Done", STORY)
    };
    t.write_log(&[failed]);
    // Nobody could tell otherwise.
    t.fake.jira_did.lock().expect("lock").1 = Err(PortError::Offline);

    let facts = t.report().await;

    assert_eq!(facts.items, []);
    let of_jira = [Missing::Moves, Missing::Answers, Missing::Hours];
    assert_eq!(missing(&facts), of_jira);
}

fn unclear(line: LogEntry) -> LogEntry {
    LogEntry {
        result: "Jira didn't answer, so it's unclear whether this worked.".into(),
        ..line
    }
}

#[tokio::test(start_paused = true)]
async fn an_unclear_action_is_named() {
    let t = synced_engine().await;
    let merge = LogEntry {
        result: LogEntry::UNKNOWN_ON_GITHUB.into(),
        ..line(later(5), "GitHub: merge", "shop/pay#7 at abc1234")
    };
    let sent = LogEntry {
        result: String::new(),
        id: Some(Uuid::from_u128(1)),
        stage: Stage::Sent,
        ..line(later(6), "answer a comment", STORY)
    };
    t.write_log(&[unclear(line(later(0), "move to Done", STORY)), merge, sent]);
    let hours = Facts {
        unread: vec![gap(Missing::Hours)],
        ..Facts::default()
    };
    t.fake.did_in_jira(hours.clone());
    t.fake.did_on_github(GitHubActivity {
        facts: Facts {
            unread: vec![gap(Missing::Commits)],
            ..Facts::default()
        },
        prs: Vec::new(),
    });

    let facts = t.report().await;

    let named = |what, place: &str, log: &str| Unread {
        what,
        place: Some(place.into()),
        why: format!("It's unclear whether this worked. The log says: {log}."),
    };
    let own = [
        named(Missing::Moves, STORY, "move to Done"),
        named(Missing::Answers, STORY, "answer a comment"),
        named(
            Missing::PullRequests,
            "shop/pay#7 at abc1234",
            "GitHub: merge",
        ),
    ];
    assert_eq!(facts.unread[2..], own);
    assert_eq!(facts.items, []);
}

/// Then it was done, or it wasn't.
#[tokio::test(start_paused = true)]
async fn what_the_services_know_is_not_unclear() {
    let t = synced_engine().await;
    let merge = LogEntry {
        result: LogEntry::UNKNOWN_ON_GITHUB.into(),
        ..line(later(5), "GitHub: merge", "shop/pay#7 at abc1234")
    };
    t.write_log(&[unclear(line(later(0), "move to Done", STORY)), merge]);
    t.fake.did_in_jira(moves([moved(later(0), "Done")]));

    let facts = t.report().await;

    assert_eq!(facts.items, [moved(later(0), "Done")]);
    assert_eq!(missing(&facts), []);
}

/// Jira tells of both moves, but not that one takes the other back.
#[tokio::test(start_paused = true)]
async fn an_unclear_undo_is_always_named() {
    let t = synced_engine().await;
    let undo = unclear(line(later(9), "undo: move to In Progress", STORY));
    t.write_log(&[line(later(0), "move to Done", STORY), undo]);
    let both = [moved(later(0), "Done"), moved(later(9), "In Progress")];
    t.fake.did_in_jira(moves(both.clone()));

    let facts = t.report().await;

    assert_eq!(facts.items, both);
    assert_eq!(missing(&facts), [Missing::Moves]);
}

#[tokio::test(start_paused = true)]
async fn a_move_that_was_undone_is_left_out_although_jira_has_it() {
    let t = synced_engine().await;
    t.write_log(&[
        line(later(-60), "move to In Review", STORY),
        line(later(0), "move to Done", STORY),
        line(later(9), "undo: move to In Review", STORY),
    ]);
    let first = moved(later(-60), "In Review");
    let back = moved(later(9), "In Review");
    let all = [first.clone(), moved(later(0), "Done"), back];
    t.fake.did_in_jira(moves(all));

    let facts = t.report().await;

    assert_eq!(facts.items, [first]);
}

#[tokio::test(start_paused = true)]
async fn a_move_that_was_undone_after_the_period_is_left_out() {
    let t = synced_engine().await;
    let undone = at("2026-12-11T09:00:00Z");
    t.write_log(&[
        line(later(0), "move to Done", STORY),
        line(undone, "undo: move to In Progress", STORY),
    ]);
    t.fake.did_in_jira(moves([moved(later(0), "Done")]));

    let facts = t.report().await;

    assert_eq!(facts.items, []);
}

/// The way back of the newest change of a story is the one that is undone.
#[tokio::test(start_paused = true)]
async fn an_undone_move_into_a_sprint_leaves_the_status_alone() {
    let t = synced_engine().await;
    t.write_log(&[
        line(later(0), "move to Done", STORY),
        line(later(1), "move to Sprint 43", &format!("PAY-155, {STORY}")),
        line(
            later(2),
            "undo: move to Sprint 42",
            &format!("PAY-155, {STORY}"),
        ),
    ]);
    t.fake.did_in_jira(moves([moved(later(0), "Done")]));

    let facts = t.report().await;

    assert_eq!(facts.items, [moved(later(0), "Done")]);
}

#[tokio::test(start_paused = true)]
async fn an_undone_move_out_of_an_unknown_status_is_left_out() {
    let t = synced_engine().await;
    t.write_log(&[
        line(later(0), "move to Done", STORY),
        line(later(9), "undo: move to Blocked", STORY),
        // The column has another name by now.
        line(later(20), "move to Finished", "PAY-155"),
        line(later(29), "undo: move to In Progress", "PAY-155"),
    ]);
    let other = |item| Item {
        story: Some(key("PAY-155")),
        ..item
    };
    let all = [
        moved(later(0), "Done"),
        moved(later(9), "Blocked"),
        other(moved(later(20), "Done")),
        other(moved(later(29), "In Progress")),
    ];
    t.fake.did_in_jira(moves(all));

    let facts = t.report().await;

    assert_eq!(facts.items, []);
}

#[tokio::test(start_paused = true)]
async fn a_column_with_another_name_than_its_status_counts_once() {
    let t = synced_engine().await;
    t.engine.change(|state| {
        let mut columns = state.board.columns.iter_mut();
        let column = columns.find(|column| column.name == "In Review");
        column.expect("a column").name = "With the team".into();
    });
    t.write_log(&[line(later(0), "move to With the team", STORY)]);
    t.fake.did_in_jira(moves([moved(later(0), "In Review")]));

    let facts = t.report().await;

    assert_eq!(facts.items, [moved(later(0), "In Review")]);
}

/// Jira has it anyway, and a sprint has no name of a status.
#[tokio::test(start_paused = true)]
async fn a_move_into_a_sprint_or_in_the_list_is_none() {
    let t = synced_engine().await;
    t.write_log(&[
        line(later(0), "move to Sprint 42", STORY),
        line(later(1), "move before PAY-155", STORY),
        line(later(2), "move to the end", STORY),
        unclear(line(later(3), "move to Sprint 43", STORY)),
    ]);
    t.fake.jira_did.lock().expect("lock").1 = Err(PortError::Offline);

    let facts = t.report().await;

    assert_eq!(facts.items, []);
    assert_eq!(missing(&facts).len(), 3, "{:?}", facts.unread);
}

#[tokio::test(start_paused = true)]
async fn an_agents_move_around_midnight_stays_the_agents() {
    let t = synced_engine().await;
    let [before, after] = ["2026-12-06T23:59:50Z", "2026-12-07T00:00:10Z"].map(at);
    let by_agent = LogEntry {
        actor: Actor::Agent("claude".into()),
        ..line(before, "move to Done", STORY)
    };
    t.write_log(&[by_agent]);
    t.fake.did_in_jira(moves([moved(after, "Done")]));

    let facts = t.report().await;

    assert_eq!(who(&facts), [claude()]);
}

#[tokio::test(start_paused = true)]
async fn an_answer_counts_once() {
    let t = synced_engine().await;
    let unseen = LogEntry {
        result: "ok, but it's unclear who sees it".into(),
        ..line(later(30), "answer a comment", STORY)
    };
    t.write_log(&[line(later(0), "answer a comment", STORY), unseen]);
    let answer = item(later(0), Some(STORY), Did::Answered(Place::Story));
    t.fake.did_in_jira(moves([answer.clone()]));

    let facts = t.report().await;

    let own = Item {
        source: Source::Log,
        ..item(later(30), Some(STORY), Did::Answered(Place::Story))
    };
    assert_eq!(facts.items, [answer, own]);
}

#[tokio::test(start_paused = true)]
async fn the_log_of_another_site_is_left_out() {
    let two = Two::new().await;
    let on = |site: JiraAccount, line| LogEntry {
        site: Some(site.site),
        ..line
    };
    two.t.write_log(&[
        on(other_site(), line(later(0), "move to Done", STORY)),
        on(account(), line(later(5), "move to In Review", STORY)),
    ]);

    let facts = two.t.report().await;

    assert_eq!(facts.items.len(), 1, "{:?}", facts.items);
    assert_eq!(facts.items[0].at, Some(later(5)));
    assert_eq!(missing(&facts), []);
}

#[tokio::test(start_paused = true)]
async fn an_old_log_entry_without_a_site_is_named() {
    let two = Two::new().await;
    two.t.write_log(&[
        line(later(0), "move to Done", STORY),
        line(later(1), "move to Sprint 42", STORY),
        line(later(2), "answer a comment", STORY),
        line(at("2026-12-01T12:00:00Z"), "move to In Review", STORY),
    ]);

    let facts = two.t.report().await;

    assert_eq!(facts.items, []);
    let named = |what, log: &str| Unread {
        what,
        place: Some(STORY.into()),
        why: format!(
            "An older version has written this down without its site in Jira. The log says: {log}."
        ),
    };
    let named = [
        named(Missing::Moves, "move to Done"),
        named(Missing::Answers, "answer a comment"),
    ];
    assert_eq!(facts.unread, named);
}

/// Jira knows it under its new key.
#[tokio::test(start_paused = true)]
async fn a_story_with_a_new_key_is_the_same() {
    let t = synced_engine().await;
    t.write_log(&[line(later(0), "move to Done", "OLD-1")]);
    *t.fake.new_key.lock().expect("lock") = Some((key("OLD-1"), key(STORY)));
    t.fake.did_in_jira(moves([moved(later(0), "Done")]));

    let facts = t.report().await;

    assert_eq!(facts.items, [moved(later(0), "Done")]);
}

#[tokio::test(start_paused = true)]
async fn a_column_is_not_the_same_as_any_other_status() {
    let t = synced_engine().await;
    t.engine.change(|state| {
        let mut columns = state.board.columns.iter_mut();
        let column = columns.find(|column| column.name == "In Review");
        column.expect("a column").name = "With\tthe team".into();
    });
    t.write_log(&[line(later(0), "move to With the team", STORY)]);
    t.fake.did_in_jira(moves([moved(later(1), "Done")]));

    let facts = t.report().await;

    assert_eq!(facts.items.len(), 2);
}

/// No story has been in it so far, so nobody here knows its name.
#[tokio::test(start_paused = true)]
async fn a_column_with_an_unknown_status_counts_once() {
    let t = synced_engine().await;
    t.engine.change(|state| {
        let mut columns = state.board.columns.iter_mut();
        let column = columns.find(|column| column.name == "In Review");
        column
            .expect("a column")
            .statuses
            .push(StatusId("999".into()));
    });
    t.write_log(&[line(later(0), "move to In Review", STORY)]);
    t.fake.did_in_jira(moves([moved(later(0), "With legal")]));

    let facts = t.report().await;

    assert_eq!(facts.items, [moved(later(0), "With legal")]);
}

/// An undoing goes back into the status, which can have another name than its column.
#[tokio::test(start_paused = true)]
async fn a_status_is_a_place_too() {
    let t = synced_engine().await;
    let status = t.story(STORY).status.name;
    t.engine.change(|state| {
        for column in &mut state.board.columns {
            column.name = format!("{} now", column.name);
        }
    });
    let what = format!("move to {status}");
    let now = format!("move to {status} now");
    t.write_log(&[line(later(0), &what, STORY), line(later(9), &now, STORY)]);

    let facts = t.report().await;

    assert_eq!(facts.items.len(), 2);
}

/// Its undoing isn't one of a status either.
#[tokio::test(start_paused = true)]
async fn a_move_in_jira_beside_an_undone_sprint_move_stays() {
    let t = synced_engine().await;
    t.write_log(&[
        line(later(0), "move to Sprint 43", STORY),
        line(later(1), "undo: move to Sprint 42", STORY),
    ]);
    t.fake.did_in_jira(moves([moved(later(1), "Done")]));

    let facts = t.report().await;

    assert_eq!(facts.items, [moved(later(1), "Done")]);
}

fn just_moved(to: &str) -> Item {
    moved(Timestamp::now(), to)
}

/// Another window can change the same story in between.
#[tokio::test(start_paused = true)]
async fn an_undo_takes_back_its_own_move_and_not_the_newest_change() {
    let t = synced_engine().await;
    t.act(move_to(STORY, "Done")).await;
    let other = Uuid::new_v4();
    let ranked = t.engine.act(other, 0, rank(STORY, Some("PAY-155")), true);
    assert!(matches!(ranked.await, Done(_)));
    assert!(matches!(t.undo().await, Done(_)));
    let both = [just_moved("Done"), just_moved("In Progress")];
    t.fake.did_in_jira(moves(both));

    let facts = t.today().await;

    assert_eq!(facts.items, []);
    let log = &t.now().log;
    assert_eq!(log[2].what, "move to Done");
    assert!(log[2].id.is_some());
    assert_eq!(log[0].undoes, log[2].id);
}

/// The second one had nothing to do.
#[tokio::test(start_paused = true)]
async fn a_repeated_move_is_none() {
    let t = synced_engine().await;
    let times = async |undo: bool| {
        if undo {
            assert!(matches!(t.undo().await, Done(_)));
        }
        t.today().await.items.len()
    };
    t.act(move_to(STORY, "Done")).await;
    t.act(move_to(STORY, "Done")).await;

    assert_eq!(times(false).await, 1);
    assert_eq!(times(true).await, 0);
}

#[tokio::test(start_paused = true)]
async fn a_move_that_a_colleague_made_is_not_mine() {
    let t = synced_engine().await;
    t.moved_elsewhere(STORY, "In Progress", "Released").await;
    let action = Action::move_exactly(key(STORY), status("In Progress"), status("Released"));
    assert!(matches!(t.act(action).await, Done(_)));

    let facts = t.today().await;

    assert_eq!(facts.items, []);
    assert_eq!(missing(&facts), []);
}

/// Older versions didn't write down which one it was.
#[tokio::test(start_paused = true)]
async fn an_old_undo_takes_back_a_change_of_its_kind() {
    let t = synced_engine().await;
    t.write_log(&[
        line(later(0), "move to Done", STORY),
        line(later(1), "move before PAY-155", STORY),
        line(later(2), "undo: move to In Progress", STORY),
    ]);
    let both = [moved(later(0), "Done"), moved(later(2), "In Progress")];
    t.fake.did_in_jira(moves(both));

    let facts = t.report().await;

    assert_eq!(facts.items, []);
}

/// So nobody may guess that it was another one.
#[tokio::test(start_paused = true)]
async fn an_undone_move_that_was_unclear_leaves_the_others_alone() {
    let t = synced_engine().await;
    let id = |number, line| LogEntry {
        id: Some(Uuid::from_u128(number)),
        ..line
    };
    let undo = LogEntry {
        undoes: Some(Uuid::from_u128(2)),
        ..line(later(9), "undo: move to In Review", STORY)
    };
    t.write_log(&[
        id(1, line(later(0), "move to In Review", STORY)),
        id(2, unclear(line(later(5), "move to Done", STORY))),
        undo,
    ]);
    let first = moved(later(0), "In Review");
    t.fake.did_in_jira(moves([first.clone()]));

    let facts = t.report().await;

    assert_eq!(facts.items, [first]);
}
