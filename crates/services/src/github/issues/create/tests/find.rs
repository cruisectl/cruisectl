//! The search for an issue whose answer got lost.

use std::collections::BTreeMap;

use jiff::SignedDuration;
use tokio::time::advance;

use super::*;
use crate::ports::LostTry;

const LOOK_THERE: &str = "GitHub didn't give all your issues since then, so look there first.";

fn ago(seconds: i64) -> Timestamp {
    Timestamp::now() - SignedDuration::from_secs(seconds)
}

pub(super) fn lost() -> LostStory {
    LostStory {
        project: "shop/pay".into(),
        tries: vec![LostTry {
            mark: Uuid::from_u128(7),
            at: Timestamp::now(),
        }],
        kind: "Issue".into(),
        title: "Round the totals".into(),
        text: TEXT.into(),
        fields: BTreeMap::new(),
    }
}

fn lost_with_all() -> LostStory {
    let NewStory { kind, fields, .. } = story_with_all();
    LostStory {
        kind,
        fields,
        ..lost()
    }
}

/// An issue of the user from so many seconds ago.
fn there(number: u64, seconds_ago: i64) -> Value {
    json!({
        "id": format!("I_{number}"),
        "number": number,
        "title": "Round the totals",
        "body": TEXT,
        "createdAt": ago(seconds_ago),
        "viewerDidAuthor": true,
        "repository": {"nameWithOwner": "shop/pay"},
        "labels": {"nodes": []},
        "assignees": {"nodes": []},
        "issueType": null,
    })
}

fn other(number: u64, seconds_ago: i64) -> Value {
    let changes = json!({"title": "Another one", "body": "Another text"});
    with(there(number, seconds_ago), &changes)
}

fn labels(names: &[&str]) -> Value {
    let nodes: Vec<_> = names.iter().map(|name| json!({"name": name})).collect();
    json!({"labels": {"nodes": nodes}})
}

fn having(issues: Vec<Value>) -> Shop {
    Shop {
        issues,
        ..Shop::default()
    }
}

fn looks_like(keys: &str) -> LostStoryFate {
    let (verb, them) = if keys.contains(" and ") {
        ("look", "them")
    } else {
        ("looks", "it")
    };
    LostStoryFate::Unsure(format!(
        "{keys} {verb} like it, but something is different, so look at {them} on GitHub first."
    ))
}

