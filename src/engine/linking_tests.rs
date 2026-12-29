use super::*;
use crate::domain::fixtures::{key, pr, pr_id};

fn stories(keys: &[&str]) -> LinkStories {
    let service = keys
        .first()
        .map_or(StoryService::Jira, |name| service_of(&key(name)));
    LinkStories::of(service, keys.iter().map(|name| key(name)))
}

/// With PAY-1, PAY-2 and PAY-3 in Jira.
fn linked(branch: &str, title: &str, body: &str) -> (Link, Option<StoryKey>, Vec<StoryKey>) {
    let known = stories(&["PAY-1", "PAY-2", "PAY-3"]);
    link(&reasons(branch, title, body), &known, None)
}

fn reasons(branch: &str, title: &str, body: &str) -> Vec<(StoryKey, Link)> {
    let found = mentions(branch, title, body).into_iter();
    found.map(|x| (x.key, reason(x.place))).collect()
}

fn to(link: Link, story: &str, also: &[&str]) -> (Link, Option<StoryKey>, Vec<StoryKey>) {
    (
        link,
        Some(key(story)),
        also.iter().map(|x| key(x)).collect(),
    )
}

const NOTHING: (Link, Option<StoryKey>, Vec<StoryKey>) = (Link::None, None, Vec::new());

#[test]
fn utf_8_is_no_story() {
    let title = "Read UTF-8 and SHA-256, see CVE-2024";
    assert_eq!(linked("fix/utf-8", title, "ISO-8601"), NOTHING);
    let link = linked("fix/utf-8", "UTF-8 for PAY-2", "");
    assert_eq!(link, to(Link::Title, "PAY-2", &[]));
}

/// The project alone proves nothing.
#[test]
fn a_story_that_jira_does_not_have_is_none() {
    assert_eq!(linked("pay-99-card", "", ""), NOTHING);
    assert_eq!(
        linked("pay-99-card", "PAY-1", ""),
        to(Link::Title, "PAY-1", &[])
    );
}

#[test]
fn the_branch_wins_over_the_title() {
    let link = linked("feat/pay-2-card", "PAY-1: pay by card", "Needs PAY-3");
    assert_eq!(link, to(Link::Branch, "PAY-2", &["PAY-1", "PAY-3"]));
}

#[test]
fn a_key_in_the_text_alone_is_a_guess() {
    let link = linked("feat/card", "Pay by card", "Like PAY-3 and PAY-1.");
    assert_eq!(link, to(Link::Guess, "PAY-3", &["PAY-1"]));
}

#[test]
fn of_several_keys_in_one_place_the_first_one_counts() {
    let link = linked("feat/pay-3-pay-1", "PAY-3", "PAY-3 PAY-1");
    assert_eq!(link, to(Link::Branch, "PAY-3", &["PAY-1"]));
}

#[test]
fn what_the_user_said_wins_over_all_others() {
    let known = stories(&["PAY-1", "PAY-2"]);
    let texts = reasons("pay-1", "PAY-2", "");
    let manual = Some(key("PAY-2"));
    let link_to = link(&texts, &known, Some(&manual));
    assert_eq!(link_to, to(Link::Manual, "PAY-2", &["PAY-1"]));

    let none = link(&texts, &known, Some(&None));
    assert_eq!(none, (Link::Manual, None, vec![key("PAY-1"), key("PAY-2")]));
}

/// The story may have left the board, or Jira wasn't read yet.
#[test]
fn a_link_of_the_user_needs_no_story_on_the_board() {
    let manual = Some(key("PAY-9"));
    let link = link(&[], &LinkStories::default(), Some(&manual));
    assert_eq!(link, to(Link::Manual, "PAY-9", &[]));
}

/// As it comes from GitHub: `also` has the keys of all its texts.
fn from_github(number: u32, branch: &str, all: &[&str]) -> Pr {
    Pr {
        branch: branch.into(),
        also: all.iter().map(|name| key(name)).collect(),
        ..pr(number)
    }
}

