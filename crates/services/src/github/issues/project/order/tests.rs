//! The order and the sprints of a Project, changed at a GitHub that has one. Time is paused.

use std::time::Duration;

use serde_json::{Value, json};

use crate::domain::{IssueId, Spot, Story, StoryKey, ranked};
use crate::github::fake::{Data, GitHubReply, Reply};
use crate::github::issues::Issues;
use crate::github::issues::project::tests::{
    Shop, World, in_sprint, item, iteration, of, other, sprints, todo, with_sprints,
};
use crate::github::issues::tests::{closed, issue, with};
use crate::github::tests::start;
use crate::http::fake::Seen;
use crate::ports::{
    Jira, JiraData, Moving, Place, PortError, RankMove, Refusal, SprintMove, Unplanned,
};

const NOT_SAID: &str = "GitHub didn't say where this issue is now, so it wasn't moved.";
const HIDDEN: &str = "partial-results; organizations=21955855";

fn key(number: u32) -> StoryKey {
    StoryKey(format!("shop/pay#{number}"))
}

fn keys(numbers: &[u32]) -> Vec<StoryKey> {
    numbers.iter().copied().map(key).collect()
}

fn todos(numbers: &[u32]) -> Vec<Value> {
    numbers.iter().copied().map(todo).collect()
}

fn now() -> Value {
    iteration("now", "Sprint 8", 3)
}

fn next() -> Value {
    iteration("next", "Sprint 9", -11)
}

/// These issues are in the sprint that runs.
fn running(numbers: &[u32]) -> Vec<Value> {
    let numbers = numbers.iter().copied();
    numbers.map(|it| in_sprint(issue(it), &now())).collect()
}

/// A pull request, which the board shows with its story.
fn pull_request(id: &str) -> Value {
    other(
        "PULL_REQUEST",
        &json!({"__typename": "PullRequest", "id": id}),
    )
}

impl World {
    async fn stories(&self) -> Vec<Story> {
        self.look().await.stories
    }

    /// The board as GitHub has it now.
    async fn look(&self) -> JiraData {
        self.issues.try_login_again();
        self.all().await.data.expect("data")
    }

    async fn sprint(&self, name: &str) -> Option<u64> {
        let data = self.look().await;
        let sprint = data.sprints.iter().find(|sprint| sprint.name == name);
        Some(sprint.expect("a sprint").id)
    }

    /// The numbers of the issues in this sprint, or in the backlog.
    async fn list(&self, sprint: Option<u64>) -> Vec<StoryKey> {
        ranked(&self.stories().await, sprint)
    }

    /// What the user does with this board.
    async fn wish(&self, number: u32, place: Place) -> RankMove {
        let expected = Spot::of(&self.stories().await, &key(number));
        RankMove {
            id: IssueId(format!("I_{number}")),
            key: key(number),
            place,
            expected: expected.expect("on the board"),
        }
    }

    async fn rank(&self, number: u32, place: Place) -> Result<(), PortError> {
        self.issues.rank(&self.wish(number, place).await).await
    }

    async fn refusal(&self, wish: &RankMove) -> String {
        match self.issues.rank(wish).await {
            Err(PortError::Refused(why) | PortError::NotSent(why)) => why,
            other => panic!("not refused: {other:?}"),
        }
    }

    async fn plan(
        &self,
        numbers: &[u32],
        from: Option<u64>,
        to: Option<u64>,
    ) -> Result<Vec<Refusal>, Unplanned> {
        let moving = |number: &u32| Moving {
            id: IssueId(format!("I_{number}")),
            key: key(*number),
            expected: from,
        };
        let stories = numbers.iter().map(moving).collect();
        self.issues.set_sprint(&SprintMove { stories, to }).await
    }

    /// The names of the changes so far.
    fn changes(&self) -> Vec<String> {
        let mut all = self.asked();
        all.retain(|name| ["Rank", "Plan", "Unplan"].contains(&&**name));
        all
    }

