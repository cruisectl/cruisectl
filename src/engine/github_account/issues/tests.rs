use std::fs;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::timeout;

use super::*;
use crate::cli::Service;
use crate::config::JiraConfig;
use crate::domain::StatusId;
use crate::engine::account::{Access, Account};
use crate::engine::github_account::tests::{TOKEN, World};
use crate::engine::log::Hidden;
use crate::engine::settings_file::SettingsFile;
use crate::github::fake::{Reply, Seen};
use crate::jira::Web;
use crate::jira::fake::Reply as JiraReply;
use crate::jira::fake::{Fake as FakeJira, SITE, data::Data as JiraData};
use crate::ports::{GitHub, GitHubAsk};
use crate::secrets::jira::entry;
use crate::secrets::{Secret, SecretStore};

pub(in crate::engine) const ISSUES: &str = "\n[issues]\nrepos = [\"shop/pay\"]";
pub(in crate::engine) const JIRA: &str =
    "\n[jira]\nsite = \"example.atlassian.net\"\nemail = \"alex@example.com\"\nboard = 7";

/// A profile whose settings can name either source, with a login to both.
pub(in crate::engine) struct Both {
    pub(in crate::engine) world: World,
    pub(in crate::engine) jira: Arc<FakeJira>,
}

impl Both {
    pub(in crate::engine) fn new(settings: &str) -> Self {
        let mut world = World::new();
        world.with_issues = true;
        world.write(settings, &[]);
        world.fake.edit(|data| {
            *data = std::mem::take(data).answers("Issues", list);
        });
        let jira = FakeJira::start();
        let me = json!({"accountId": "alex-1", "displayName": "Alex"});
        jira.on("GET", SITE, "/rest/api/3/myself", JiraReply::json(200, &me));
        jira.hold(JiraData::scrum());
        let config = JiraConfig {
            site: "example.atlassian.net".into(),
            email: "alex@example.com".into(),
            board: None,
        };
        let token = entry(&config, &Secret::new("made-up-token"));
        world.store.set(Service::Jira, &token).expect("should save");
        Self {
            world,
            jira: Arc::new(jira),
        }
    }

    /// As a start of the engine makes them.
    pub(in crate::engine) fn accounts(&self) -> (Arc<GitHubAccount>, Arc<Account>) {
        let github = Arc::new(self.world.account());
        let jira = self.jira.clone();
        let settings = SettingsFile::new(self.world.settings(), " --profile work");
        let access = Access {
            settings: settings.waiting(Duration::from_secs(2)),
            flags: " --profile work".into(),
            store: self.world.store.clone(),
            env: Box::new(|_| None),
            web: Box::new(move || Ok(Web::to_fake(&jira))),
            hidden: Hidden::default(),
            github: Some(github.clone()),
        };
        (github, Arc::new(Account::new(access)))
    }

    /// From now on, the token in the keyring is that of Lena.
    pub(in crate::engine) fn lena(&self) {
        let token = "ghp_made-up-by-lena";
        self.world.fake.edit(|data| data.let_in(token, 102, "lena"));
        self.world.save(token);
    }

    /// How often GitHub was asked for a list of issues.
    pub(in crate::engine) fn lists(&self) -> usize {
        let seen = self.world.fake.seen();
        let questions = seen.iter().filter(|seen| seen.url.path() == "/graphql");
        let names = questions.filter_map(Seen::operation);
        names.filter(|name| name == "Issues").count()
    }
}

/// Each repo has one open issue.
pub(in crate::engine) fn list(asked: &Value) -> Reply {
    let part = |key: &str| asked[key].as_str().expect("a name");
    let is_open = asked["states"][0] == "OPEN";
    let issue = json!({
        "id": format!("I_{}", part("name")),
        "number": 1,
        "title": "Round the totals",
        "createdAt": "2026-12-01T10:00:00Z",
        "updatedAt": "2026-12-02T10:00:00Z",
        "closedAt": null,
        "state": "OPEN",
        "stateReason": null,
        "issueType": null,
        "parent": null,
        "assignedActors": {"nodes": []},
        "labels": {"nodes": []},
        "milestone": null,
        "status": null,
    });
    let nodes = if is_open { vec![issue] } else { Vec::new() };
    let data = json!({"repository": {
        "nameWithOwner": format!("{}/{}", part("owner"), part("name")),
        "hasIssuesEnabled": true,
        "planningStatuses": {"nodes": []},
        "issues": {
            "pageInfo": {"hasNextPage": false, "endCursor": null},
            "nodes": nodes,
        },
    }});
    Reply::graph(&data, &[])
}