#[tokio::test(start_paused = true)]
async fn an_issue_is_found_again_after_a_lost_answer() {
    let world = World::new(Shop {
        lost: Some(Reply::text(502, "")),
        ..Shop::default()
    })
    .await;
    let lost = lost_with_all();
    assert_eq!(world.find(&lost).await, LostStoryFate::NotThere);
    let story = story_with_all();
    world.issues.create(&story).await.expect_err("no answer");
    advance(Duration::from_secs(120)).await;

    let (mark, found) = world.found(&lost).await;

    assert_eq!(mark, Uuid::from_u128(7));
    assert_eq!((&*found.id.0, found.key), ("I_100", key_of(100)));
    assert_eq!(found.left_out, [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn an_issue_that_was_found_says_what_it_lacks() {
    let world = World::new(Shop {
        drops: vec!["labels", "people", "type"],
        lost: Some(Reply::text(502, "")),
        ..Shop::default()
    })
    .await;
    let mut lost = lost_with_all();
    lost.fields.insert("parent".into(), json!({"key": "PAY-1"}));
    let story = story_with_all();
    world.issues.create(&story).await.expect_err("no answer");

    let (_, found) = world.found(&lost).await;

    assert_eq!(found.left_out, ["assignee", "labels", "type", "parent"]);
}

/// It never got there, since that comes after the answer.
#[tokio::test(start_paused = true)]
async fn an_issue_that_was_found_goes_onto_the_project() {
    let shop = |on_project: &[&str]| Shop {
        on_project: on_project.iter().map(ToString::to_string).collect(),
        ..having(vec![there(5, 0)])
    };
    let add = "AddIssue".to_string();
    let world = World::on_project(shop(&[])).await;
    assert_eq!(world.found(&lost()).await.1.left_out, [""; 0]);
    assert_eq!(world.get(|shop| shop.on_project.clone()), ["I_5"]);
    // It can be archived there.
    let world = World::on_project(shop(&["I_5"])).await;
    assert_eq!(world.found(&lost()).await.1.left_out, [""; 0]);
    assert!(!world.asked().contains(&add));

    for (name, broken) in [
        ("AddIssue", lacks_scope("project")),
        ("ProjectFields", lacks_scope("read:project")),
    ] {
        let world = World::on_project(shop(&[])).await;
        world.edit(|shop| shop.broken = [(name, broken)].into());
        assert_eq!(world.found(&lost()).await.1.left_out, ["project"]);
    }
    let world = World::on_project(Shop {
        can_update: false.into(),
        ..shop(&[])
    })
    .await;
    assert_eq!(world.found(&lost()).await.1.left_out, ["project"]);
    assert!(!world.asked().contains(&add));
}

#[tokio::test(start_paused = true)]
async fn only_an_own_issue_since_then_counts() {
    let changed = |changes: Value| with(there(5, 0), &changes);
    let windows = format!("{}\r\n", TEXT.replace('\n', "\r\n"));
    for (issue, is_it) in [
        (there(5, 0), true),
        (changed(json!({"body": windows})), true),
        (there(5, 3), true),
        (there(5, 60), false),
        (changed(json!({"viewerDidAuthor": false})), false),
        (other(5, 0), false),
    ] {
        let world = World::new(having(vec![issue.clone()])).await;
        let found = world.find(&lost()).await;
        assert_eq!(matches!(found, LostStoryFate::There(..)), is_it, "{issue}");
        assert_eq!(found == LostStoryFate::NotThere, !is_it, "{issue}");
    }
}

/// Otherwise the user would create it twice.
#[tokio::test(start_paused = true)]
async fn an_issue_that_was_changed_since_is_named() {
    for change in [
        json!({"title": "Payments: Round the totals"}),
        json!({"body": format!("{TEXT}\n\n- [ ] triaged")}),
    ] {
        let world = World::new(having(vec![with(there(5, 0), &change)])).await;
        assert_eq!(world.find(&lost()).await, looks_like("shop/pay#5"));
    }
    // Two issues without a text have nothing in common yet.
    let empty = with(other(5, 0), &json!({"body": ""}));
    let world = World::new(having(vec![empty])).await;
    let lost = LostStory {
        text: String::new(),
        ..lost()
    };
    assert_eq!(world.find(&lost).await, LostStoryFate::NotThere);
}

/// Such as two checklists with the same title for two releases.
#[tokio::test(start_paused = true)]
async fn an_issue_with_another_type_or_other_labels_is_not_taken_for_it() {
    let bug = json!({"issueType": {"name": "Bug"}});
    let feature = json!({"issueType": {"name": "Feature"}});
    let same = |change| (change, true);
    for (lost, issues) in [
        (
            lost(),
            vec![
                (bug.clone(), false),
                (json!({"issueType": {"name": "Issue"}}), true),
                (labels(&["tax"]), false),
            ],
        ),
        (
            lost_with_all(),
            vec![
                (feature, false),
                (labels(&["tax"]), false),
                (labels(&["later"]), false),
                same(bug),
                same(labels(&["Tax", "bug"])),
                // A workflow gives one to each new issue.
                same(labels(&["bug", "tax", "new"])),
            ],
        ),
    ] {
        for (change, is_it) in issues {
            let world = World::new(having(vec![with(there(5, 0), &change)])).await;
            let found = world.find(&lost).await;
            assert_eq!(matches!(found, LostStoryFate::There(..)), is_it, "{change}");
            assert_eq!(found == looks_like("shop/pay#5"), !is_it, "{change}");
        }
    }
    // The other one doesn't keep it from being found.
    let issues = vec![there(5, 0), with(there(6, 0), &labels(&["tax"]))];
    let world = World::new(having(issues)).await;
    assert_eq!(world.found(&lost()).await.1.key, key_of(5));
}

/// The marks tell what the user has typed since the try that worked.
#[tokio::test(start_paused = true)]
async fn the_mark_is_that_of_the_try_that_made_the_issue() {
    let at = |mark, seconds| LostTry {
        mark: Uuid::from_u128(mark),
        at: ago(seconds),
    };
    for (created, mark) in [(890, 1), (590, 2), (290, 3)] {
        let world = World::new(having(vec![there(5, created)])).await;
        let lost = LostStory {
            tries: vec![at(1, 900), at(2, 600), at(3, 300)],
            ..lost()
        };
        assert_eq!(world.found(&lost).await.0, Uuid::from_u128(mark));
    }
}

#[tokio::test(start_paused = true)]
async fn the_look_goes_back_to_the_first_try() {
    // Those from before that aren't read.
    let old = [there(8, 990), there(9, 980), there(10, 970)];
    let new = [there(1, 900), there(2, 100)];
    let new = new
        .into_iter()
        .chain([3, 4, 5].map(|number| other(number, 10)));
    let world = World::new(having(old.into_iter().chain(new).collect())).await;
    let since = |seconds| LostStory {
        tries: vec![LostTry {
            mark: Uuid::from_u128(7),
            at: ago(seconds),
        }],
        ..lost()
    };
    assert_eq!(world.found(&since(200)).await.1.key, key_of(2));
    assert_eq!(world.asked(), ["IssuesSince"; 3]);
    assert_eq!(world.find(&since(50)).await, LostStoryFate::NotThere);
}

#[tokio::test(start_paused = true)]
async fn several_issues_that_fit_are_named() {
    let world = World::new(having(vec![there(5, 0), there(6, 0)])).await;
    let why = "shop/pay#6 and shop/pay#5 have the same title and text, so look at them on \
               GitHub first.";
    assert_eq!(world.find(&lost()).await, LostStoryFate::Unsure(why.into()));

    let similar = |number| with(there(number, 0), &json!({"body": "Another text"}));
    for (count, keys) in [
        (2, "shop/pay#6 and shop/pay#5"),
        (3, "shop/pay#7, shop/pay#6 and shop/pay#5"),
        (5, "shop/pay#9, shop/pay#8, shop/pay#7 and 2 more"),
    ] {
        let world = World::new(having((5..5 + count).map(similar).collect())).await;
        assert_eq!(world.find(&lost()).await, looks_like(keys));
    }
}

/// The user would look at the named ones only, and create it a second time.
#[tokio::test(start_paused = true)]
async fn a_list_with_gaps_is_also_mentioned_beside_an_issue_that_fits() {
    let similar = with(there(5, 0), &json!({"body": "Another text"}));
    let several = "shop/pay#6 and shop/pay#5 have the same title and text, so look at them on \
                   GitHub first.";
    let LostStoryFate::Unsure(one) = looks_like("shop/pay#5") else {
        unreachable!()
    };
    let hidden = |mut issues: Vec<Value>| {
        issues.push(Value::Null);
        issues
    };
    let too_many = (0..50).map(|number| other(number, 0));
    let too_many = too_many.chain([similar.clone()]).collect();
    for (issues, why) in [
        (hidden(vec![similar]), &*one),
        (hidden(vec![there(5, 0), there(6, 0)]), several),
        (too_many, "shop/pay#5"),
    ] {
        let world = World::new(having(issues)).await;
        let LostStoryFate::Unsure(text) = world.find(&lost()).await else {
            panic!("should be unsure")
        };
        assert!(text.starts_with(why), "{text}");
        let more = " There can be more, since GitHub didn't give all your issues.";
        assert!(text.ends_with(more), "{text}");
    }
}

/// A new issue moves the others onto the next page while they are read.
#[tokio::test(start_paused = true)]
async fn an_issue_that_is_on_two_pages_counts_once() {
    let similar = with(there(5, 0), &json!({"body": "Another text"}));
    for (issue, is_it) in [(there(5, 0), true), (similar, false)] {
        let issues = vec![other(4, 0), issue, other(6, 0)];
        let world = World::new(Shop {
            overlap: 1,
            ..having(issues)
        })
        .await;
        let found = world.find(&lost()).await;
        assert_eq!(matches!(found, LostStoryFate::There(..)), is_it);
        assert_eq!(found == looks_like("shop/pay#5"), !is_it);
    }
}

/// GitHub finds nothing under the old name.
#[tokio::test(start_paused = true)]
async fn whoever_has_another_name_now_finds_the_issue_too() {
    let world = World::new(Shop {
        renamed: Some("alexandra"),
        ..having(vec![there(5, 0)])
    })
    .await;
    assert_eq!(world.found(&lost()).await.1.key, key_of(5));
    assert_eq!(world.asked(), ["IssuesSince"; 2]);
}

#[tokio::test(start_paused = true)]
async fn an_issue_that_github_may_hide_is_not_called_missing() {
    let unsure = LostStoryFate::Unsure(LOOK_THERE.into());
    let world = World::new(having(vec![Value::Null])).await;
    assert_eq!(world.find(&lost()).await, unsure);

    let world = World::new(having(vec![other(5, 0)])).await;
    let denied = vec![("FORBIDDEN", "repository.issues")];
    world.edit(|shop| _ = shop.errors.insert("IssuesSince", denied));
    let LostStoryFate::Unsure(why) = world.find(&lost()).await else {
        panic!("should be unsure")
    };
    assert!(
        why.starts_with(LOOK_THERE) && why.len() > LOOK_THERE.len(),
        "{why}"
    );

    let world = World::new(having((0..50).map(|number| other(number, 0)).collect())).await;
    assert_eq!(world.find(&lost()).await, unsure);

    for page in [
        json!({"hasNextPage": true, "endCursor": null}),
        json!({"hasNextPage": true, "endCursor": "same"}),
    ] {
        let issues = json!({"pageInfo": page, "nodes": []});
        let answer = json!({"viewer": {"login": "alex"}, "repository": {"issues": issues}});
        let world = World::new(Shop::default()).await;
        world.edit(|shop| shop.broken = [("IssuesSince", Reply::graph(&answer, &[]))].into());
        assert_eq!(world.find(&lost()).await, unsure);
        assert!(world.asked().len() <= 2);
    }
}

#[tokio::test(start_paused = true)]
async fn a_search_ends_before_nobody_waits_for_it_any_more() {
    let world = World::new(Shop {
        takes: Duration::from_secs(5),
        ..having((0..50).map(|number| other(number, 0)).collect())
    })
    .await;
    let start = Instant::now();
    world
        .issues
        .find_created(&lost())
        .await
        .expect_err("too slow");
    assert!(start.elapsed() < CHANGE_LIMIT, "{:?}", start.elapsed());

    let world = World::on_project(Shop {
        slow: [("AddIssue", Duration::from_secs(30))].into(),
        ..having(vec![there(5, 0)])
    })
    .await;
    let start = Instant::now();
    assert_eq!(world.found(&lost()).await.1.left_out, ["project"]);
    assert!(start.elapsed() < CHANGE_LIMIT, "{:?}", start.elapsed());
}
