//! Links between stories.

use super::*;

const KINDS: &str = "/rest/api/3/issueLinkType";

/// The stories that this one is linked to, with the relation.
fn links(reader: &Reader, number: u64) -> Vec<(String, String)> {
    let key = key(number).0;
    reader.fake.edit(|data| {
        let issue = data.issues.iter().find(|issue| issue.key == key);
        let links = issue.expect("the story").fields["issuelinks"].clone();
        let links = links.as_array().cloned().unwrap_or_default().into_iter();
        let links = links.map(|link| {
            let other = ["inwardIssue", "outwardIssue"].map(|side| link[side]["key"].as_str());
            let other = other.into_iter().flatten().next().expect("a key");
            let name = link["type"]["name"].as_str().expect("a name");
            (name.to_owned(), other.to_owned())
        });
        links.collect()
    })
}

fn relates_to(number: u64) -> (String, String) {
    ("Relates".into(), key(number).0)
}

async fn with_kinds(kinds: Option<Value>) -> Reader {
    let mut data = Data::scrum();
    data.forms.link_types = kinds;
    Reader::once(data).await.0
}

#[tokio::test(start_paused = true)]
async fn two_stories_are_linked_once() {
    let (reader, _) = Reader::once(Data::scrum()).await;

    // Nobody may know whether the first time has worked.
    for _ in 0..2 {
        assert_eq!(reader.jira.relate(&id(4), &key(1)).await, Ok(()));
    }

    assert_eq!(links(&reader, 4), [relates_to(1)]);
    assert_eq!(links(&reader, 1), [relates_to(4)]);
}

/// An administrator can rename the kind of the link, and the words that people see stay.
#[tokio::test(start_paused = true)]
async fn the_kind_of_the_link_is_found_by_its_words_too() {
    let words =
        json!({"id": "7", "name": "Verweis", "inward": "Relates to", "outward": "relates to"});
    let reader = with_kinds(Some(json!([words]))).await;

    assert_eq!(reader.jira.relate(&id(4), &key(1)).await, Ok(()));

    assert_eq!(links(&reader, 4), [("Verweis".into(), "PAY-1".into())]);
}

/// In another language, an administrator may have changed the words and not the name.
#[tokio::test(start_paused = true)]
async fn the_kind_of_the_link_is_found_by_its_name_if_no_words_fit() {
    let named =
        json!({"id": "7", "name": "Relates", "inward": "gehört zu", "outward": "gehört zu"});
    let reader = with_kinds(Some(json!([named]))).await;

    assert_eq!(reader.jira.relate(&id(4), &key(1)).await, Ok(()));

    assert_eq!(links(&reader, 4), [relates_to(1)]);
}

/// Any other one could say that a story blocks another.
#[tokio::test(start_paused = true)]
async fn without_that_kind_nothing_is_linked() {
    let kinds = json!([
        {"id": "1", "name": "Blocks", "inward": "is blocked by", "outward": "blocks"},
        {"id": "2", "name": "Cause", "inward": "relates to", "outward": "is the cause of"},
        {"id": "3", "name": "Effect", "inward": "is caused by", "outward": "relates to"},
    ]);
    let reader = with_kinds(Some(kinds)).await;

    let result = reader.jira.relate(&id(4), &key(1)).await;

    let why = "Jira has no kind of link that is called \"relates to\". Link the stories in your \
               browser.";
    assert_eq!(result, refused(why));
    assert_eq!(links(&reader, 4), []);
}

#[tokio::test(start_paused = true)]
async fn jiras_reason_is_told() {
    let reader = with_kinds(None).await;
    let result = reader.jira.relate(&id(4), &key(1)).await;
    assert_eq!(result, refused("Issue linking is currently disabled."));

    let (reader, _) = Reader::once(Data::scrum()).await;
    let result = reader.jira.relate(&id(4), &key(99)).await;
    let why = "Issue does not exist or you do not have permission to see it.";
    assert_eq!(result, refused(why));
}

/// It would be part of nothing that Jira knows.
#[tokio::test(start_paused = true)]
async fn an_odd_key_is_never_sent() {
    let (reader, _) = Reader::once(Data::scrum()).await;
    let before = reader.fake.seen().len();

    let result = reader
        .jira
        .relate(&id(4), &StoryKey("PAY-1/../x".into()))
        .await;

    assert!(matches!(result, Err(PortError::Refused(_))), "{result:?}");
    assert_eq!(reader.fake.seen().len(), before);
}

#[tokio::test(start_paused = true)]
async fn a_lost_answer_is_no_success() {
    let (reader, _) = Reader::once(Data::scrum()).await;
    reader.fake.edit(|data| {
        let broken = Reply::error(500, "Something broke.");
        data.broken.insert("/rest/api/3/issueLink".into(), broken);
    });

    let result = reader.jira.relate(&id(4), &key(1)).await;

    assert!(result.is_err(), "{result:?}");
    let asked = reader.fake.seen().into_iter();
    assert!(asked.filter(|seen| seen.url.path() == KINDS).count() >= 1);
}
