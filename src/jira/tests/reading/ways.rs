//! Where a story could go.

use super::*;
use crate::domain::{Status, StatusId, StoryKey};
use crate::jira::fake::writes::way;
use crate::ports::StoryWays;

const STATUSES: &str = "/rest/api/3/project/10200/statuses";
const WAYS: &str = "/rest/api/3/issue/PAY-1/transitions";

fn status(id: &str, name: &str) -> Status {
    Status {
        id: StatusId(id.into()),
        name: name.into(),
    }
}

async fn read(data: Data) -> (Reader, Result<StoryWays, PortError>) {
    let reader = Reader::new(data);
    let ways = reader.jira.story_ways(&StoryKey("PAY-1".into())).await;
    (reader, ways)
}

#[tokio::test(start_paused = true)]
async fn a_story_tells_its_statuses_and_its_ways() {
    let (reader, ways) = read(Data::scrum()).await;

    let expected = StoryWays {
        now: status("1", "To Do"),
        statuses: Some(vec![
            status("1", "To Do"),
            status("2", "In Progress"),
            status("3", "In Review"),
            status("4", "Done"),
        ]),
        ways: Some(vec![status("2", "In Progress"), status("4", "Done")]),
        stuck: None,
    };
    assert_eq!(ways, Ok(expected));
    let seen = reader.fake.seen();
    assert!(seen.iter().all(|request| request.method == "GET"));
}

#[tokio::test(start_paused = true)]
async fn a_way_back_to_the_same_status_is_none() {
    let mut data = Data::scrum();
    let mut again = way("71", "Again", Some("1"), ("1", "To Do"));
    again.looped = true;
    data.writes.ways = vec![again];

    let (_, ways) = read(data).await;

    assert_eq!(ways.expect("ways").ways, Some(Vec::new()));
}

/// Jira doesn't call this one looped, because it leads here from other statuses too.
#[tokio::test(start_paused = true)]
async fn a_way_from_everywhere_is_none_for_a_story_that_is_already_there() {
    let mut data = Data::scrum();
    data.writes.ways = vec![
        way("71", "To Do", None, ("1", "To Do")),
        way("72", "Done", None, ("4", "Done")),
    ];

    let (_, ways) = read(data).await;

    assert_eq!(ways.expect("ways").ways, Some(vec![status("4", "Done")]));
}

/// The documentation of Jira has another name for it than what Jira sends.
#[tokio::test(start_paused = true)]
async fn a_way_back_as_the_documentation_calls_it_is_none_either() {
    let mut data = Data::scrum();
    let back = json!({"id": "71", "name": "Again", "to": {"id": "3", "name": "In Review"},
        "looped": true, "isAvailable": true});
    let found = Reply::json(200, &json!({"transitions": [back]}));
    data.broken.insert(WAYS.into(), found);

    let (_, ways) = read(data).await;

    assert_eq!(ways.expect("ways").ways, Some(Vec::new()));
}

/// Each of them alone is not an empty list.
#[tokio::test(start_paused = true)]
async fn what_can_not_be_read_is_not_empty() {
    let nameless = json!({"transitions": [{"id": "21", "to": {"name": "In Review"}}]});
    let strange = [
        Reply::error(403, "No."),
        Reply::error(500, "Broken."),
        Reply::json(200, &json!({"values": 1})),
        Reply::json(200, &nameless),
    ];
    for reply in strange {
        let mut data = Data::scrum();
        data.broken.insert(WAYS.into(), reply.clone());
        let (_, ways) = read(data).await;
        let ways = ways.expect("the rest");
        assert_eq!(ways.ways, None);
        assert!(ways.statuses.is_some());

        let mut data = Data::scrum();
        data.broken.insert(STATUSES.into(), reply);
        let (_, ways) = read(data).await;
        let ways = ways.expect("the rest");
        assert_eq!(ways.statuses, None);
        assert!(ways.ways.is_some());
    }
}

#[tokio::test(start_paused = true)]
async fn an_unknown_work_type_has_unknown_statuses() {
    let mut data = Data::scrum();
    data.kinds.as_array_mut().expect("types").remove(1);

    let (_, ways) = read(data).await;

    assert_eq!(ways.expect("ways").statuses, None);
}

/// The word that stands for it elsewhere would look like a name that the team gave.
#[tokio::test(start_paused = true)]
async fn a_status_without_a_name_has_none() {
    let mut data = Data::scrum();
    data.kinds[1]["statuses"][2]["name"] = json!(" ");

    let (_, ways) = read(data).await;

    let statuses = ways.expect("ways").statuses.expect("statuses");
    assert_eq!(statuses[2], status("3", ""));
}

#[tokio::test(start_paused = true)]
async fn without_a_status_or_a_login_nothing_is_known() {
    let mut data = Data::scrum();
    data.set(1, "status", json!(null));
    assert!(read(data).await.1.is_err());

    for path in [WAYS, STATUSES] {
        let mut data = Data::scrum();
        data.broken.insert(path.into(), Reply::error(401, "No."));
        let (_, ways) = read(data).await;
        assert!(matches!(ways, Err(PortError::Login { .. })), "{ways:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_key_that_is_none_is_never_asked_for() {
    let reader = Reader::new(Data::scrum());

    let ways = reader.jira.story_ways(&StoryKey("PAY-1/../x".into())).await;

    assert!(matches!(ways, Err(PortError::Refused(_))), "{ways:?}");
    assert!(reader.fake.seen().is_empty());
}

/// Jira names it, but the user can't take it now.
#[tokio::test(start_paused = true)]
async fn a_way_that_is_closed_now_is_none() {
    let mut data = Data::scrum();
    let way = |id: &str, name: &str, is_open: bool| json!({"id": id, "to": {"id": id, "name": name}, "isAvailable": is_open});
    let ways = [way("2", "In Progress", true), way("3", "In Review", false)];
    let found = Reply::json(200, &json!({"transitions": ways}));
    data.broken.insert(WAYS.into(), found);

    let (_, ways) = read(data).await;

    let open = Some(vec![status("2", "In Progress")]);
    assert_eq!(ways.expect("ways").ways, open);
}
