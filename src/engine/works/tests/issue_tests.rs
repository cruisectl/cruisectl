//! What the branch, the commits and the pull request of a work tell if its story is an issue.

use serde_json::{Value, json};

use super::draft_tests::{TITLE, opened_for, says, with_message};
use super::*;
use crate::domain::work::OwnWords;
use crate::domain::{AuthorStanding, BoardId, IssueAuthor, JiraAccount, Linked};

const LINKED: &str = "Leave the old bank by June";
const TOLD: &str = "Contoso pays us extra for this one.";

/// The pull request for this issue, with these words of the agent.
async fn opened(plan: Plan, issue: &str, words: &Value, hides_key: bool) -> FakePr {
    let change = |team: &Team| {
        team.pr.lock().expect("means").hides_key = hides_key;
        let mut story = team.story.lock().expect("a story");
        let story = story.as_mut().expect("readable");
        story.key = fixtures::key(issue);
        story.author = Some(IssueAuthor {
            person: None,
            standing: AuthorStanding::OfRepo,
            changed_by: Some(Vec::new()),
        });
        story.links = vec![Linked {
            relation: "blocks".into(),
            key: fixtures::key("shop/bank#7"),
            title: LINKED.into(),
            status: "Open".into(),
        }];
    };
    opened_for(plan, says(words), change, |new| {
        new.story = fixtures::key(issue);
        new.beside.words = Some(OwnWords::of(TOLD).expect("words").expect("some"));
        new.beside.account = Some(JiraAccount {
            site: "github.com".into(),
            email: String::new(),
            board: BoardId::Jira(1),
        });
    })
    .await
}

fn public(message: &str) -> Plan {
    Plan {
        is_public: true,
        ..with_message(message)
    }
}

fn with_summary(summary: &str) -> Value {
    json!({ "title": "Add a form", "summary": summary, "sections": [] })
}

/// Everybody can read both.
#[tokio::test(start_paused = true)]
async fn a_public_repo_hears_about_its_own_issue() {
    let words = with_summary("Now everybody can pay by card.");
    let pr = opened(public(TITLE), "shop/pay#12", &words, false).await;

    assert_eq!(pr.title, TITLE);
    assert!(
        pr.body.contains("---\n\nCloses #12\n\nWritten by "),
        "{}",
        pr.body
    );
    assert!(
        pr.body.contains("Now everybody can pay by card."),
        "{}",
        pr.body
    );
}

/// The agent has read them, but they aren't in the issue.
#[tokio::test(start_paused = true)]
async fn what_stands_beside_the_issue_stays_private() {
    for (summary, private) in [
        (format!("Done, now {LINKED}."), "old bank"),
        (format!("Done, since {TOLD}"), "Contoso"),
    ] {
        let words = with_summary(&summary);
        let pr = opened(public(TITLE), "shop/pay#12", &words, false).await;

        assert!(!pr.body.contains(private), "{}", pr.body);
        assert!(pr.body.contains("Done"), "{}", pr.body);
    }
}

/// Nobody but us may close an issue, and only the one that the work is for.
#[tokio::test(start_paused = true)]
async fn an_agent_closes_no_other_issue() {
    let words = with_summary("Fixes #13 and closes shop/bank#7.");
    let pr = opened(public(TITLE), "shop/pay#12", &words, false).await;

    let closing = crate::domain::closes_nothing(&pr.body);
    let closed = pr.body.lines().filter(|line| !closing.contains(*line));
    assert_eq!(closed.collect::<Vec<_>>(), ["Closes #12"]);
}

#[tokio::test(start_paused = true)]
async fn an_issue_of_another_public_repo_is_named_with_its_repo() {
    let plan = Plan {
        public_repos: vec!["shop/web"],
        ..public(TITLE)
    };
    let pr = opened(plan, "shop/web#12", &with_summary("Done."), false).await;

    assert_eq!(pr.title, TITLE);
    assert!(pr.body.contains("\nCloses shop/web#12\n"), "{}", pr.body);
}

/// Its name alone can be a secret.
#[tokio::test(start_paused = true)]
async fn a_public_repo_never_names_a_private_one() {
    let words = json!({
        "title": "Add a form for shop/web#12",
        "summary": "For shop/web#12 and shop/web#13 of shop/web, see \
                    https://github.com/shop/web/issues/12.",
        "sections": [],
    });
    let plan = public("Add a form for the story");
    let pr = opened(plan, "shop/web#12", &words, false).await;

    assert_eq!(pr.title, "Add a form for the story");
    for private in ["shop/web", "#12", "#13", "Closes", TITLE] {
        assert!(!pr.body.contains(private), "{private} is in:\n{}", pr.body);
    }
    assert!(pr.body.contains("Written by `claude`"), "{}", pr.body);
}

#[tokio::test(start_paused = true)]
async fn a_private_repo_names_the_issue_of_another_one() {
    let plan = with_message(TITLE);
    let pr = opened(plan, "shop/web#12", &with_summary("Done."), false).await;

    assert!(pr.body.contains("\nCloses shop/web#12\n"), "{}", pr.body);
}

/// The setting is about all stories.
#[tokio::test(start_paused = true)]
async fn without_keys_no_issue_is_closed() {
    let words = with_summary("Done for shop/pay#12.");
    let pr = opened(public(TITLE), "shop/pay#12", &words, true).await;

    assert_eq!(pr.title, TITLE);
    assert!(!pr.body.contains("#12"), "{}", pr.body);
    assert!(pr.body.contains("Done for the story"), "{}", pr.body);
}
