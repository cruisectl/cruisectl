use serde_json::{from_value, json};

use super::*;
use crate::github::issues::tests::{all_statuses, planning};

fn own(statuses: Vec<Value>) -> Vec<Planning> {
    let statuses = statuses.into_iter().map(from_value);
    statuses.collect::<Result<_, _>>().expect("statuses")
}

fn shown(statuses: Option<Vec<Value>>) -> (BoardKind, Vec<(String, String)>) {
    let (kind, columns) = board(statuses.map(own).as_deref());
    let ids = |column: &Column| {
        let ids = column.statuses.iter().map(|id| id.0.as_str());
        ids.collect::<Vec<_>>().join(" ")
    };
    let columns = columns.iter().map(|x| (x.name.clone(), ids(x)));
    (kind, columns.collect())
}

fn expected(columns: &[(&str, &str)]) -> Vec<(String, String)> {
    let columns = columns.iter();
    columns.map(|(a, b)| ((*a).into(), (*b).into())).collect()
}

/// A story that goes to "Done" gets the first status, so that has to be the right one.
#[test]
fn the_columns_are_those_of_github() {
    let (kind, columns) = shown(Some(all_statuses()));
    assert_eq!(kind, BoardKind::BacklogColumn);
    let all = [
        ("Backlog", "S1 no-status open unread"),
        ("Todo", "S2"),
        ("In progress", "S3"),
        ("In review", "S4"),
        ("Done", "S5 S6 closed not-planned duplicate"),
    ];
    assert_eq!(columns, expected(&all));
}

#[test]
fn without_the_preview_there_are_two_columns() {
    let (kind, columns) = shown(None);
    assert_eq!(kind, BoardKind::Columns);
    let all = [
        ("Open", "no-status open unread"),
        ("Closed", "closed not-planned duplicate"),
    ];
    assert_eq!(columns, expected(&all));
}

#[test]
fn statuses_of_two_owners_share_a_column_if_they_are_called_the_same() {
    let statuses = vec![
        planning("A1", "In progress", "started", "OPEN"),
        planning("A2", "Shipped", "completed", "CLOSED"),
        planning("B0", "Later", "backlog", "OPEN"),
        planning("B1", "In Progress", "started", "OPEN"),
        planning("B2", "Done", "completed", "CLOSED"),
    ];
    let all = [
        ("Later", "B0 no-status open unread"),
        ("In progress", "A1 B1"),
        ("Shipped", "A2 B2 closed not-planned duplicate"),
    ];
    assert_eq!(shown(Some(statuses)).1, expected(&all));
}

/// GitHub says that there can be more of them.
#[test]
fn a_status_of_an_unknown_category_has_a_column() {
    let statuses = vec![
        planning("N1", "Draft", "draft", "OPEN"),
        planning("N0", "Back\u{202e}log", "backlog", "OPEN"),
        planning("N2", "Pau\u{202e}sed", "paused", "OPEN"),
        planning("N3", "Archived", "archived", "CLOSED"),
        json!({"id": "N4", "name": "Loose", "category": null}),
    ];
    let all = [
        ("Backlog", "N1 N0 no-status open unread"),
        ("Paused", "N2"),
        ("Loose", "N4"),
        ("Done", "N3 closed not-planned duplicate"),
    ];
    assert_eq!(shown(Some(statuses)).1, expected(&all));
}

#[test]
fn an_issue_without_a_status_says_so() {
    for (without, state, reason, id, name) in [
        (Without::Status, "OPEN", None, "no-status", "No status"),
        (
            Without::Status,
            "OPEN",
            Some("REOPENED"),
            "no-status",
            "No status",
        ),
        (Without::Preview, "OPEN", None, "open", "Open"),
        (Without::Answer, "OPEN", None, "unread", "Unknown"),
        (Without::Status, "CLOSED", None, "closed", "Closed"),
        (
            Without::Status,
            "CLOSED",
            Some("COMPLETED"),
            "closed",
            "Closed",
        ),
        (
            Without::Preview,
            "CLOSED",
            Some("NOT_PLANNED"),
            "not-planned",
            "Not planned",
        ),
        (
            Without::Answer,
            "CLOSED",
            Some("DUPLICATE"),
            "duplicate",
            "Duplicate",
        ),
        (Without::Preview, "PAUSED", None, "unread", "Unknown"),
    ] {
        let status = of(None, without, state, reason);
        assert_eq!(
            (&*status.id.0, &*status.name),
            (id, name),
            "{state} {reason:?}"
        );
    }
}