pub(in crate::engine) fn of(login: &str) -> AccountNow {
    AccountNow::Known(JiraAccount {
        site: "github.com".into(),
        email: login.into(),
        board: BoardId::of_issues(None),
    })
}

fn unnamed(user: Option<&str>) -> AccountNow {
    AccountNow::Unnamed {
        site: "github.com".into(),
        user: user.map(String::from),
        board: BoardId::of_issues(None),
    }
}

async fn stories(jira: &dyn Jira) -> Result<Vec<String>, PortError> {
    let fetched = jira.fetch(&Ask::everything()).await?;
    let stories = fetched.data.expect("data").stories.into_iter();
    Ok(stories.map(|story| story.key.0).collect())
}

async fn problem(jira: &dyn Jira) -> String {
    stories(jira).await.expect_err("fails").to_string()
}

#[tokio::test]
async fn issues_come_over_the_login_of_github() {
    let both = Both::new(ISSUES);
    let (github, stories_of) = both.accounts();
    assert_eq!(stories_of.current().account, unnamed(None));

    stories_of.prepare().await;

    assert_eq!(stories_of.current().account, of("alex"));
    let found = stories(&*stories_of).await;
    assert_eq!(found, Ok(vec!["shop/pay#1".to_string()]));
    let whole = GitHubAsk {
        whole: true,
        ..GitHubAsk::default()
    };
    assert!(
        github.fetch(&whole).await.is_ok(),
        "no other repo is needed"
    );
    assert_eq!(both.world.logins(), 1);
    assert_eq!(both.jira.seen().len(), 0);
}

/// Nobody can say yet for whom that would be.
#[tokio::test]
async fn before_the_login_is_known_nothing_is_sent() {
    let both = Both::new(ISSUES);
    let (_, account) = both.accounts();
    let soon = "GitHub isn't connected yet. Try again in a moment.";

    assert_eq!(problem(&*account).await, soon);
    let change = StatusMove {
        id: IssueId("I_1".into()),
        key: StoryKey("shop/pay#1".into()),
        expected: StatusId("S1".into()),
        to: vec![StatusId("S5".into())],
        via: None,
        fields: Vec::new(),
    };
    let moved = account.move_story(&change).await;
    assert_eq!(moved, Err(PortError::NotSent(soon.into())));
    assert_eq!(both.world.fake.seen().len(), 0);
}

#[tokio::test]
async fn a_fetch_says_why_nobody_is_connected() {
    let both = Both::new(&format!("login = \"own\"{ISSUES}"));
    both.world.store.delete(Service::Github).expect("removed");
    let (_, account) = both.accounts();
    account.prepare().await;
    let error = stories(&*account).await.expect_err("fails");
    assert!(
        matches!(
            &error,
            PortError::NotConnected {
                service: "GitHub",
                ..
            }
        ),
        "{error:?}"
    );
    assert_eq!(account.current().account, unnamed(None));

    both.world.save("ghp_made-up-unknown");
    let (_, account) = both.accounts();
    account.prepare().await;
    let error = stories(&*account).await.expect_err("fails");
    assert!(matches!(&error, PortError::Login { .. }), "{error:?}");
    assert!(error.to_string().contains("--profile work"), "{error}");
}

/// A user who opens a story waits for the connection.
#[tokio::test]
async fn a_look_at_one_story_connects_first() {
    let both = Both::new(ISSUES);
    let (_, account) = both.accounts();

    let _ = account.details(&StoryKey("shop/pay#1".into()), None).await;

    assert_eq!(both.world.logins(), 1);
    assert_eq!(account.current().account, of("alex"));
}

#[tokio::test]
async fn a_login_that_github_refuses_is_looked_for_anew() {
    let both = Both::new(ISSUES);
    let (github, account) = both.accounts();
    account.prepare().await;
    both.world.fake.edit(|data| data.expire(TOKEN));
    both.lena();
    let error = stories(&*account).await.expect_err("fails");
    assert!(matches!(&error, PortError::Login { .. }), "{error:?}");

    github.try_login_again();
    account.try_login_again();
    account.prepare().await;

    assert_eq!(account.current().account, of("lena"));
    assert!(stories(&*account).await.is_ok());
}