    /// Waits until the first change is on its way.
    async fn first_change(&self) {
        for _ in 0..2000 {
            if !self.changes().is_empty() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("no change was sent");
    }

    /// All items of the Project in their order, also those that the board doesn't show.
    fn order(&self) -> Vec<String> {
        let shop = self.shop.lock().expect("lock");
        let ids = shop.items.iter().map(|item| item["content"]["id"].as_str());
        ids.map(|id| id.unwrap_or("-").to_string()).collect()
    }
}

fn refused(number: u32, why: &str) -> Refusal {
    Refusal {
        key: key(number),
        why: why.into(),
    }
}

#[tokio::test(start_paused = true)]
async fn an_issue_gets_another_place_in_the_project() {
    for (number, place, after) in [
        (4, Place::Before(key(2)), [1, 4, 2, 3]),
        (3, Place::Before(key(1)), [3, 1, 2, 4]),
        (1, Place::After(key(4)), [2, 3, 4, 1]),
        (1, Place::Before(key(3)), [2, 1, 3, 4]),
        (4, Place::After(key(1)), [1, 4, 2, 3]),
    ] {
        let world = World::new(of(todos(&[1, 2, 3, 4]))).await;
        assert_eq!(world.rank(number, place.clone()).await, Ok(()));
        assert_eq!(world.list(None).await, keys(&after), "{number} {place:?}");
        assert_eq!(world.changes(), ["Rank"]);
    }
}

/// The Project has one order for all, and the user sees only a part of it.
#[tokio::test(start_paused = true)]
async fn an_issue_goes_right_before_the_other_one_whatever_is_hidden_there() {
    let old = closed(9, 24 * 30);
    let world = World::new(of(vec![
        todo(1),
        pull_request("PR_1"),
        todo(2),
        item(old, &json!({})),
        todo(3),
    ]))
    .await;
    assert_eq!(world.rank(3, Place::Before(key(2))).await, Ok(()));
    assert_eq!(world.order(), ["I_1", "PR_1", "I_3", "I_2", "I_9"]);
    assert_eq!(world.rank(1, Place::Before(key(2))).await, Ok(()));
    assert_eq!(world.order(), ["PR_1", "I_3", "I_1", "I_2", "I_9"]);
}

#[tokio::test(start_paused = true)]
async fn a_place_is_one_in_the_same_sprint() {
    let mut items = running(&[1, 2]);
    items.insert(1, todo(5));
    items.push(todo(6));
    items.extend(running(&[3]));
    let world = World::new(with_sprints(items)).await;
    let sprint = world.sprint("Sprint 8").await;
    assert_eq!(world.rank(3, Place::Before(key(2))).await, Ok(()));
    assert_eq!(world.list(sprint).await, keys(&[1, 3, 2]));
    assert_eq!(world.list(None).await, keys(&[5, 6]));

    let other = world.wish(3, Place::Before(key(5))).await;
    let why = "shop/pay#5 is in another list. Look at the board again.";
    assert_eq!(world.refusal(&other).await, why);
    assert_eq!(world.changes(), ["Rank"]);
}

#[tokio::test(start_paused = true)]
async fn an_issue_that_somebody_else_moved_stays_there() {
    let world = World::new(with_sprints(running(&[1, 2, 3, 4]))).await;
    let wish = world.wish(2, Place::After(key(4))).await;
    world.edit(|shop| shop.items.swap(1, 2));
    world.edit(|shop| shop.items.swap(2, 3));
    let changed = |now: &str| Err(PortError::Changed { now: now.into() });
    let now = "Sprint 8 (at the end)";
    assert_eq!(world.issues.rank(&wish).await, changed(now));

    let wish = world.wish(1, Place::After(key(2))).await;
    world.edit(|shop| shop.items[0]["values"]["Iteration"] = Value::Null);
    let now = "the backlog (at the end)";
    assert_eq!(world.issues.rank(&wish).await, changed(now));
    assert!(world.changes().is_empty());
}

/// Then it was the other one that moved.
#[tokio::test(start_paused = true)]
async fn one_new_neighbor_is_no_other_place() {
    let world = World::new(of(todos(&[1, 2, 3, 4]))).await;
    let wish = world.wish(2, Place::Before(key(1))).await;
    world.edit(|shop| shop.items.swap(2, 3));
    assert_eq!(world.issues.rank(&wish).await, Ok(()));
    assert_eq!(world.list(None).await, keys(&[2, 1, 4, 3]));
}

/// It would only get between the issue and what is hidden there.
#[tokio::test(start_paused = true)]
async fn an_issue_that_is_there_already_is_left_alone() {
    let items = vec![todo(1), pull_request("PR_1"), todo(2)];
    let world = World::new(of(items)).await;
    for (number, place) in [
        (1, Place::Before(key(2))),
        (2, Place::After(key(1))),
        (2, Place::Before(key(2))),
    ] {
        assert_eq!(world.rank(number, place).await, Ok(()));
    }
    assert!(world.changes().is_empty());
}

/// The end is behind whichever is last now.
#[tokio::test(start_paused = true)]
async fn an_issue_goes_to_the_end_although_the_last_one_left() {
    let world = World::new(of(todos(&[1, 2, 3, 4]))).await;
    let to_end = world.wish(1, Place::After(key(4))).await;
    world.edit(|shop| drop(shop.items.pop()));
    assert_eq!(world.issues.rank(&to_end).await, Ok(()));
    assert_eq!(world.list(None).await, keys(&[2, 3, 1]));

    let gone = world.wish(1, Place::Before(key(2))).await;
    world.edit(|shop| drop(shop.items.remove(0)));
    let why = "shop/pay#2 is in another list. Look at the board again.";
    assert_eq!(world.refusal(&gone).await, why);
}

#[tokio::test(start_paused = true)]
async fn an_issue_that_left_the_project_is_not_ranked() {
    let gone = "shop/pay#1 isn't in the Project any more, so it wasn't moved. Sync to see that.";
    let hidden = other("REDACTED", &Value::Null);
    for (instead, why) in [
        (None, gone),
        (Some(pull_request("PR_1")), gone),
        (Some(hidden), NOT_SAID),
        (Some(Value::Null), NOT_SAID),
    ] {
        let world = World::new(of(todos(&[1, 2, 3]))).await;
        let wish = world.wish(1, Place::After(key(3))).await;
        world.edit(|shop| {
            shop.items.remove(0);
            shop.items.extend(instead);
        });
        assert_eq!(world.refusal(&wish).await, why);
        assert!(world.changes().is_empty());
    }
}

/// Its ID stays the same.
#[tokio::test(start_paused = true)]
async fn an_issue_that_went_to_another_repo_is_not_moved() {
    let world = World::new(with_sprints(running(&[1, 2, 3]))).await;
    let sprint = world.sprint("Sprint 8").await;
    let wish = world.wish(1, Place::After(key(3))).await;
    let moved = with(
        issue(1),
        &json!({"repository": {"nameWithOwner": "shop/web"}}),
    );
    world.edit(|shop| shop.items[0] = in_sprint(moved, &now()));
    let why = "shop/pay#1 is shop/web#1 now, so it wasn't moved. Sync to see it.";
    assert_eq!(world.refusal(&wish).await, why);
    let planned = world.plan(&[1], sprint, None).await;
    assert_eq!(planned, Ok(vec![refused(1, why)]));
    assert!(world.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_long_project_is_read_to_its_end() {
    let numbers: Vec<_> = (1..=230).collect();
    let world = World::new(of(todos(&numbers))).await;
    let wish = world.wish(2, Place::After(key(230))).await;
    let before = world.asked().len();
    assert_eq!(world.issues.rank(&wish).await, Ok(()));
    let asked = world.asked()[before..].to_vec();
    let expected = [
        "ProjectFields",
        "ProjectOrder",
        "ProjectOrder",
        "ProjectOrder",
        "Rank",
    ];
    assert_eq!(asked, expected);
    assert_eq!(world.list(None).await.last(), Some(&key(2)));
}

/// An issue that somebody moves down between two pages is on both.
#[tokio::test(start_paused = true)]
async fn an_issue_on_two_pages_counts_where_it_is_now() {
    let numbers: Vec<_> = (1..=130).collect();
    let world = World::new(of(todos(&numbers))).await;
    let wish = world.wish(50, Place::After(key(1))).await;
    world.edit(|shop| {
        shop.then = Some(|shop| {
            let one = shop.items.remove(49);
            shop.items.insert(119, one);
        });
    });
    let now = "the board (before shop/pay#121)".into();
    let ranked = world.issues.rank(&wish).await;
    assert_eq!(ranked, Err(PortError::Changed { now }));
}

/// What was read first can be wrong by then.
#[tokio::test(start_paused = true)]
async fn nothing_is_sent_after_a_long_look() {
    let numbers: Vec<_> = (1..=350).collect();
    let world = World::new(of(todos(&numbers))).await;
    let wish = world.wish(2, Place::Before(key(1))).await;
    world.edit(|shop| shop.takes = Duration::from_secs(3));
    let ranked = world.issues.rank(&wish).await;
    assert!(matches!(ranked, Err(PortError::NotSent(_))), "{ranked:?}");
    assert!(world.changes().is_empty());
}

/// Changes go out one after another, so the second one has to wait.
#[tokio::test(start_paused = true)]
async fn a_change_that_waits_for_too_long_is_not_sent() {
    let world = World::new(of(todos(&[1, 2, 3]))).await;
    let first = world.wish(3, Place::Before(key(1))).await;
    let second = world.wish(2, Place::Before(key(1))).await;
    world.edit(|shop| shop.takes = Duration::from_secs(2));
    let (first, second) = tokio::join!(world.issues.rank(&first), world.issues.rank(&second));
    assert_eq!(first, Ok(()));
    assert!(matches!(second, Err(PortError::NotSent(_))), "{second:?}");
    assert_eq!(world.changes(), ["Rank"]);
}

/// Then the answer has no sprints, and all issues would look like those of the backlog.
#[tokio::test(start_paused = true)]
async fn another_field_for_the_sprints_stops_a_change() {
    let world = World::new(with_sprints(running(&[1, 2, 3]))).await;
    let wish = world.wish(1, Place::After(key(3))).await;
    for id in [Value::Null, json!({}), json!({"id": "F_other"})] {
        world.edit(|shop| drop(shop.new_ids.insert("sprint", id)));
        let why = "The fields of the Project changed while they were read. They are read again \
                   soon.";
        assert_eq!(world.refusal(&wish).await, why);
    }
}

/// Otherwise the neighbors would differ, and nothing could be moved.
#[tokio::test(start_paused = true)]
async fn the_order_has_the_same_lists_as_the_board() {
    let mut random = fastrand::Rng::with_seed(7);
    let mut compared = 0;
    for _ in 0..150 {
        let count = random.u32(1..9);
        let items = (1..=count).map(|number| {
            let of_issue = match random.u32(0..6) {
                0 => return pull_request(&format!("PR_{number}")),
                1 => closed(number, 24 * 30),
                2 => closed(number, 5),
                _ => issue(number),
            };
            match random.u32(0..6) {
                0 => in_sprint(of_issue, &iteration("old", "Sprint 7", 17)),
                1 | 2 => in_sprint(of_issue, &now()),
                3 => in_sprint(of_issue, &next()),
                _ => item(of_issue, &json!({})),
            }
        });
        let items = items.collect();
        let mut shop = of(items);
        match random.u32(0..4) {
            0 => {}
            1 => shop.fields.push(sprints(&[])),
            _ => shop = with_sprints(shop.items),
        }
        let world = World::new(shop).await;
        let stories = world.stories().await;
        for story in &stories {
            let expected = Spot::of(&stories, &story.key).expect("on the board");
            // Both neighbors have to be the same, so each of them is asked about alone.
            let nobody = Some(StoryKey("nobody#1".into()));
            for expected in [
                Spot {
                    previous: nobody.clone(),
                    ..expected.clone()
                },
                Spot {
                    next: nobody.clone(),
                    ..expected.clone()
                },
            ] {
                let wish = RankMove {
                    id: story.id.clone(),
                    key: story.key.clone(),
                    place: Place::Before(story.key.clone()),
                    expected,
                };
                assert_eq!(world.issues.rank(&wish).await, Ok(()), "{stories:#?}");
                compared += 1;
            }
        }
    }
    assert!(compared > 500, "{compared}");
}

/// The board has no sprints then, and shows closed issues in its columns.
#[tokio::test(start_paused = true)]
async fn old_sprints_alone_make_no_sprints() {
    let old = |issue| in_sprint(issue, &iteration("old", "Sprint 7", 17));
    let done = |number| item(closed(number, 5), &json!({}));
    let long_ago = with_sprints(vec![
        old(closed(1, 24 * 30)),
        todo(2),
        done(3),
        todo(4),
        done(5),
    ]);
    let mut all_over = of(vec![old(issue(2)), done(3), todo(4), done(5)]);
    all_over.fields.push(sprints(&[]));
    for shop in [long_ago, all_over] {
        let world = World::new(shop).await;
        assert_eq!(world.list(None).await, keys(&[2, 3, 4, 5]));
        assert_eq!(world.rank(4, Place::Before(key(2))).await, Ok(()));
        assert_eq!(world.list(None).await, keys(&[4, 2, 3, 5]));
    }
}

/// The board has no more either.
#[tokio::test(start_paused = true)]
async fn a_huge_project_is_read_as_far_as_the_board_shows_it() {
    let numbers: Vec<_> = (1..=1150).collect();
    let world = World::new(of(todos(&numbers))).await;
    let wish = world.wish(2, Place::After(key(1000))).await;
    let before = world.asked().len();
    assert_eq!(world.issues.rank(&wish).await, Ok(()));
    let asked = world.asked()[before..].to_vec();
    assert_eq!(
        asked.iter().filter(|name| **name == "ProjectOrder").count(),
        10
    );
    assert_eq!(world.order()[998..1001], ["I_1000", "I_2", "I_1001"]);
}

/// It leaves them out without a word where they should be.
#[tokio::test(start_paused = true)]
async fn an_issue_that_github_may_hide_is_not_called_gone() {
    let beside = vec![("FORBIDDEN", "repositoryOwner.planningStatuses")];
    for errors in [Vec::new(), beside] {
        let world = World::new(of(todos(&[1, 2]))).await;
        let wish = world.wish(1, Place::After(key(2))).await;
        world.edit(|shop| {
            shop.items.remove(0);
            shop.errors = errors;
            let page = shop.items(&json!({"first": 100, "hasSprint": false}));
            shop.broken_items = Some(page.header("X-GitHub-SSO", HIDDEN));
        });
        assert_eq!(world.refusal(&wish).await, NOT_SAID);
    }
}

#[tokio::test(start_paused = true)]
async fn an_issue_that_the_last_look_may_hide_is_not_called_gone() {
    let gone = "isn't in the Project any more";
    for (header, errors, why) in [
        (None, vec![], gone),
        (None, vec![("FORBIDDEN", "other")], gone),
        (Some(HIDDEN), vec![], NOT_SAID),
        (Some(HIDDEN), vec![("FORBIDDEN", "other")], NOT_SAID),
        (Some(HIDDEN), vec![("NOT_FOUND", "nodes.0")], gone),
    ] {
        let world = long().await;
        let sprint = world.sprint("Sprint 8").await;
        world.edit(|shop| {
            let look = Reply::graph(&json!({"nodes": [null]}), &errors);
            shop.broken_again = Some(match header {
                Some(hidden) => look.header("X-GitHub-SSO", hidden),
                None => look,
            });
        });
        let planned = world.plan(&[11], None, sprint).await;
        let said = format!("{planned:?}");
        assert!(said.contains(why), "{header:?} {errors:?}: {said}");
        assert!(world.changes().is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn a_sprint_that_github_does_not_tell_stops_every_change() {
    let world = World::new(with_sprints(running(&[1, 2, 3]))).await;
    let wish = world.wish(1, Place::After(key(3))).await;
    let sprint = world.sprint("Sprint 8").await;
    let path = "repositoryOwner.projectV2.items.nodes.1.sprint";
    world.edit(|shop| {
        shop.items[1]["values"]["Iteration"] = Value::Null;
        shop.errors = vec![("FORBIDDEN", path)];
    });
    let why = "GitHub didn't give all sprints of the Project. GitHub doesn't let your login \
               do this: Something is FORBIDDEN";
    assert_eq!(world.refusal(&wish).await, why);
    let planned = world.plan(&[1], sprint, None).await;
    assert_eq!(planned, Err(PortError::NotSent(why.into()).into()));
    assert!(world.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_change_without_an_answer_may_have_been_made() {
    let nothing = Reply::json(200, &json!({"data": {"made": null}}));
    for lost in [Reply::text(200, "?"), nothing, Reply::text(502, "")] {
        let world = World::new(of(todos(&[1, 2]))).await;
        world.edit(|shop| shop.lost = Some(lost));
        let ranked = world.rank(2, Place::Before(key(1))).await;
        assert!(matches!(ranked, Err(PortError::NoAnswer(_))), "{ranked:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_login_that_may_only_read_projects_hears_what_it_lacks() {
    let message = "Your token has not been granted the required scopes to execute this query. The \
                   'updateProjectV2ItemPosition' field requires one of the following scopes: \
                   ['project'], but your token has only been granted the: ['read:project'] scopes.";
    let error = json!({"type": "INSUFFICIENT_SCOPES", "message": message});
    let world = World::new(with_sprints(running(&[1, 2]))).await;
    let refusal = Reply::json(200, &json!({"errors": [error]}));
    world.edit(|shop| shop.refusal = Some(refusal));
    let ranked = world.rank(2, Place::Before(key(1))).await;
    let error = ranked.expect_err("refused").to_string();
    assert!(error.contains("gh auth refresh -s project"), "{error}");

    let sprint = world.sprint("Sprint 8").await;
    let planned = world.plan(&[1, 2], sprint, None).await;
    let planned = planned.expect_err("refused");
    assert_eq!(planned.refused, []);
    let error = planned.error.to_string();
    assert!(error.contains("gh auth refresh -s project"), "{error}");
}

/// The board can still show it.
#[tokio::test(start_paused = true)]
async fn nothing_moves_in_a_project_that_nobody_can_read() {
    let world = World::new(with_sprints(running(&[1, 2]))).await;
    let wish = world.wish(2, Place::Before(key(1))).await;
    let sprint = world.sprint("Sprint 8").await;
    let gone = json!({"data": {"repositoryOwner": {"projectV2": null}}});
    world.edit(|shop| shop.broken = Some(Reply::json(200, &gone)));
    let why = world.refusal(&wish).await;
    assert!(why.starts_with("The Project shop/7 can't be read"), "{why}");
    let planned = world.plan(&[1], sprint, None).await;
    assert_eq!(planned, Err(PortError::Refused(why).into()));
}

/// GitHub has neither for the issues of a repo.
#[tokio::test(start_paused = true)]
async fn without_a_project_there_is_nothing_to_change() {
    let data = Data::default().person("ghp_made-up-by-alex", 101, "alex");
    let (_fake, client) = start(data).await;
    let issues = Issues::new(client, vec!["shop/pay".into()]);
    let (id, key) = (IssueId("I_1".into()), key(1));
    let wish = RankMove {
        id: id.clone(),
        key: key.clone(),
        place: Place::Before(StoryKey("shop/pay#2".into())),
        expected: Spot::default(),
    };
    let why = "Issues have an order and sprints only in a Project. Add yours to the settings, \
               under [issues].";
    let error = PortError::NotSent(why.into());
    assert_eq!(issues.rank(&wish).await, Err(error.clone()));
    let moving = Moving {
        id,
        key,
        expected: None,
    };
    let change = SprintMove {
        stories: vec![moving],
        to: Some(3),
    };
    assert_eq!(issues.set_sprint(&change).await, Err(error.into()));
}

/// Eight issues of the backlog, between and behind two of the sprint.
fn mixed() -> Shop {
    let mut items = running(&[1]);
    items.extend(todos(&[11, 12, 13]));
    items.extend(running(&[2]));
    items.extend(todos(&[14, 15, 16, 17, 18]));
    with_sprints(items)
}

#[tokio::test(start_paused = true)]
async fn issues_go_to_the_end_of_a_sprint_in_their_order() {
    let world = World::new(mixed()).await;
    let sprint = world.sprint("Sprint 8").await;
    let planned = world.plan(&[14, 12, 11], None, sprint).await;
    assert_eq!(planned, Ok(Vec::new()));
    assert_eq!(world.list(sprint).await, keys(&[1, 2, 14, 12, 11]));
    assert_eq!(world.list(None).await, keys(&[13, 15, 16, 17, 18]));
    assert_eq!(world.changes(), ["Plan"]);
}

#[tokio::test(start_paused = true)]
async fn issues_go_back_to_the_end_of_the_backlog() {
    let world = World::new(mixed()).await;
    let sprint = world.sprint("Sprint 8").await;
    assert_eq!(world.plan(&[2, 1], sprint, None).await, Ok(Vec::new()));
    let backlog = keys(&[11, 12, 13, 14, 15, 16, 17, 18, 2, 1]);
    assert_eq!(world.list(None).await, backlog);
    assert_eq!(world.changes(), ["Unplan"]);
}

#[tokio::test(start_paused = true)]
async fn the_first_issue_of_a_sprint_keeps_its_place_in_the_project() {
    let world = World::new(mixed()).await;
    let sprint = world.sprint("Sprint 9").await;
    let before = world.order();
    assert_eq!(world.plan(&[12, 14], None, sprint).await, Ok(Vec::new()));
    assert_eq!(world.order(), before);
    assert_eq!(world.list(sprint).await, keys(&[12, 14]));
}

/// More than GitHub changes with one request.
#[tokio::test(start_paused = true)]
async fn many_issues_keep_their_order() {
    let mut items = running(&[1]);
    let numbers: Vec<_> = (11..=23).rev().collect();
    let mut sorted = numbers.clone();
    sorted.sort_unstable();
    items.extend(todos(&sorted));
    let world = World::new(with_sprints(items)).await;
    let sprint = world.sprint("Sprint 8").await;
    assert_eq!(world.plan(&numbers, None, sprint).await, Ok(Vec::new()));
    let all: Vec<_> = [1].into_iter().chain(numbers).collect();
    assert_eq!(world.list(sprint).await, keys(&all));
    assert_eq!(world.changes(), ["Plan", "Plan", "Plan"]);
}

/// The board shows them in the backlog, although GitHub still has them in the old one.
#[tokio::test(start_paused = true)]
async fn issues_of_a_sprint_that_is_over_go_to_the_next_one() {
    let old = iteration("old", "Sprint 7", 17);
    let items = vec![in_sprint(issue(1), &old), in_sprint(issue(2), &old)];
    let world = World::new(with_sprints(items)).await;
    let sprint = world.sprint("Sprint 8").await;
    assert_eq!(world.plan(&[2], None, sprint).await, Ok(Vec::new()));
    assert_eq!(world.list(sprint).await, keys(&[2]));
}

#[tokio::test(start_paused = true)]
async fn an_issue_that_is_in_another_sprint_by_now_stays_there() {
    let world = World::new(mixed()).await;
    let sprint = world.sprint("Sprint 8").await;
    world.edit(|shop| {
        shop.items[1] = in_sprint(issue(11), &next());
        shop.items[2] = in_sprint(issue(12), &now());
        shop.items.remove(9);
    });
    let planned = world.plan(&[11, 12, 13, 18], None, sprint).await;
    let moved = |now: &str| {
        format!(
            "Someone else moved it from the backlog to {now}. Look at it before you move it again."
        )
    };
    let gone = "shop/pay#18 isn't in the Project any more, so it wasn't moved. Sync to see that.";
    let expected = vec![
        refused(11, &moved("Sprint 9")),
        refused(12, &moved("Sprint 8")),
        refused(18, gone),
    ];
    assert_eq!(planned, Ok(expected));
    assert_eq!(world.list(sprint).await, keys(&[1, 12, 2, 13]));
}

#[tokio::test(start_paused = true)]
async fn nothing_goes_into_a_sprint_that_is_over_or_gone() {
    let world = World::new(mixed()).await;
    let why = "This sprint is over or isn't in the Project any more, so nothing can go into it.";
    let never: Unplanned = PortError::Never(why.into()).into();
    for to in [Some(3), Some(0)] {
        assert_eq!(world.plan(&[11], None, to).await, Err(never.clone()));
    }
    let sprint = world.sprint("Sprint 9").await;
    world.edit(|shop| {
        let old = iteration("next", "Sprint 9", 30);
        shop.fields[2]["configuration"]["iterations"][0] = old;
    });
    assert_eq!(world.plan(&[11], None, sprint).await, Err(never.clone()));

    world.edit(|shop| drop(shop.fields.pop()));
    let why = "The Project has no field for sprints any more. Sync to see what it has.";
    let planned = world.plan(&[11], None, None).await;
    assert_eq!(planned, Err(PortError::Refused(why.into()).into()));
    assert!(world.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn one_issue_that_github_refuses_does_not_hold_up_the_others() {
    let world = World::new(mixed()).await;
    let sprint = world.sprint("Sprint 8").await;
    world.edit(|shop| {
        shop.refused.insert("set1", "FORBIDDEN");
        shop.items.remove(3);
    });
    let planned = world.plan(&[11, 12, 13, 14], None, sprint).await;
    let why = "GitHub doesn't let your login do this: Something is FORBIDDEN. Its place in the \
               Project may have changed.";
    let gone = "shop/pay#13 isn't in the Project any more, so it wasn't moved. Sync to see that.";
    // In the order that the user knows, although nobody had to ask GitHub about the second.
    assert_eq!(planned, Ok(vec![refused(12, why), refused(13, gone)]));
    assert_eq!(world.list(sprint).await, keys(&[1, 2, 11, 14]));
}

/// Its sprint is what the user asked for, and the next sync shows the place.
#[tokio::test(start_paused = true)]
async fn an_issue_without_its_place_is_in_the_sprint_nevertheless() {
    let world = World::new(mixed()).await;
    let sprint = world.sprint("Sprint 8").await;
    world.edit(|shop| {
        shop.refused.insert("place0", "FORBIDDEN");
    });
    assert_eq!(world.plan(&[11], None, sprint).await, Ok(Vec::new()));
    assert_eq!(world.list(sprint).await, keys(&[1, 11, 2]));
}

/// The end of the sprint is where GitHub has it, not where the first ones should be.
#[tokio::test(start_paused = true)]
async fn the_others_go_to_the_end_although_the_first_ones_did_not() {
    let mut items = running(&[1]);
    items.extend(todos(&[11, 12, 13, 14, 15, 16, 17]));
    items.extend(running(&[2]));
    let world = World::new(with_sprints(items)).await;
    let sprint = world.sprint("Sprint 8").await;
    world.edit(|shop| {
        shop.refused.insert("place0", "FORBIDDEN");
    });
    let plan = world.plan(&[11, 12, 13, 14, 15, 16, 17], None, sprint);
    let once = async {
        world.first_change().await;
        world.edit(|shop| shop.refused.clear());
    };
    let (planned, ()) = tokio::join!(plan, once);
    assert_eq!(planned, Ok(Vec::new()));
    let expected = keys(&[1, 11, 12, 13, 14, 15, 2, 16, 17]);
    assert_eq!(world.list(sprint).await, expected);
}

#[tokio::test(start_paused = true)]
async fn an_issue_that_should_stay_in_its_sprint_is_left_alone() {
    let world = World::new(mixed()).await;
    let sprint = world.sprint("Sprint 8").await;
    assert_eq!(world.plan(&[1], sprint, sprint).await, Ok(Vec::new()));
    assert!(world.changes().is_empty());
}

/// Nobody knows about the first ones, but the others surely stayed.
#[tokio::test(start_paused = true)]
async fn without_an_answer_the_rest_is_not_sent() {
    let nothing = Reply::json(200, &json!({"data": {"set0": null}}));
    for lost in [Reply::text(200, "?"), nothing] {
        let world = World::new(mixed()).await;
        let sprint = world.sprint("Sprint 8").await;
        world.edit(|shop| shop.lost = Some(lost));
        let all = [11, 12, 13, 14, 15, 16, 17];
        let failed = world.plan(&all, None, sprint).await.expect_err("lost");
        assert!(matches!(failed.error, PortError::NoAnswer(_)), "{failed:?}");
        let why = "Not tried, because GitHub didn't answer for the issues before it.";
        assert_eq!(failed.refused, [refused(16, why), refused(17, why)]);
        assert_eq!(world.changes(), ["Plan"]);
    }
}

/// One result that is missing without a reason can be made as well.
#[tokio::test(start_paused = true)]
async fn a_result_that_is_missing_without_a_reason_is_unclear() {
    let world = World::new(mixed()).await;
    let sprint = world.sprint("Sprint 8").await;
    let made = json!({"set0": {"projectV2Item": {"id": "PVTI_I_11"}}, "set1": null});
    world.edit(|shop| shop.lost = Some(Reply::json(200, &json!({"data": made}))));
    let failed = world.plan(&[11, 12], None, sprint).await;
    let failed = failed.expect_err("unclear");
    assert!(matches!(failed.error, PortError::NoAnswer(_)), "{failed:?}");
    assert_eq!(failed.refused, []);

    // An error inside a result comes after the change.
    let made = json!({"set0": {"projectV2Item": null}});
    let answer = Reply::graph(&made, &[("FORBIDDEN", "set0.projectV2Item")]);
    world.edit(|shop| shop.lost = Some(answer));
    let failed = world.plan(&[13], None, sprint).await;
    let failed = failed.expect_err("unclear");
    assert_eq!(failed.refused, []);
}

/// The engine doesn't wait longer for one change, and would take it for lost.
#[tokio::test(start_paused = true)]
async fn what_does_not_fit_into_the_time_is_said() {
    let mut items = running(&[1]);
    let numbers: Vec<_> = (11..=40).collect();
    items.extend(todos(&numbers));
    let world = World::new(with_sprints(items)).await;
    let sprint = world.sprint("Sprint 8").await;
    world.edit(|shop| shop.takes = Duration::from_secs(3));
    let begun = tokio::time::Instant::now();
    let refused = world
        .plan(&numbers, None, sprint)
        .await
        .expect("some moved");
    assert!(begun.elapsed() < Duration::from_secs(20));
    let moved = numbers.len() - refused.len();
    assert!(moved >= 10 && !refused.is_empty(), "{moved}");
    assert_eq!(refused[0].key, key(numbers[moved]));
    let why = "Not tried, because GitHub took too long for the others. Move it again.";
    assert!(refused.iter().all(|it| it.why == why), "{refused:?}");
    world.edit(|shop| shop.takes = Duration::ZERO);
    let all: Vec<_> = [1].into_iter().chain(numbers[..moved].to_vec()).collect();
    assert_eq!(world.list(sprint).await, keys(&all));
}

/// Also if the order takes several pages.
#[tokio::test(start_paused = true)]
async fn a_long_look_does_not_go_over_the_time() {
    let mut items = running(&[1]);
    let numbers: Vec<_> = (11..=300).collect();
    items.extend(todos(&numbers));
    let world = World::new(with_sprints(items)).await;
    let sprint = world.sprint("Sprint 8").await;
    world.edit(|shop| shop.takes = Duration::from_millis(2500));
    let begun = tokio::time::Instant::now();
    let refused = world.plan(&numbers[..9], None, sprint).await;
    assert_eq!(refused.expect("some moved").len(), 4);
    assert!(begun.elapsed() < Duration::from_secs(15));
}

/// Such as a login that was taken back meanwhile.
#[tokio::test(start_paused = true)]
async fn what_stops_a_change_halfway_is_said_for_the_rest() {
    let world = World::new(mixed()).await;
    let sprint = world.sprint("Sprint 8").await;
    let error = json!({"type": "FORBIDDEN", "message": "Projects are switched off"});
    let refusal = Reply::json(200, &json!({"errors": [error]}));
    let all = [11, 12, 13, 14, 15, 16, 17];
    let plan = world.plan(&all, None, sprint);
    let stop = async {
        world.first_change().await;
        world.edit(|shop| shop.refusal = Some(refusal));
    };
    let (planned, ()) = tokio::join!(plan, stop);
    let why = "GitHub doesn't let your login do this: Projects are switched off";
    assert_eq!(planned, Ok(vec![refused(16, why), refused(17, why)]));
}

/// Somebody can move one of them while the first ones are sent.
#[tokio::test(start_paused = true)]
async fn after_a_few_seconds_the_rest_is_compared_again() {
    let world = World::new(mixed()).await;
    let sprint = world.sprint("Sprint 8").await;
    world.edit(|shop| shop.takes = Duration::from_secs(2));
    let all = [11, 12, 13, 14, 15, 16, 17];
    let plan = world.plan(&all, None, sprint);
    let meanwhile = async {
        world.first_change().await;
        world.edit(|shop| {
            let mut items = shop.items.iter_mut();
            let one = items.find(|item| item["content"]["id"] == "I_17");
            *one.expect("an item") = in_sprint(issue(17), &next());
        });
    };
    let (planned, ()) = tokio::join!(plan, meanwhile);
    let why = "Someone else moved it from the backlog to Sprint 9. Look at it before you move \
               it again.";
    assert_eq!(planned, Ok(vec![refused(17, why)]));
    world.edit(|shop| shop.takes = Duration::ZERO);
    let expected = keys(&[1, 2, 11, 12, 13, 14, 15, 16]);
    assert_eq!(world.list(sprint).await, expected);
}

/// GitHub's pages can lag behind a change that was just made.
#[tokio::test(start_paused = true)]
async fn our_own_change_counts_although_github_does_not_show_it_yet() {
    let world = World::new(mixed()).await;
    let sprint = world.sprint("Sprint 8").await;
    world.edit(|shop| shop.takes = Duration::from_secs(2));
    let before = world.shop.lock().expect("lock").items.clone();
    let all = [14, 13, 12, 11, 16, 15];
    let plan = world.plan(&all, None, sprint);
    let lag = async {
        world.first_change().await;
        world.edit(|shop| shop.items = before);
    };
    let (planned, ()) = tokio::join!(plan, lag);
    assert_eq!(planned, Ok(Vec::new()));
    let seen = crate::github::issues::tests::questions(&world.fake);
    let last = seen.last().expect("a change").json();
    assert_eq!(last["variables"]["item0"], "PVTI_I_15");
    assert_eq!(last["variables"]["after0"], "PVTI_I_16");
}

/// A Project with more than one page. Issue 11 and those behind it are in the backlog.
async fn long() -> World {
    let mut items = running(&[1]);
    let numbers: Vec<_> = (11..=140).collect();
    items.extend(todos(&numbers));
    World::new(with_sprints(items)).await
}

/// By the last page, the first one can be many seconds old.
#[tokio::test(start_paused = true)]
async fn a_change_while_the_pages_are_read_is_not_overwritten() {
    let world = long().await;
    let sprint = world.sprint("Sprint 8").await;
    let next_sprint = world.sprint("Sprint 9").await;
    world.edit(|shop| {
        shop.then = Some(|shop| {
            shop.items[1] = in_sprint(issue(11), &next());
            shop.items[2]["isArchived"] = true.into();
            shop.items.remove(3);
        });
    });
    let planned = world.plan(&[11, 12, 13, 14], None, sprint).await;
    let moved = "Someone else moved it from the backlog to Sprint 9. Look at it before you move \
                 it again.";
    let gone = |number: u32| {
        format!(
            "shop/pay#{number} isn't in the Project any more, so it wasn't moved. Sync to see that."
        )
    };
    let expected = vec![
        refused(11, moved),
        refused(12, &gone(12)),
        refused(13, &gone(13)),
    ];
    assert_eq!(planned, Ok(expected));
    assert_eq!(world.list(sprint).await, keys(&[1, 14]));
    assert_eq!(world.list(next_sprint).await, keys(&[11]));
}

/// The same for those that go with the second request.
#[tokio::test(start_paused = true)]
async fn each_part_of_a_long_change_is_compared_again() {
    let world = long().await;
    let sprint = world.sprint("Sprint 8").await;
    world.edit(|shop| shop.takes = Duration::from_millis(500));
    let all = [11, 12, 13, 14, 15, 16, 17];
    let plan = world.plan(&all, None, sprint);
    let meanwhile = async {
        world.first_change().await;
        world.edit(|shop| {
            let mut items = shop.items.iter_mut();
            let one = items.find(|item| item["content"]["id"] == "I_17");
            *one.expect("an item") = in_sprint(issue(17), &next());
        });
    };
    let (planned, ()) = tokio::join!(plan, meanwhile);
    let refused = planned.expect("the others moved");
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!(refused[0].key, key(17));
    assert_eq!(world.list(sprint).await, keys(&[1, 11, 12, 13, 14, 15, 16]));

    // Only those of the next change are asked for.
    let seen = crate::github::issues::tests::questions(&world.fake);
    let looks = seen.iter().map(Seen::json);
    let looks = looks.filter_map(|body| Some(body["variables"]["items"].as_array()?.len()));
    assert_eq!(looks.collect::<Vec<_>>(), [5, 2]);
}

/// Nothing is left to compare.
#[tokio::test(start_paused = true)]
async fn an_issue_that_is_not_in_a_long_project_needs_no_other_look() {
    let world = long().await;
    let sprint = world.sprint("Sprint 8").await;
    let planned = world.plan(&[999], None, sprint).await;
    assert_eq!(planned.expect("only refused").len(), 1);
    assert!(!world.asked().contains(&"SprintsNow".into()));
}

#[tokio::test(start_paused = true)]
async fn if_the_last_look_tells_nothing_no_issue_moves() {
    let nothing = |shop: &mut Shop| shop.broken_again = Some(Reply::text(502, ""));
    let one_less = |shop: &mut Shop| {
        shop.broken_again = Some(Reply::graph(&json!({"nodes": []}), &[]));
    };
    let denied = |shop: &mut Shop| shop.errors_again = vec![("FORBIDDEN", "nodes.0.sprint")];
    let hidden = |shop: &mut Shop| {
        let error = [("FORBIDDEN", "nodes.0")];
        shop.broken_again = Some(Reply::graph(&json!({"nodes": [null]}), &error));
    };
    let changes: [fn(&mut Shop); 4] = [nothing, one_less, denied, hidden];
    for change in changes {
        let world = long().await;
        let sprint = world.sprint("Sprint 8").await;
        world.edit(change);
        let planned = world.plan(&[11], None, sprint).await;
        assert!(planned.is_err(), "{planned:?}");
        assert!(world.changes().is_empty());
    }
}

/// One page is as fresh as a second look at it.
#[tokio::test(start_paused = true)]
async fn a_short_project_is_read_only_once() {
    let world = World::new(mixed()).await;
    let sprint = world.sprint("Sprint 8").await;
    let before = world.asked().len();
    assert_eq!(world.plan(&[11], None, sprint).await, Ok(Vec::new()));
    let asked = world.asked()[before..].to_vec();
    assert_eq!(asked, ["ProjectFields", "ProjectOrder", "Plan"]);
}

/// The board showed a sprint that ended meanwhile. Nobody has moved its issues.
#[tokio::test(start_paused = true)]
async fn after_a_sprint_ended_nobody_is_blamed() {
    let world = World::new(mixed()).await;
    let sprint = world.sprint("Sprint 8").await;
    let next_sprint = world.sprint("Sprint 9").await;
    let wish = world.wish(1, Place::After(key(2))).await;
    world.edit(|shop| {
        let old = iteration("now", "Sprint 8", 30);
        shop.fields[2] = sprints(&[iteration("next", "Sprint 9", 0)]);
        shop.items[0] = in_sprint(issue(1), &old);
        shop.items[4] = in_sprint(issue(2), &old);
    });
    let why = "Its sprint is over or isn't in the Project any more. Sync to see where the issue \
               is now.";
    assert_eq!(world.refusal(&wish).await, why);
    for to in [None, next_sprint] {
        let planned = world.plan(&[1], sprint, to).await;
        assert_eq!(planned, Ok(vec![refused(1, why)]));
    }
    assert!(world.changes().is_empty());
}

/// An issue that somebody moves up between two pages is on neither.
#[tokio::test(start_paused = true)]
async fn an_issue_between_two_pages_is_not_called_gone() {
    let numbers: Vec<_> = (1..=130).collect();
    let world = World::new(of(todos(&numbers))).await;
    let wish = world.wish(120, Place::After(key(1))).await;
    world.edit(|shop| {
        shop.then = Some(|shop| {
            let one = shop.items.remove(119);
            shop.items.insert(4, one);
        });
    });
    assert_eq!(world.refusal(&wish).await, NOT_SAID);
    assert!(world.changes().is_empty());
}

/// Another try would end the same way.
#[tokio::test(start_paused = true)]
async fn a_project_that_is_too_long_for_the_time_says_what_helps() {
    let numbers: Vec<_> = (1..=1000).collect();
    let world = World::new(of(todos(&numbers))).await;
    let wish = world.wish(3, Place::Before(key(2))).await;
    world.edit(|shop| shop.takes = Duration::from_secs(1));
    let why = "GitHub didn't give the whole Project in time. If that happens again, archive in \
               the Project what is done.";
    assert_eq!(world.refusal(&wish).await, why);

    // Without any page, it isn't the length.
    world.edit(|shop| shop.takes = Duration::from_secs(9));
    let why = "GitHub didn't answer in time. Try again.";
    assert_eq!(world.refusal(&wish).await, why);

    // Neither if a later page fails at once.
    world.edit(|shop| {
        shop.takes = Duration::ZERO;
        shop.then = Some(|shop| shop.broken_items = Some(Reply::text(502, "")));
    });
    let why = world.refusal(&wish).await;
    assert!(!why.contains("archive"), "{why}");
    assert!(world.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_issue_that_only_got_its_place_says_so() {
    let world = World::new(mixed()).await;
    let sprint = world.sprint("Sprint 8").await;
    world.edit(|shop| {
        shop.refused.insert("set0", "FORBIDDEN");
    });
    let planned = world.plan(&[11], None, sprint).await;
    let why = "GitHub doesn't let your login do this: Something is FORBIDDEN. Its place in the \
               Project may have changed.";
    assert_eq!(planned, Ok(vec![refused(11, why)]));

    world.edit(|shop| {
        shop.refused.insert("place0", "FORBIDDEN");
    });
    let planned = world.plan(&[12, 13], None, sprint).await;
    let why = "GitHub doesn't let your login do this: Something is FORBIDDEN";
    assert_eq!(planned, Ok(vec![refused(12, why)]));
}

/// The backlog shows only open issues, so no list would have it.
#[tokio::test(start_paused = true)]
async fn a_closed_issue_does_not_leave_its_sprint_for_the_backlog() {
    let mut items = running(&[1]);
    items.push(in_sprint(closed(2, 5), &now()));
    let world = World::new(with_sprints(items)).await;
    let sprint = world.sprint("Sprint 8").await;
    let next_sprint = world.sprint("Sprint 9").await;
    let planned = world.plan(&[1, 2], sprint, None).await;
    let why = "It's closed, and the backlog has only open issues, so it stays in its sprint.";
    assert_eq!(planned, Ok(vec![refused(2, why)]));
    assert_eq!(world.list(sprint).await, keys(&[2]));

    assert_eq!(world.plan(&[2], sprint, next_sprint).await, Ok(Vec::new()));
    assert_eq!(world.list(next_sprint).await, keys(&[2]));

    // It never was in one, so nothing keeps it there.
    world.edit(|shop| shop.items.push(item(closed(3, 5), &json!({}))));
    assert_eq!(world.plan(&[3], None, None).await, Ok(Vec::new()));
}

/// Another change holds this one up. The engine would take it for lost by then.
#[tokio::test(start_paused = true)]
async fn nothing_goes_out_after_the_time_for_the_whole_change() {
    let world = long().await;
    let sprint = world.sprint("Sprint 8").await;
    world.edit(|shop| shop.takes = Duration::from_millis(3400));
    let all = [11, 12, 13, 14, 15, 16, 17];
    let plan = world.plan(&all, None, sprint);
    let meanwhile = async {
        world.first_change().await;
        world.edit(|shop| shop.takes = Duration::ZERO);
    };
    // The first answer comes after 13.6 seconds, and GitHub wants a pause before the next one.
    let (planned, ()) = tokio::join!(plan, meanwhile);
    let why = "Not tried, because GitHub took too long for the others. Move it again.";
    assert_eq!(planned, Ok(vec![refused(16, why), refused(17, why)]));
    assert_eq!(world.changes(), ["Plan"]);
}