#[test]
fn the_keys_of_the_text_are_those_that_no_other_place_has() {
    let known = stories(&["PAY-1", "PAY-2"]);
    let links = Links::default();

    let guess = from_github(1, "feat/card", &["UTF-8", "PAY-1"]);
    let linked = links.linked(guess, &known);
    assert_eq!(
        (linked.link, linked.story),
        (Link::Guess, Some(key("PAY-1")))
    );
    assert_eq!(linked.also, []);

    let sure = from_github(1, "pay-2-card", &["PAY-2", "PAY-1"]);
    let linked = links.linked(sure, &known);
    assert_eq!(
        (linked.link, linked.story),
        (Link::Branch, Some(key("PAY-2")))
    );
    assert_eq!(linked.also, [key("PAY-1")]);
}

/// Names of accounts can look like a key.
#[test]
fn the_owner_of_a_fork_names_no_story() {
    let pr = from_github(7, "pay-7:PAY-142-retry", &["PAY-142"]);
    let pr = Links::default().linked(pr, &stories(&["PAY-7", "PAY-142"]));
    let expected = to(Link::Branch, "PAY-142", &[]);
    assert_eq!((pr.link, pr.story, pr.also), expected);
}

#[test]
fn a_fork_with_the_same_branch_is_another_pr() {
    let known = stories(&["PAY-1", "PAY-2"]);
    let mut links = Links::default();
    links.load([PrLink {
        pr: pr_id(1),
        story: Some(key("PAY-2")),
    }]);
    let story = |number| {
        let pr = from_github(number, "pay-1-card", &["PAY-1"]);
        links.linked(pr, &known).story
    };

    assert_eq!(story(1), Some(key("PAY-2")));
    assert_eq!(story(2), Some(key("PAY-1")));
}

/// As it comes from GitHub for a board of issues.
fn with_issues(named: &[(&str, Link)], knows_closed: bool) -> Pr {
    let named = named.iter().map(|(name, link)| (key(name), *link));
    Pr {
        issues: PrIssues {
            named: named.collect(),
            knows_closed,
        },
        ..from_github(1, "feat/card", &["UTF-8"])
    }
}

fn linked_to(pr: Pr, stories: &LinkStories) -> (Link, Option<StoryKey>, Vec<StoryKey>) {
    let pr = Links::default().linked(pr, stories);
    assert_eq!(pr.issues, PrIssues::default(), "no window needs them");
    (pr.link, pr.story, pr.also)
}

#[test]
fn a_pull_request_belongs_to_the_first_of_its_issues_that_is_on_the_board() {
    let known = stories(&["shop/pay#1", "shop/pay#2", "shop/web#2"]);
    let pr = with_issues(
        &[
            ("shop/pay#9", Link::Closes),
            ("shop/web#2", Link::Closes),
            ("shop/pay#2", Link::Number),
            ("shop/pay#1", Link::Guess),
            ("shop/pay#7", Link::Guess),
        ],
        true,
    );
    let expected = to(Link::Closes, "shop/web#2", &["shop/pay#2", "shop/pay#1"]);
    assert_eq!(linked_to(pr, &known), expected);

    let guess = [("shop/pay#2", Link::Number), ("shop/pay#1", Link::Title)];
    let expected = to(Link::Number, "shop/pay#2", &["shop/pay#1"]);
    assert_eq!(linked_to(with_issues(&guess, true), &known), expected);
    let other_board = stories(&["shop/pay#1"]);
    let expected = to(Link::Title, "shop/pay#1", &[]);
    assert_eq!(linked_to(with_issues(&guess, true), &other_board), expected);
}

/// The settings can write a repo in another way than GitHub does.
#[test]
fn an_issue_keeps_the_name_that_the_board_has() {
    let known = stories(&["Shop/Pay#2"]);
    let named = [("shop/pay#2", Link::Title), ("SHOP/pay#2", Link::Guess)];
    let link = linked_to(with_issues(&named, true), &known);
    assert_eq!(link, to(Link::Title, "Shop/Pay#2", &[]));
}

#[test]
fn it_is_said_if_nobody_knows_which_issues_get_closed() {
    let unread = (Link::Unread, None, Vec::new());
    let board = stories(&["shop/pay#1"]);
    let elsewhere = [("shop/pay#7", Link::Guess)];
    assert_eq!(linked_to(with_issues(&elsewhere, false), &board), unread);
    assert_eq!(linked_to(with_issues(&elsewhere, true), &board), NOTHING);
    let found = with_issues(&[("shop/pay#1", Link::Guess)], false);
    assert_eq!(linked_to(found, &board), to(Link::Guess, "shop/pay#1", &[]));
    // A board of Jira has no issue that could be closed.
    let jira = stories(&["PAY-1"]);
    assert_eq!(linked_to(with_issues(&[], false), &jira), NOTHING);
}