/// The next sync looks for another login then.
#[tokio::test]
async fn a_look_at_one_story_notices_that_the_login_ended() {
    let both = Both::new(ISSUES);
    let (github, account) = both.accounts();
    account.prepare().await;
    both.world.fake.edit(|data| data.expire(TOKEN));
    both.lena();
    let read = account.details(&StoryKey("shop/pay#1".into()), None).await;
    assert!(matches!(&read, Err(PortError::Login { .. })), "{read:?}");

    github.try_login_again();
    account.prepare().await;

    assert_eq!(account.current().account, of("lena"));
}

#[tokio::test]
async fn the_settings_can_say_who_it_has_to_be() {
    let both = Both::new(&format!("user = \"alex\"{ISSUES}"));
    let (_, account) = both.accounts();

    assert_eq!(account.current().account, unnamed(Some("alex")));
}

/// The board is the same one, so nothing of the user's work has to go.
#[tokio::test]
async fn one_repo_more_needs_no_new_login_and_is_no_other_account() {
    let both = Both::new(ISSUES);
    let (github, account) = both.accounts();
    account.prepare().await;
    assert_eq!(stories(&*account).await.map(|all| all.len()), Ok(1));

    let more = "\n[issues]\nrepos = [\"shop/pay\", \"shop/web\"]";
    both.world.write(more, &[]);
    github.try_login_again();
    account.try_login_again();

    assert_eq!(account.current().account, of("alex"));
    assert_eq!(stories(&*account).await.map(|all| all.len()), Ok(2));
    assert_eq!(both.world.logins(), 1);
}

/// Only then a pull request can close a story.
#[tokio::test]
async fn pull_requests_say_which_issues_they_close() {
    for (settings, expected) in [(ISSUES, true), (JIRA, false)] {
        let both = Both::new(settings);
        both.world.write(settings, &["shop/pay"]);
        let (github, _) = both.accounts();

        assert!(github.fetch(&GitHubAsk::default()).await.is_ok());

        let seen = both.world.fake.seen();
        let of_graphql = seen.iter().filter(|seen| seen.url.path() == "/graphql");
        let mut asked = of_graphql.map(|seen| seen.json()["variables"]["closes"].clone());
        assert!(asked.any(|closes| closes == expected), "{settings}");
    }
}

/// The connection of before asked for something else.
#[tokio::test]
async fn pull_requests_follow_the_settings_too() {
    let both = Both::new(JIRA);
    both.world.write(JIRA, &["shop/pay"]);
    let (github, _) = both.accounts();
    assert!(github.fetch(&GitHubAsk::default()).await.is_ok());
    let count = both.world.fake.seen().len();

    both.world.write(ISSUES, &["shop/pay"]);
    github.try_login_again();
    assert!(github.fetch(&GitHubAsk::default()).await.is_ok());

    let seen = both.world.fake.seen().split_off(count);
    let of_graphql = seen.iter().filter(|seen| seen.url.path() == "/graphql");
    let mut asked = of_graphql.map(|seen| seen.json()["variables"]["closes"].clone());
    assert!(asked.any(|closes| closes == true));
}

#[tokio::test]
async fn the_board_of_a_project_is_read_if_the_settings_name_one() {
    let both = Both::new(&format!("{ISSUES}\nproject = \"shop/7\""));
    let (_, account) = both.accounts();
    account.prepare().await;

    let _ = stories(&*account).await;

    let seen = both.world.fake.seen();
    let of_graphql = seen.iter().filter(|seen| seen.url.path() == "/graphql");
    let mut asked = of_graphql.map(|seen| seen.json()["variables"].clone());
    assert!(asked.any(|asked| asked["owner"] == "shop" && asked["number"] == 7));
    let board = account.current().account.known().map(|now| now.board);
    assert_eq!(board, Some(BoardId::of_issues(Some("shop/7"))));
}

/// What was read stays known, so not every look asks for all of it.
#[tokio::test]
async fn the_lists_are_not_read_anew_for_each_look() {
    let both = Both::new(ISSUES);
    let (_, account) = both.accounts();
    account.prepare().await;
    assert!(stories(&*account).await.is_ok());
    let count = both.lists();

    account.fetch(&Ask::default()).await.expect("an answer");
    assert_eq!(both.lists(), count);

    account.try_login_again();
    account.fetch(&Ask::default()).await.expect("an answer");
    assert!(both.lists() > count, "the user wants news now");
}