#[test]
fn what_the_user_said_wins_over_what_github_closes() {
    let mut links = Links::default();
    links.load([PrLink {
        pr: pr_id(1),
        story: None,
    }]);
    let pr = with_issues(&[("shop/pay#1", Link::Closes)], false);
    let pr = links.linked(pr, &stories(&["shop/pay#1"]));
    let expected = (Link::Manual, None, vec![key("shop/pay#1")]);
    assert_eq!((pr.link, pr.story, pr.also), expected);
}

/// The same repo can be on a board of Jira first and on one with its issues later, and the
/// other way round.
#[test]
fn a_link_to_a_story_of_the_other_service_waits_for_its_board() {
    let mut links = Links::default();
    let said = [(1, "PAY-9"), (2, "shop/pay#9")].map(|(number, story)| PrLink {
        pr: pr_id(number),
        story: Some(key(story)),
    });
    links.load(said);
    let story = |number, board: &LinkStories| {
        let pr = Pr {
            id: pr_id(number),
            title: "PAY-1: Card".into(),
            ..with_issues(&[("shop/pay#1", Link::Closes)], true)
        };
        let pr = links.linked(pr, board);
        (pr.link, pr.story, pr.also)
    };
    let (jira, issues) = (stories(&["PAY-1"]), stories(&["shop/pay#1"]));

    assert_eq!(story(1, &issues), to(Link::Closes, "shop/pay#1", &[]));
    assert_eq!(story(1, &jira), to(Link::Manual, "PAY-9", &["PAY-1"]));
    assert_eq!(story(2, &jira), to(Link::Title, "PAY-1", &[]));
    let manual = to(Link::Manual, "shop/pay#9", &["shop/pay#1"]);
    assert_eq!(story(2, &issues), manual);
}

/// With what cruisectl knows from its own work on it.
fn linked_with_own(pr: Pr, own: &str) -> (Link, Option<StoryKey>, Vec<StoryKey>) {
    let known = stories(&["PAY-1", "PAY-2"]);
    let pr = Links::default().linked_with(pr, &known, Some(&key(own)));
    (pr.link, pr.story, pr.also)
}

#[test]
fn a_pull_request_of_a_work_belongs_to_its_story_without_naming_it() {
    let silent = from_github(1, "feat/change-3fa4c91e", &["UTF-8"]);
    assert_eq!(
        linked_with_own(silent.clone(), "PAY-1"),
        to(Link::Own, "PAY-1", &[])
    );
    let other = from_github(1, "feat/card", &["PAY-2"]);
    assert_eq!(
        linked_with_own(other, "PAY-1"),
        to(Link::Own, "PAY-1", &["PAY-2"])
    );
    // What the user can see says it as well.
    let named = from_github(1, "feat/pay-1-card", &["PAY-1"]);
    assert_eq!(
        linked_with_own(named, "PAY-1"),
        to(Link::Branch, "PAY-1", &[])
    );
    // A name in the text alone leaves a doubt.
    let guess = from_github(1, "agent/card", &["PAY-2", "PAY-1"]);
    assert_eq!(
        linked_with_own(guess, "PAY-1"),
        to(Link::Own, "PAY-1", &["PAY-2"])
    );
    let own_first = from_github(1, "agent/card", &["PAY-1", "PAY-2"]);
    assert_eq!(
        linked_with_own(own_first, "PAY-1"),
        to(Link::Own, "PAY-1", &["PAY-2"])
    );
    // The story has left the board.
    assert_eq!(linked_with_own(silent, "PAY-9"), NOTHING);
}

#[test]
fn what_the_user_said_wins_over_a_work() {
    let mut links = Links::default();
    links.load([PrLink {
        pr: pr_id(1),
        story: None,
    }]);
    let pr = from_github(1, "feat/card", &[]);
    let pr = links.linked_with(pr, &stories(&["PAY-1"]), Some(&key("PAY-1")));
    assert_eq!((pr.link, pr.story), (Link::Manual, None));
}