#[tokio::test]
async fn a_profile_can_go_from_jira_to_issues_and_back() {
    let both = Both::new(JIRA);
    both.world.write(JIRA, &["shop/pay"]);
    let (github, account) = both.accounts();
    let is_in_jira = |now: &AccountNow| now.known().is_some_and(|now| !now.is_on_github());
    assert_eq!(stories(&*account).await.map(|all| all.len()), Ok(4));
    assert!(is_in_jira(&account.current().account));
    assert_eq!(both.lists(), 0);

    both.world.write(ISSUES, &[]);
    github.try_login_again();
    account.try_login_again();
    account.prepare().await;
    assert_eq!(account.current().account, of("alex"));
    assert_eq!(stories(&*account).await.map(|all| all.len()), Ok(1));

    // Another board than before, which nobody has read.
    both.world.write(&JIRA.replace('7', "8"), &["shop/pay"]);
    github.try_login_again();
    account.try_login_again();
    let now = account.current().account.known();
    assert_eq!(now.map(|now| now.board), Some(BoardId::Jira(8)));
}

/// The login of GitHub takes other settings only at a sync by hand, and Jira's looks at
/// them all the time. A profile without any stories would lose its board.
#[tokio::test]
async fn settings_that_only_one_login_knows_yet_are_no_other_account() {
    let both = Both::new(JIRA);
    both.world.write(JIRA, &["shop/pay"]);
    let (github, account) = both.accounts();
    let whole = GitHubAsk::default();
    assert!(github.fetch(&whole).await.is_ok());

    both.world.write(ISSUES, &["shop/pay"]);

    assert_eq!(account.current().account, AccountNow::Unknown);
    let hint = "Your stories are on GitHub now. Sync to read them.";
    assert_eq!(problem(&*account).await, hint);

    github.try_login_again();
    account.prepare().await;
    assert_eq!(account.current().account, of("alex"));
}

/// Until the screens can show issues, their table means nothing here.
#[tokio::test]
async fn without_the_switch_nothing_changes() {
    let mut both = Both::new(ISSUES);
    both.world.with_issues = false;
    let (github, account) = both.accounts();

    account.prepare().await;

    assert_eq!(account.current().account, AccountNow::Nobody);
    let set_up = "No connection to Jira yet. Run: cruisectl setup --profile work";
    assert_eq!(problem(&*account).await, set_up);
    let whole = GitHubAsk::default();
    let error = github.fetch(&whole).await.expect_err("no repos");
    assert!(error.to_string().contains("Add a repo"), "{error}");
    assert_eq!(both.world.fake.seen().len(), 0);
}

/// A file with a mistake says nothing about the board.
#[tokio::test]
async fn settings_with_a_mistake_are_no_other_account() {
    let both = Both::new(ISSUES);
    let (_, account) = both.accounts();
    fs::write(both.world.settings(), "[issues]\nrepos = 7\n").expect("write");

    assert_eq!(account.current().account, AccountNow::Unknown);
}

/// Another repo of a Project belongs on the board.
#[tokio::test]
async fn only_without_a_project_the_repos_say_what_is_on_the_board() {
    let repos = |settings: &str| Both::new(settings).accounts().1.current().repos;
    assert_eq!(repos(ISSUES), Some(vec!["shop/pay".to_string()]));
    assert_eq!(repos(&format!("{ISSUES}\nproject = \"shop/7\"")), None);
    assert_eq!(repos(JIRA), None);
}

/// The pull requests wait for the same connection.
#[tokio::test]
async fn whoever_stops_waiting_for_the_connection_does_not_end_it() {
    let mut both = Both::new(ISSUES);
    both.world.connecting = Duration::from_millis(200);
    let (_, account) = both.accounts();

    let waiting = timeout(Duration::from_millis(50), account.prepare()).await;

    assert!(waiting.is_err());
    account.prepare().await;
    assert_eq!(account.current().account, of("alex"));
    assert_eq!(both.world.logins(), 1);
}

/// Otherwise they form a line while GitHub hangs, and all of them ask once it answers.
#[tokio::test]
async fn rounds_that_give_up_share_one_try_to_connect() {
    let mut both = Both::new(ISSUES);
    both.world.connecting = Duration::from_millis(300);
    both.world.fake.disappear();
    let (_, account) = both.accounts();
    for _ in 0..5 {
        let waiting = timeout(Duration::from_millis(20), account.prepare()).await;
        assert!(waiting.is_err());
    }

    account.prepare().await;

    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(both.world.logins(), 1);
    account.prepare().await;
    assert_eq!(both.world.logins(), 2, "the next round tries again");
}
