//! A board of issues, which comes with the login of GitHub.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use super::create::ai::support::{FakeAi, NOTE, ended, write_all};
use super::create::drafts;
use super::fake::{Reply as FakeReply, after, failing};
use super::login::Two;
use super::*;
use crate::domain::report::Detail;
use crate::domain::samples::account_on_github;
use crate::domain::{
    AiRequest, BoardId, Content, IssueGap, IssueParts, LogEntry, PostAnswer, PostKind, PostRequest,
    StatusId, StoryAnswer, StoryDetails, StoryRequest, StoryService, Subject, ToReview,
};
use crate::engine::Desk;
use crate::engine::github_account::issues::tests::{Both, ISSUES, JIRA, list, of};
use crate::engine::github_account::tests::TOKEN;
use crate::engine::report::tests::{days, later, line};
use crate::github::fake::Reply;
use crate::jira::refused;
use crate::ports::{
    AccountNow, Ask, Fetched, IssueClosed, Jira, LoginProblem, Ports, RankMove, Refusal,
    SprintMove, StoryMoved, Unplanned,
};
use crate::secrets::SecretStore;
use crate::store::mark_github;

mod writing;

struct Profile {
    both: Both,
    dir: TempDir,
}

impl Profile {
    fn new(settings: &str) -> Self {
        Self {
            both: Both::new(settings),
            dir: tempfile::tempdir().expect("temp dir"),
        }
    }

    /// An engine as it starts with the data on the disk.
    fn start(&self) -> Engine {
        let (github, jira) = self.both.accounts();
        let ports = Ports {
            jira,
            github: github.clone(),
            hands: github,
            agents: Fake::new(),
        };
        Engine::with_pause(ports, open_store(&self.dir), false, Duration::ZERO)
    }

    /// The same after a sync that everything was saved of.
    async fn synced(&self) -> Engine {
        let engine = self.start();
        engine.sync().await;
        engine.saved().await;
        engine
    }

    /// Settings with another board, which GitHub can't answer for.
    fn unplug(&self, settings: &str) {
        self.both.world.write(settings, &[]);
        self.both.world.fake.disappear();
    }
}

fn keys(engine: &Engine) -> Vec<String> {
    let now = engine.subscribe().borrow().clone();
    now.stories
        .iter()
        .map(|story| story.key.0.clone())
        .collect()
}

fn shown_service(engine: &Engine) -> StoryService {
    engine.subscribe().borrow().service
}

fn account_of(engine: &Engine) -> AccountNow {
    let account = engine.lock().whose.account.clone();
    account.map_or(AccountNow::Nobody, AccountNow::Known)
}

#[tokio::test]
async fn a_saved_board_of_issues_is_there_before_anybody_is_connected() {
    let profile = Profile::new(ISSUES);
    let engine = profile.synced().await;
    assert_eq!(keys(&engine), ["shop/pay#1"]);
    assert_eq!(account_of(&engine), of("alex"));
    profile.both.world.fake.disappear();

    let engine = profile.start();
    assert_eq!(keys(&engine), ["shop/pay#1"]);
    engine.sync().await;

    assert_eq!(keys(&engine), ["shop/pay#1"], "GitHub can't be reached");
    assert_eq!(account_of(&engine), of("alex"));
}

#[tokio::test]
async fn the_board_goes_if_the_settings_say_that_it_is_another_one() {
    let other_project = format!("{ISSUES}\nproject = \"shop/7\"");
    let other_user = format!("user = \"lena\"{ISSUES}");
    let other_site = format!("host = \"example.ghe.com\"{ISSUES}");
    for settings in [&*other_project, &*other_user, &*other_site, JIRA] {
        let profile = Profile::new(ISSUES);
        profile.synced().await;
        profile.unplug(settings);

        let engine = profile.start();

        assert_eq!(keys(&engine), [""; 0], "{settings}");
        assert!(engine.lock().whose.left_for_good, "{settings}");
    }
}

#[tokio::test]
async fn the_board_of_jira_goes_if_the_stories_are_issues_now() {
    let profile = Profile::new(JIRA);
    assert_eq!(keys(&profile.synced().await).len(), 4);
    profile.unplug(ISSUES);

    let engine = profile.start();

    assert_eq!(keys(&engine), [""; 0]);
    assert!(engine.lock().whose.left_for_good);
}

#[tokio::test]
async fn it_goes_at_a_sync_too_even_if_nobody_can_be_asked() {
    let profile = Profile::new(JIRA);
    let engine = profile.synced().await;
    profile.unplug(ISSUES);

    engine.try_login_again();
    engine.sync().await;

    assert_eq!(keys(&engine), [""; 0]);
    assert_eq!(account_of(&engine), AccountNow::Nobody);
    assert!(engine.lock().whose.left_for_good);
}

/// Such as one from before accounts were saved. Nobody knows that the user has left it.
#[tokio::test]
async fn a_board_of_nobody_is_not_shown_as_the_issues() {
    let profile = Profile::new(ISSUES);
    let engine = profile.synced().await;
    let mut state = engine.lock();
    let now = AccountNow::Unnamed {
        site: "github.com".into(),
        user: None,
        board: BoardId::of_issues(None),
    };
    assert!(!state.is_foreign(&now));

    state.whose.account = None;

    assert!(state.is_foreign(&now) && !state.has_left_for(&now));
}

/// Without `user` in the settings, only GitHub knows it.
#[tokio::test]
async fn another_person_who_logs_in_to_github_gets_a_board_of_their_own() {
    let profile = Profile::new(ISSUES);
    let engine = profile.synced().await;
    let login = *engine.logins().borrow();
    profile.both.lena();

    let feeds = engine.login_changed(Service::Github);

    assert_eq!(feeds, [Feed::GitHub, Feed::Jira]);
    assert!(
        *engine.logins().borrow() > login,
        "older answers don't count"
    );
    assert_eq!(
        keys(&engine),
        ["shop/pay#1"],
        "it may still be the same one"
    );
    engine.sync_feed(Feed::Jira, By::Engine).await;
    assert_eq!(account_of(&engine), of("lena"));
    assert_eq!(engine.subscribe().borrow().me.name, "lena");
    assert!(engine.lock().whose.left_for_good);
}

/// GitHub doesn't have to answer first.
#[tokio::test]
async fn a_login_looks_whether_the_settings_name_somebody_else_now() {
    let profile = Profile::new(ISSUES);
    let engine = profile.synced().await;
    let settings = format!("user = \"lena\"{ISSUES}");
    profile.both.world.write(&settings, &[]);

    engine.login_changed(Service::Github);

    assert_eq!(keys(&engine), [""; 0]);
}

#[tokio::test]
async fn a_logout_from_github_takes_the_issues_along() {
    let profile = Profile::new(ISSUES);
    let engine = profile.synced().await;
    let world = &profile.both.world;
    world.store.delete(Service::Github).expect("removed");

    let feeds = engine.logged_out(Service::Github);

    assert_eq!(feeds, [Feed::GitHub, Feed::Jira]);
    assert_eq!(keys(&engine), [""; 0]);
    engine.sync().await;
    engine.saved().await;
    assert_eq!(keys(&profile.start()), [""; 0]);
}

/// The settings can say nothing then.
#[tokio::test]
async fn a_logout_takes_them_along_despite_a_mistake_in_the_settings() {
    let profile = Profile::new(ISSUES);
    let engine = profile.synced().await;
    std::fs::write(profile.both.world.settings(), "[issues]\nrepos = 7\n").expect("write");

    engine.logged_out(Service::Github);

    assert_eq!(keys(&engine), [""; 0]);
}

/// The engine was killed before it heard of the logout.
#[tokio::test]
async fn the_next_start_deletes_the_issues_that_a_logout_did_not_get_to() {
    for (settings, left) in [(ISSUES, 0), (JIRA, 4)] {
        let profile = Profile::new(settings);
        profile.synced().await;
        mark_github(&database(&profile.dir)).expect("mark");

        assert_eq!(keys(&profile.start()).len(), left);
    }
}

/// Nothing was shown before.
#[tokio::test]
async fn the_first_login_to_github_brings_the_issues() {
    let profile = Profile::new(ISSUES);
    let world = &profile.both.world;
    world.store.delete(Service::Github).expect("deleted");
    let engine = profile.synced().await;
    assert_eq!(keys(&engine), [""; 0]);
    world.save(TOKEN);

    let feeds = engine.login_changed(Service::Github);

    assert_eq!(feeds, [Feed::GitHub, Feed::Jira]);
    for feed in feeds {
        // As the server does it.
        engine.forget_rejection(*feed);
        engine.sync_feed(*feed, By::Engine).await;
    }
    assert_eq!(keys(&engine), ["shop/pay#1"]);
}

#[tokio::test]
async fn a_login_to_github_changes_nothing_on_a_board_of_jira() {
    let profile = Profile::new(JIRA);
    let engine = profile.synced().await;
    let login = *engine.logins().borrow();
    assert_eq!(engine.login_changed(Service::Github), [Feed::GitHub]);
    assert_eq!(engine.logged_out(Service::Github), [Feed::GitHub]);
    assert_eq!(keys(&engine).len(), 4);
    assert_eq!(*engine.logins().borrow(), login);
}

/// The user edits the settings and syncs.
#[tokio::test]
async fn a_sync_by_hand_takes_the_other_source() {
    let profile = Profile::new(JIRA);
    let engine = profile.synced().await;
    assert_eq!(engine.lock().service().name(), "Jira");
    assert_eq!(shown_service(&engine), StoryService::Jira);
    profile.both.world.write(ISSUES, &[]);

    engine.try_login_again();
    engine.sync().await;

    assert_eq!(keys(&engine), ["shop/pay#1"]);
    assert_eq!(account_of(&engine), of("alex"));
    assert_eq!(engine.lock().service().name(), "GitHub");
    assert_eq!(shown_service(&engine), StoryService::GitHub);
}

/// The screens then don't tell the user to connect Jira.
#[tokio::test]
async fn the_screens_know_the_service_before_anybody_is_connected() {
    let profile = Profile::new(ISSUES);
    profile.both.world.fake.disappear();

    let engine = profile.start();

    assert_eq!(shown_service(&engine), StoryService::GitHub);
    engine.sync().await;
    assert_eq!(shown_service(&engine), StoryService::GitHub);
}

/// What the setup and a login to Jira tell the engine.
#[tokio::test]
async fn a_login_to_jira_brings_its_board_in_place_of_the_issues() {
    let profile = Profile::new(ISSUES);
    let engine = profile.synced().await;
    profile.both.world.write(JIRA, &[]);

    for feed in engine.login_changed(Service::Jira) {
        engine.forget_rejection(*feed);
        engine.sync_feed(*feed, By::Engine).await;
    }

    assert_eq!(keys(&engine).len(), 4);
    let AccountNow::Known(account) = account_of(&engine) else {
        panic!("nobody");
    };
    assert_eq!(account.site, "example.atlassian.net");
}

#[tokio::test]
async fn a_login_to_jira_leaves_the_one_to_github_alone() {
    for settings in [ISSUES, JIRA] {
        let profile = Profile::new(settings);
        let engine = profile.synced().await;
        let before = keys(&engine);
        let logins = profile.both.world.logins();

        engine.login_changed(Service::Jira);
        engine.sync().await;

        assert_eq!(profile.both.world.logins(), logins, "{settings}");
        assert_eq!(keys(&engine), before);
    }
}

fn of_repos(repos: &[&str]) -> String {
    format!("\n[issues]\nrepos = {repos:?}")
}

/// GitHub answers only for these repos.
fn only_reads(profile: &Profile, repos: &'static [&str]) {
    profile.both.world.fake.edit(|data| {
        *data = std::mem::take(data).answers("Issues", move |asked| {
            if repos.iter().any(|name| asked["name"] == **name) {
                list(asked)
            } else {
                Reply::text(500, "")
            }
        });
    });
}

#[tokio::test]
async fn issues_of_a_repo_that_was_taken_out_go_whatever_github_says() {
    let cases: [(&[&str], &'static [&str], &[&str]); 3] = [
        (&["shop/web"], &[], &[]),
        (&["shop/web", "shop/app"], &["web"], &["shop/web#1"]),
        (&["shop/app", "shop/pay"], &[], &["shop/pay#1"]),
    ];
    for (repos, readable, left) in cases {
        let profile = Profile::new(ISSUES);
        let engine = profile.synced().await;
        profile.both.world.write(&of_repos(repos), &[]);
        only_reads(&profile, readable);

        engine.try_login_again();
        engine.sync().await;

        assert_eq!(keys(&engine), left, "{repos:?}");
        engine.saved().await;
        let engine = profile.start();
        assert_eq!(keys(&engine), left, "{repos:?} after a restart");
        engine.sync().await;
        assert_eq!(keys(&engine), left, "{repos:?} after a restart and a sync");
    }
}

/// The settings changed while no engine ran, and there is no network.
#[tokio::test]
async fn a_start_shows_no_issues_of_a_repo_that_was_taken_out() {
    let profile = Profile::new(&of_repos(&["shop/pay", "shop/web"]));
    assert_eq!(keys(&profile.synced().await).len(), 2);
    profile.unplug(&of_repos(&["shop/web", "shop/app"]));

    let engine = profile.start();

    assert_eq!(keys(&engine), ["shop/web#1"]);
    assert_eq!(account_of(&engine), of("alex"));
    engine.saved().await;
    profile.both.world.write(ISSUES, &[]);
    assert_eq!(keys(&profile.start()), [""; 0], "the disk has it neither");
}

#[tokio::test]
async fn capital_letters_make_no_other_repo() {
    let profile = Profile::new(&of_repos(&["Shop/Pay"]));
    profile.synced().await;
    profile.unplug(ISSUES);

    assert_eq!(keys(&profile.start()), ["Shop/Pay#1"]);
}

/// GitHub finds it by its old name too, and tells the new one.
#[tokio::test]
async fn a_repo_with_a_new_name_keeps_its_issues_while_the_settings_stay() {
    let profile = Profile::new(ISSUES);
    profile.both.world.fake.edit(|data| {
        data.change("Issues", |body| {
            body["data"]["repository"]["nameWithOwner"] = "shop/checkout".into();
        });
    });
    let engine = profile.synced().await;
    assert_eq!(keys(&engine), ["shop/checkout#1"]);

    let _ = engine
        .details(StoryKey("shop/checkout#1".into()), None)
        .await;
    assert_eq!(keys(&engine), ["shop/checkout#1"]);
    engine.sync().await;

    assert_eq!(keys(&engine), ["shop/checkout#1"]);
}

/// To this engine, what is before the number of a key is a repo. The fake can change its
/// stories in more ways than issues can.
#[tokio::test(start_paused = true)]
async fn what_the_user_does_goes_on_if_another_repo_is_taken_out() {
    let two = Two::of(account_on_github()).await;
    let engine = &two.t.engine;
    let login = *engine.logins().borrow();
    let desk = Desk::new(drafts(&two.t.dir), None);
    engine.keep_drafts(desk).await;
    let start = PostRequest::Start {
        key: StoryKey("PAY-142".into()),
        kind: PostKind::Comment,
    };
    let PostAnswer::Page(page) = engine.post(Some(account_on_github()), start).await else {
        panic!("no page");
    };
    two.t.act(move_to("PAY-142", "In Review")).await;
    {
        let mut state = engine.lock();
        let mut other = state.board.stories[0].clone();
        (other.id, other.key) = (IssueId("7".into()), StoryKey("WEB-7".into()));
        state.board.stories.push(other);
        engine.publish(&mut state);
    }
    assert!(keys(engine).contains(&"WEB-7".into()));
    two.t.fake.on_change(after(5));
    let moving = {
        let (engine, me) = (engine.clone(), two.t.me);
        tokio::spawn(async move {
            engine
                .act(me, 0, move_to("PAY-155", "In Progress"), true)
                .await
        })
    };
    sleep(Duration::from_secs(1)).await;
    two.t.fake.on_fetch(failing(PortError::Offline));

    *two.switch.repos.lock().expect("lock") = Some(vec!["pay".into()]);
    engine.sync_feed(Feed::Jira, By::Engine).await;

    assert!(keys(engine).iter().all(|key| key.starts_with("PAY-")));
    assert!(!keys(engine).is_empty());
    assert_eq!(
        moving.await.expect("no panic"),
        done("Moved PAY-155 to In Progress.")
    );
    assert_eq!(*engine.logins().borrow(), login);
    assert!(!engine.lock().whose.left_for_good);
    assert!(
        engine
            .lock()
            .posts
            .draft(page.id, &Some(account_on_github()))
            .is_some()
    );
    two.t.fake.on_change(FakeReply::default());
    two.t.fake.on_fetch(FakeReply::default());
    engine.sync().await;
    two.t.undo().await;
    two.t.undo().await;
    assert_eq!(two.t.column("PAY-142"), "In Progress");
}

/// The question was still about the repo.
#[tokio::test(start_paused = true)]
async fn an_answer_from_before_the_repo_was_taken_out_does_not_count() {
    let two = Two::of(account_on_github()).await;
    let engine = two.t.engine.clone();
    engine.lock().forget_answer(); // So it is one with all stories.
    two.t.fake.on_fetch(after(5));
    let sync = tokio::spawn({
        let engine = engine.clone();
        async move { engine.sync_feed(Feed::Jira, By::Engine).await }
    });
    sleep(Duration::from_secs(1)).await;

    *two.switch.repos.lock().expect("lock") = Some(vec!["WEB".into()]);
    let _ = engine.details(StoryKey("PAY-142".into()), None).await;
    assert_eq!(keys(&engine), [""; 0]);
    sync.await.expect("no panic");

    assert_eq!(keys(&engine), [""; 0]);
}

/// Somebody else looked at the settings when the answer was there, but not taken yet.
#[tokio::test(start_paused = true)]
async fn an_answer_is_taken_only_for_the_repos_it_was_asked_for() {
    let two = Two::of(account_on_github()).await;
    let engine = &two.t.engine;
    let login = *engine.logins().borrow();
    let answer = two.t.fake.fetch(&Ask::everything()).await;
    let asked = engine.lock().whose.repos.clone();
    engine.change(|state| {
        state.keep_repos(Some(vec!["WEB".into()]));
    });

    assert!(!engine.take_fetched(login, asked.as_deref(), answer.clone()));
    assert_eq!(keys(engine), [""; 0]);

    assert!(engine.take_fetched(login, Some(&["WEB".into()]), answer));
}

/// Otherwise the last answer comes back, with what was in the repo.
#[tokio::test(start_paused = true)]
async fn after_other_repos_nothing_changed_is_no_answer() {
    let two = Two::of(account_on_github()).await;
    let engine = &two.t.engine;
    engine.sync().await;
    assert!(two.t.fake.asked().last().is_some_and(|ask| !ask.whole));

    *two.switch.repos.lock().expect("lock") = Some(vec!["WEB".into()]);
    engine.sync().await;

    assert!(two.t.fake.asked().last().is_some_and(|ask| ask.whole));
}

/// One issue, which GitHub closes and opens again.
fn that_moves(profile: &Profile) -> Arc<Mutex<bool>> {
    let is_open = Arc::new(Mutex::new(true));
    let state = |is_open: bool| if is_open { "OPEN" } else { "CLOSED" };
    let (listed, seen) = (is_open.clone(), is_open.clone());
    let set = |to: bool| {
        let is_open = is_open.clone();
        move |_: &Value| {
            *is_open.lock().expect("lock") = to;
            let issue = json!({"state": state(to), "stateReason": null});
            Reply::json(200, &json!({"data": {"made": {"issue": issue}}}))
        }
    };
    let (close, reopen) = (set(false), set(true));
    profile.both.world.fake.edit(|data| {
        *data = std::mem::take(data)
            .answers("Issues", move |asked| {
                let is_open = *listed.lock().expect("lock");
                let mut open = asked.clone();
                open["states"][0] = "OPEN".into();
                let is_asked = asked["states"][0] == state(is_open);
                list(&open).changed(|body: &mut Value| {
                    let nodes = &mut body["data"]["repository"]["issues"]["nodes"];
                    nodes[0]["state"] = state(is_open).into();
                    if !is_open {
                        nodes[0]["closedAt"] = Timestamp::now().to_string().into();
                    }
                    if !is_asked {
                        *nodes = json!([]);
                    }
                })
            })
            .answers("WhereIs", move |_| {
                let issue = json!({
                    "number": 1,
                    "state": state(*seen.lock().expect("lock")),
                    "stateReason": null,
                    "repository": {
                        "nameWithOwner": "shop/pay",
                        "planningStatuses": {"nodes": []},
                    },
                    "status": null,
                });
                Reply::graph(&json!({"node": issue}), &[])
            })
            .answers("Close", close)
            .answers("Reopen", reopen);
    });
    is_open
}

fn column_of(engine: &Engine) -> String {
    let now = engine.subscribe().borrow().clone();
    let story = &now.stories[0];
    let mut columns = now.columns.iter();
    let column = columns.find(|column| column.statuses.contains(&story.status.id));
    column.expect("a column").name.clone()
}

#[tokio::test]
async fn an_issue_goes_to_another_column_and_back() {
    let profile = Profile::new(ISSUES);
    let is_open = that_moves(&profile);
    let engine = profile.synced().await;
    assert_eq!(column_of(&engine), "Backlog");
    let me = Uuid::new_v4();
    let (key, to) = (StoryKey("shop/pay#1".into()), StatusId("closed".into()));

    let moved = engine.act(me, 0, Action::move_story(key, to), true).await;

    assert_eq!(moved, done("Moved shop/pay#1 to Done."));
    assert!(!*is_open.lock().expect("lock"));
    engine.sync().await;
    assert_eq!(column_of(&engine), "Done");

    let offer = engine.undo_offer(me).expect("an undo");
    let undone = engine.act(me, 1, Action::undo(offer.change), true).await;

    assert!(matches!(undone, Done(_)), "{undone:?}");
    assert!(*is_open.lock().expect("lock"));
    engine.sync().await;
    assert_eq!(column_of(&engine), "Backlog");
}

/// The status of the only issue. Its repo has these, and "In review" is where the team looks.
#[derive(Clone)]
struct Moving {
    now: std::sync::Arc<Mutex<&'static str>>,
    /// What GitHub says about the repo and the login when it is asked where the issue can go.
    has_statuses: std::sync::Arc<Mutex<bool>>,
    may_move: std::sync::Arc<Mutex<bool>>,
}

impl Moving {
    /// Somebody works on the issue.
    fn new(profile: &Profile) -> Self {
        let moving = Self {
            now: std::sync::Arc::new(Mutex::new("S3")),
            has_statuses: std::sync::Arc::new(Mutex::new(true)),
            may_move: std::sync::Arc::new(Mutex::new(true)),
        };
        let (listed, which, at, set) = (
            moving.clone(),
            moving.clone(),
            moving.clone(),
            moving.clone(),
        );
        profile.both.world.fake.edit(|data| {
            *data = std::mem::take(data)
                .answers("Issues", move |asked| listed.list(asked))
                .answers("WhichIssue", move |asked| {
                    let may_move = *which.may_move.lock().expect("lock");
                    let id = asked["number"].to_string();
                    let issue = json!({"id": id, "viewerCanSetStatus": may_move});
                    Reply::graph(&json!({"repository": {"issue": issue}}), &[])
                })
                .answers("WhereIs", move |asked| at.place(asked))
                .answers("SetStatus", move |asked| {
                    let to = asked["status"].as_str().expect("an ID");
                    let known = ["S3", "S4", "S5"].into_iter().find(|id| *id == to);
                    set.put(known.expect("a status of the repo"));
                    let issue = json!({"state": "OPEN", "stateReason": null, "status": set.now()});
                    Reply::graph(&json!({"made": {"issue": issue}}), &[])
                });
        });
        moving
    }

    fn status(id: &str) -> Value {
        let (name, key, state) = match id {
            "S3" => ("In progress", "started", "OPEN"),
            "S4" => ("In review", "started", "OPEN"),
            _ => ("Done", "completed", "CLOSED"),
        };
        json!({"id": id, "name": name, "category": {"key": key, "state": state}})
    }

    fn all() -> Value {
        let all = ["S3", "S4", "S5"].map(Self::status);
        json!({"nodes": all})
    }

    fn put(&self, id: &'static str) {
        *self.now.lock().expect("lock") = id;
    }

    fn now(&self) -> Value {
        Self::status(*self.now.lock().expect("lock"))
    }

    fn list(&self, asked: &Value) -> Reply {
        list(asked).changed(|body: &mut Value| {
            let repo = &mut body["data"]["repository"];
            repo["planningStatuses"] = Self::all();
            for issue in repo["issues"]["nodes"].as_array_mut().expect("a list") {
                issue["status"] = self.now();
            }
        })
    }

    fn place(&self, asked: &Value) -> Reply {
        // The list has another ID for the only issue.
        let number = asked["id"].as_str().and_then(|id| id.parse().ok());
        let has_statuses = *self.has_statuses.lock().expect("lock");
        let all = has_statuses.then(Self::all);
        let issue = json!({
            "number": number.unwrap_or(1_u64),
            "state": "OPEN",
            "stateReason": null,
            "repository": {"nameWithOwner": "shop/pay", "planningStatuses": all},
            "status": has_statuses.then(|| self.now()),
        });
        Reply::graph(&json!({"node": issue}), &[])
    }
}

async fn where_to(engine: &Engine, key: &str) -> ToReview {
    let at = Subject::ToReview {
        story: StoryKey(key.into()),
        repo: "shop/pay".into(),
    };
    match *engine.look_at(at).await.expect("an answer") {
        Content::ToReview(to) => to,
        other => panic!("{other:?}"),
    }
}

async fn why_it_stays(engine: &Engine) -> String {
    match where_to(engine, "shop/pay#1").await {
        ToReview::Stays { why, .. } => why,
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn an_issue_waits_for_the_review_of_its_pull_request_in_its_own_column() {
    let profile = Profile::new(ISSUES);
    Moving::new(&profile);
    let engine = profile.synced().await;

    let to = where_to(&engine, "shop/pay#1").await;
    let trip = to.trip().expect("a way");
    let ids = [&trip.from, &trip.to].map(|status| status.id.0.as_str());
    assert_eq!(ids, ["S3", "S4"]);
    assert_eq!(trip.column.as_deref(), Some("In review"));

    let ToReview::Stays { why, .. } = where_to(&engine, "shop/pay#9").await else {
        panic!("the board doesn't show it");
    };
    assert!(why.ends_with("Move it on GitHub."), "{why}");
}

/// GitHub moves an issue itself once its pull request is no draft any more, and that can be
/// between the look of the form and our move.
#[tokio::test]
async fn an_issue_that_github_has_moved_already_is_left_there() {
    let me = Uuid::new_v4();
    for (meanwhile, says) in [
        ("S4", "shop/pay#1 is in In review already."),
        ("S5", "shop/pay#1 was in In progress and is now in Done."),
    ] {
        let profile = Profile::new(ISSUES);
        let moving = Moving::new(&profile);
        let engine = profile.synced().await;
        let to = where_to(&engine, "shop/pay#1").await;
        let trip = to.trip().expect("a way");
        moving.put(meanwhile);

        let account = trip.account.as_ref();
        let moved = engine.act_for(account, me, 0, trip.action(), true).await;

        let (Done(text) | ActionOutcome::Failed(text)) = moved else {
            panic!("{moved:?}");
        };
        assert!(text.contains(says), "{text}");
        assert_eq!(*moving.now.lock().expect("lock"), meanwhile);
        assert!(engine.undo_offer(me).is_none(), "{meanwhile}");
    }
}

#[tokio::test]
async fn an_issue_comes_back_from_the_review() {
    let profile = Profile::new(ISSUES);
    let moving = Moving::new(&profile);
    let engine = profile.synced().await;
    let to = where_to(&engine, "shop/pay#1").await;
    let trip = to.trip().expect("a way");
    let me = Uuid::new_v4();

    let account = trip.account.as_ref();
    let moved = engine.act_for(account, me, 0, trip.action(), true).await;
    assert_eq!(moved, done("Moved shop/pay#1 to In review."));
    assert_eq!(*moving.now.lock().expect("lock"), "S4");

    let offer = engine.undo_offer(me).expect("an undo");
    let undone = engine.act(me, 1, Action::undo(offer.change), true).await;
    assert!(matches!(undone, Done(_)), "{undone:?}");
    assert_eq!(*moving.now.lock().expect("lock"), "S3");
}

/// The other issues of the board can have statuses, so only the issue itself tells it.
#[tokio::test]
async fn an_issue_without_statuses_can_not_wait_for_a_review() {
    let profile = Profile::new(ISSUES);
    let moving = Moving::new(&profile);
    let engine = profile.synced().await;
    *moving.has_statuses.lock().expect("lock") = false;

    let key = "shop/pay#1";
    let to = where_to(&engine, key).await;

    assert_eq!(to, ToReview::OnlyOpenOrClosed(StoryKey(key.into())));
}

#[tokio::test]
async fn an_issue_that_the_login_may_not_move_stays() {
    let profile = Profile::new(ISSUES);
    let moving = Moving::new(&profile);
    let engine = profile.synced().await;
    *moving.may_move.lock().expect("lock") = false;

    let why = why_it_stays(&engine).await;
    let start = "Your login may not change the status of this issue";
    assert!(why.starts_with(start), "{why}");

    // Then nobody has to move it.
    moving.put("S4");
    let to = where_to(&engine, "shop/pay#1").await;
    assert!(matches!(to, ToReview::There { .. }), "{to:?}");
}

#[tokio::test]
async fn a_move_of_an_issue_that_got_lost_names_github() {
    let profile = Profile::new(ISSUES);
    that_moves(&profile);
    let engine = profile.synced().await;
    let key = || StoryKey("shop/pay#1".into());
    let gone = Action::move_story(StoryKey("shop/pay#9".into()), StatusId("closed".into()));
    let ActionOutcome::Failed(why) = engine.act(Uuid::new_v4(), 0, gone, true).await else {
        panic!("it isn't there");
    };
    assert!(why.contains("Look for it on GitHub."), "{why}");

    profile.both.world.fake.edit(|data| {
        data.change("Close", |body| *body = json!({"data": {"made": {}}}));
        data.change("Issues", |body| *body = Value::Null);
    });
    let to = Action::move_story(key(), StatusId("closed".into()));
    let moved = engine.act(Uuid::new_v4(), 1, to, true).await;

    let ActionOutcome::Failed(why) = moved else {
        panic!("nobody knows: {moved:?}");
    };
    assert!(why.contains("GitHub") && !why.contains("Jira"), "{why}");
    assert!(why.contains("unclear"), "{why}");
}

#[tokio::test(start_paused = true)]
async fn an_action_for_the_issues_of_another_account_is_not_sent_to_github() {
    let t = synced_engine().await;
    let for_issues = Some(account_on_github());
    let action = move_to("PAY-155", "In Progress");
    let acted = t.engine.act_for(for_issues.as_ref(), t.me, 0, action, true);
    let ActionOutcome::Failed(why) = acted.await else {
        panic!("it was sent");
    };
    let start = "This wasn't sent to GitHub, because the account changed.";
    assert!(why.starts_with(start), "{why}");
}

/// It never finds out whose login it is.
struct Stuck(Arc<Fake>);

#[async_trait]
impl Jira for Stuck {
    async fn fetch(&self, ask: &Ask) -> Result<Fetched, PortError> {
        self.0.fetch(ask).await
    }

    async fn details(&self, _: &StoryKey, _: Option<u64>) -> Result<StoryDetails, PortError> {
        Err(PortError::Offline)
    }

    async fn move_story(&self, _: &StatusMove) -> Result<StoryMoved, PortError> {
        Err(PortError::Offline)
    }

    async fn rank(&self, _: &RankMove) -> Result<(), PortError> {
        Err(PortError::Offline)
    }

    async fn set_sprint(&self, _: &SprintMove) -> Result<Vec<Refusal>, Unplanned> {
        Err(PortError::Offline.into())
    }

    async fn prepare(&self) {
        std::future::pending::<()>().await;
    }
}

fn stuck() -> (Engine, TempDir) {
    let dir = tempfile::tempdir().expect("temp dir");
    let fake = Fake::new();
    let ports = Ports {
        jira: Arc::new(Stuck(fake.clone())),
        ..fake.ports()
    };
    let engine = Engine::with_pause(ports, open_store(&dir), false, Duration::ZERO);
    (engine, dir)
}

#[tokio::test(start_paused = true)]
async fn a_service_that_never_says_who_is_logged_in_does_not_stop_the_syncs() {
    let (engine, _dir) = stuck();

    let sync = tokio::time::timeout(Duration::from_secs(600), engine.sync());

    assert!(sync.await.is_ok());
    assert_eq!(keys(&engine).len(), 14);
}

#[tokio::test(start_paused = true)]
async fn an_engine_that_stops_does_not_wait_for_it() {
    let (engine, _dir) = stuck();
    let syncing = engine.clone();
    let sync = tokio::spawn(async move { syncing.sync().await });
    sleep(Duration::from_secs(1)).await;

    engine.give_up_running();
    sleep(Duration::from_millis(1)).await;

    assert!(sync.is_finished());
    assert_eq!(keys(&engine), [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn a_new_login_does_not_wait_for_it_either() {
    let (engine, _dir) = stuck();
    let syncing = engine.clone();
    let sync = tokio::spawn(async move { syncing.sync_feed(Feed::Jira, By::Engine).await });
    sleep(Duration::from_secs(1)).await;

    engine.login_changed(Service::Jira);
    sleep(Duration::from_millis(1)).await;

    assert!(sync.is_finished());
}

/// An engine whose stories are issues. The tests say what GitHub answers.
async fn made_up() -> Setup {
    Two::of(account_on_github()).await.t
}

#[tokio::test(start_paused = true)]
async fn what_goes_wrong_with_issues_is_about_github() {
    let t = made_up().await;
    t.fake.on_fetch(after(310));
    t.engine.sync().await;
    assert_eq!(t.now().problems, ["GitHub didn't answer in time."]);

    t.engine.change(|state| {
        state.empty_board();
        state.take_jira(Ok(Fetched {
            data: None,
            missing: Vec::new(),
            problems: Vec::new(),
            cut: Vec::new(),
        }));
    });
    assert_eq!(t.now().problems, ["GitHub sent no data. Sync again."]);

    t.fake.on_story(after(70));
    let details = t.engine.details(StoryKey("PAY-142".into()), None).await;
    let why = details.expect_err("no story").why;
    assert_eq!(why, "GitHub didn't answer in time.");
}

/// It's one login with one limit, so the issues and everything else wait together.
#[tokio::test(start_paused = true)]
async fn a_pause_of_github_is_told_once() {
    let now = Timestamp::now();
    let until = |seconds| now + SignedDuration::from_secs(seconds);
    let busy = |seconds| {
        failing(PortError::Busy {
            until: until(seconds),
        })
    };
    for (issues, others) in [(600, 660), (660, 600)] {
        let t = made_up().await;
        t.fake.on_fetch(busy(issues));
        t.fake.on_github(busy(others));

        t.engine.sync().await;

        let pauses = t.now().pauses.clone();
        let told: Vec<_> = pauses.iter().map(|x| (&*x.service, x.until)).collect();
        assert_eq!(told, [("GitHub", Some(until(660)))]);
    }
}

#[tokio::test(start_paused = true)]
async fn a_login_that_github_refuses_is_told_once() {
    let t = made_up().await;
    t.fake.on_fetch(failing(refused(LoginProblem::Rejected)));
    t.fake.on_github(failing(refused(LoginProblem::Rejected)));

    t.engine.sync().await;

    let line = format!("GitHub: {}", refused(LoginProblem::Rejected));
    assert_eq!(t.now().problems, [line]);
    let pauses = t.now().pauses.clone();
    let told: Vec<_> = pauses.iter().map(|x| (&*x.service, x.until)).collect();
    assert_eq!(told, [("GitHub", None)]);
}

/// Nobody was connected yet, so there is no account that could say it.
#[tokio::test(start_paused = true)]
async fn the_first_sync_of_issues_is_about_github_too() {
    let profile = Profile::new(ISSUES);
    profile.both.world.fake.disappear();
    let engine = profile.start();
    assert_eq!(account_of(&engine), AccountNow::Nobody);

    engine.sync().await;

    assert_eq!(engine.lock().service().name(), "GitHub");
}

/// With a mistake in the settings, only the saved board knows it.
#[tokio::test]
async fn a_start_knows_whose_stories_it_shows() {
    let profile = Profile::new(ISSUES);
    profile.synced().await;
    profile.both.world.fake.disappear();
    for settings in [ISSUES, "\n[issues]\nrepos = 7"] {
        profile.both.world.write(settings, &[]);

        let engine = profile.start();

        assert_eq!(keys(&engine), ["shop/pay#1"], "{settings}");
        assert_eq!(engine.lock().service().name(), "GitHub", "{settings}");
    }
}

#[tokio::test]
async fn a_report_has_the_pages_of_issues_and_says_what_it_lacks() {
    let t = made_up().await;
    t.engine.lock().board.stories[0].key = StoryKey("shop/pay#1".into());
    let why = PortError::Refused("Not yet.".into());
    t.fake.jira_did.lock().expect("lock").1 = Err(why);
    let done = LogEntry {
        site: Some("github.com".into()),
        ..line(later(0), "move to Done", "shop/pay#1")
    };
    open_store(&t.dir).append_log(&done).expect("append");

    let report = t.engine.look_at(Subject::Report(days())).await;

    let Content::Report(report) = *report.expect("a report") else {
        panic!("something else");
    };
    let page = "https://github.com/shop/pay/issues/1";
    let pages: Vec<_> = report.facts.stories.iter().map(|x| &x.link).collect();
    assert_eq!(pages, [&Some(page.into())]);
    let unread = report.facts.unread.iter();
    let lines: Vec<_> = unread.filter_map(|x| x.text(Detail::All)).collect();
    let answers = "Answered comments in issues: Not yet.";
    assert!(lines.contains(&answers.into()), "{lines:?}");
    assert!(!lines.join("\n").contains("Jira"), "{lines:?}");
}

/// A draft from before GitHub has said who the user is would belong to nobody after that.
#[tokio::test]
async fn a_note_for_the_ai_stays_in_the_window() {
    for is_connected in [false, true] {
        let profile = Profile::new(ISSUES);
        if !is_connected {
            profile.both.world.fake.disappear();
        }
        let engine = profile.synced().await;
        let account = engine.lock().whose.account.clone();
        assert_eq!(account.is_some(), is_connected);
        let (ai, file) = (FakeAi::new(), |name| Some(profile.dir.path().join(name)));
        let desk = Desk::new(drafts(&profile.dir), file("settings.toml"));
        let desk = desk.with_ai(ai.clone(), file("consents.json").expect("a path"));
        engine.keep_drafts(desk).await;
        let request = write_all(&[NOTE]);
        let AiRequest::Write { notes, .. } = &request else {
            panic!("something else");
        };
        let ids: Vec<_> = notes.iter().map(|note| note.id).collect();

        let answer = engine.new_story(account, StoryRequest::Ai(request)).await;

        let result = ended(answer);
        assert_eq!(
            (&*result.text, result.is_ok),
            (IssueGap::Create.why(), false)
        );
        assert_eq!(result.unsaved, ids);
        assert!(ai.runs().is_empty());
        let on_disk = drafts(&profile.dir).all().expect("drafts");
        assert!(on_disk.drafts.is_empty());
    }
}

#[tokio::test]
async fn an_issue_can_not_be_edited_yet() {
    let profile = Profile::new(ISSUES);
    let engine = profile.synced().await;
    engine
        .keep_drafts(Desk::new(drafts(&profile.dir), None))
        .await;
    let account = engine.lock().whose.account.clone();
    let key = StoryKey("shop/pay#12".into());
    let improve = AiRequest::Improve {
        id: Uuid::new_v4(),
        story: key.clone(),
        note: None,
        agreed: None,
    };
    for request in [StoryRequest::Edit { key }, StoryRequest::Ai(improve)] {
        let answer = engine.story(Uuid::nil(), account.clone(), request).await;
        assert_eq!(answer, StoryAnswer::Failed(IssueGap::Edit.why().into()));
    }
}

/// Notes of agents are about stories of Jira.
#[tokio::test]
async fn an_issue_can_not_be_made_of_a_note_yet() {
    let profile = Profile::new(ISSUES);
    let engine = profile.synced().await;
    engine
        .keep_drafts(Desk::new(drafts(&profile.dir), None))
        .await;
    let account = engine.lock().whose.account.clone();
    let request = StoryRequest::FromNoticed {
        noticed: Vec::new(),
    };
    let answer = engine.new_story(account, request).await;
    let why = IssueGap::Create.why();
    assert_eq!(answer, StoryAnswer::Failed(why.into()));
}

/// Nobody is connected, so only the settings say where the stories are.
#[tokio::test]
async fn without_a_login_github_has_not_said_whose_issues_these_are() {
    let profile = Profile::new(ISSUES);
    profile.both.world.fake.disappear();
    let engine = profile.synced().await;
    engine
        .keep_drafts(Desk::new(drafts(&profile.dir), None))
        .await;
    let request = StoryRequest::SayReady {
        key: StoryKey("shop/pay#1".into()),
        is_ready: true,
        seen: None,
    };

    let answer = engine.new_story(None, request).await;

    let why = "GitHub hasn't said yet whose stories these are. Try again later.";
    assert_eq!(answer, StoryAnswer::Failed(why.into()));
}

/// The demo, but its stories are issues that GitHub has closed or not, whatever column
/// they are in.
struct Issuelike {
    fake: Arc<Fake>,
    is_closed: AtomicBool,
    /// Whether nobody can look after a move.
    is_unsure: AtomicBool,
    /// How long a fetch takes to read the issues, and then to answer.
    pace: Mutex<[Duration; 2]>,
}

impl Issuelike {
    fn is_closed(&self) -> bool {
        self.is_closed.load(Ordering::Relaxed)
    }
}

#[async_trait]
impl Jira for Issuelike {
    async fn fetch(&self, ask: &Ask) -> Result<Fetched, PortError> {
        let [to_read, to_answer] = *self.pace.lock().expect("lock");
        sleep(to_read).await;
        let is_closed = self.is_closed();
        // The fake doesn't know what is closed, so it would leave out such news.
        let ask = Ask {
            whole: true,
            ..ask.clone()
        };
        let mut fetched = self.fake.fetch(&ask).await?;
        for story in fetched.data.iter_mut().flat_map(|data| &mut data.stories) {
            story.on_github = Some(Box::new(IssueParts {
                is_closed,
                ..IssueParts::default()
            }));
        }
        sleep(to_answer).await;
        Ok(fetched)
    }

    async fn details(&self, key: &StoryKey, known: Option<u64>) -> Result<StoryDetails, PortError> {
        self.fake.details(key, known).await
    }

    async fn move_story(&self, change: &StatusMove) -> Result<StoryMoved, PortError> {
        let moved = self.fake.move_story(change).await?;
        Ok(StoryMoved {
            closed: match (self.is_closed(), self.is_unsure.load(Ordering::Relaxed)) {
                (false, _) => IssueClosed::No,
                (true, false) => IssueClosed::Yes,
                (true, true) => IssueClosed::Perhaps,
            },
            ..moved
        })
    }

    async fn rank(&self, change: &RankMove) -> Result<(), PortError> {
        self.fake.rank(change).await
    }

    async fn set_sprint(&self, change: &SprintMove) -> Result<Vec<Refusal>, Unplanned> {
        self.fake.set_sprint(change).await
    }
}

async fn issuelike(is_closed: bool) -> (Setup, Arc<Issuelike>) {
    let t = new_engine();
    let issues = Arc::new(Issuelike {
        fake: t.fake.clone(),
        is_closed: AtomicBool::new(is_closed),
        is_unsure: AtomicBool::default(),
        pace: Mutex::default(),
    });
    let ports = Ports {
        jira: issues.clone(),
        ..t.fake.ports()
    };
    let engine = Engine::with_pause(ports, open_store(&t.dir), true, Duration::ZERO);
    let t = Setup { engine, ..t };
    t.engine.sync().await;
    t.engine.saved().await;
    (t, issues)
}

fn is_shown_closed(t: &Setup, name: &str) -> bool {
    t.story(name).on_github.expect("an issue").is_closed
}

#[tokio::test(start_paused = true)]
async fn an_undo_says_that_the_issue_is_still_closed() {
    let (t, issues) = issuelike(false).await;
    issues.is_closed.store(true, Ordering::Relaxed);
    let moved = t.act(move_to("PAY-142", "Done")).await;
    assert_eq!(moved, done("Moved PAY-142 to Done."), "that is expected");

    let undone = t.undo().await;

    let text = "Undone: moved PAY-142 to In Progress. PAY-142 is still closed on GitHub. \
        Reopen it there if it isn't done.";
    assert_eq!(undone, done(text));
    assert!(is_shown_closed(&t, "PAY-142"));
}

#[tokio::test(start_paused = true)]
async fn a_move_back_to_an_open_column_says_that_the_issue_is_still_closed() {
    let (t, _) = issuelike(true).await;

    let moved = t.act(move_to("PAY-130", "To Do")).await;

    let text = "Moved PAY-130 to To Do. PAY-130 is still closed on GitHub. Reopen it there if it isn't done.";
    assert_eq!(moved, done(text));
}

#[tokio::test(start_paused = true)]
async fn a_move_without_an_answer_still_tells_that_the_issue_is_closed() {
    let (t, _) = issuelike(true).await;
    t.fake.on_change(FakeReply {
        takes: 1,
        ..failing(PortError::NoAnswer("No answer.".into()))
    });

    let moved = t.act(move_to("PAY-130", "To Do")).await;

    let text = "Moved PAY-130 to To Do. PAY-130 is still closed on GitHub. Reopen it there if it isn't done.";
    assert_eq!(moved, done(text));
}

#[tokio::test(start_paused = true)]
async fn a_move_that_opens_the_issue_again_says_nothing_about_it() {
    let (t, issues) = issuelike(true).await;
    issues.is_closed.store(false, Ordering::Relaxed);

    let moved = t.act(move_to("PAY-130", "To Do")).await;

    assert_eq!(moved, done("Moved PAY-130 to To Do."));
    assert!(!is_shown_closed(&t, "PAY-130"));
}

#[tokio::test(start_paused = true)]
async fn an_open_issue_is_moved_and_put_back_as_before() {
    let (t, _) = issuelike(false).await;

    let moved = t.act(move_to("PAY-142", "Done")).await;
    let undone = t.undo().await;

    assert_eq!(moved, done("Moved PAY-142 to Done."));
    assert_eq!(undone, done("Undone: moved PAY-142 to In Progress."));
    assert!(!is_shown_closed(&t, "PAY-142"));
}

#[tokio::test(start_paused = true)]
async fn a_sync_from_before_a_move_does_not_say_what_the_issue_was() {
    let moves = [
        ("PAY-130", "To Do", false),
        ("PAY-155", "In Progress", true),
    ];
    for (name, column, is_closed) in moves {
        let (t, issues) = issuelike(!is_closed).await;
        *issues.pace.lock().expect("lock") = [Duration::ZERO, Duration::from_secs(1)];
        let sync = t.start_sync().await;
        issues.is_closed.store(is_closed, Ordering::Relaxed);
        t.act(move_to(name, column)).await;
        assert!(!sync.is_finished(), "the move came first");
        assert_eq!(is_shown_closed(&t, name), is_closed, "{name} at once");

        sync.await.expect("synced");

        assert_eq!(t.column(name), column);
        assert_eq!(is_shown_closed(&t, name), is_closed, "{name}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_sync_that_saw_the_move_knows_better_whether_the_issue_is_closed() {
    let (t, issues) = issuelike(true).await;
    *issues.pace.lock().expect("lock") = [Duration::from_secs(1), Duration::ZERO];
    let sync = t.start_sync().await;
    t.act(move_to("PAY-130", "To Do")).await;
    assert!(is_shown_closed(&t, "PAY-130"));
    // A colleague opens it again before the sync reads it.
    issues.is_closed.store(false, Ordering::Relaxed);
    assert!(!sync.is_finished(), "the move came first");

    sync.await.expect("synced");

    assert!(!is_shown_closed(&t, "PAY-130"));
}

#[tokio::test(start_paused = true)]
async fn a_move_without_a_look_afterwards_says_only_what_was_before() {
    let (t, issues) = issuelike(true).await;
    issues.is_unsure.store(true, Ordering::Relaxed);

    let moved = t.act(move_to("PAY-130", "To Do")).await;

    let text = "Moved PAY-130 to To Do. PAY-130 was closed on GitHub just before. Look there \
        whether it still is.";
    assert_eq!(moved, done(text));
    assert!(is_shown_closed(&t, "PAY-130"), "until a sync knows better");
}

/// The first message is about the first move, though the board shows the second one already.
#[tokio::test(start_paused = true)]
async fn a_move_to_the_last_column_says_nothing_about_the_move_after_it() {
    let (t, _) = issuelike(true).await;
    t.fake.on_change(after(2));

    let first = t.start(move_to("PAY-142", "Done")).await;
    let second = t.start(move_to("PAY-142", "In Review")).await;

    assert_eq!(t.column("PAY-142"), "In Review");
    let first = first.await.expect("moved");
    assert_eq!(first, done("Moved PAY-142 to Done."));
    let text = "Moved PAY-142 to In Review. PAY-142 is still closed on GitHub. Reopen it there \
        if it isn't done.";
    assert_eq!(second.await.expect("moved"), done(text));
}

/// GitHub opens it after the card has moved, and a sync looks just between the two.
#[tokio::test(start_paused = true)]
async fn an_answer_and_a_sync_that_differ_leave_open_what_is_true() {
    let (t, issues) = issuelike(true).await;
    t.fake.on_change(after(2));
    let moved = t.start(move_to("PAY-130", "To Do")).await;
    t.engine.sync().await;
    issues.is_closed.store(false, Ordering::Relaxed);

    let text = "Moved PAY-130 to To Do. PAY-130 was closed on GitHub just before. Look there \
        whether it still is.";
    assert_eq!(moved.await.expect("moved"), done(text));

    t.engine.sync().await;
    assert!(!is_shown_closed(&t, "PAY-130"));
}

/// As with the workflow "Auto-close issue" and somebody who is quicker than it.
#[tokio::test(start_paused = true)]
async fn an_issue_that_is_closed_after_a_quick_undo_is_shown_by_the_next_sync() {
    let (t, issues) = issuelike(false).await;
    t.act(move_to("PAY-142", "Done")).await;
    let undone = t.undo().await;
    assert_eq!(undone, done("Undone: moved PAY-142 to In Progress."));
    issues.is_closed.store(true, Ordering::Relaxed);
    assert!(!is_shown_closed(&t, "PAY-142"));

    t.engine.sync().await;

    assert_eq!(t.column("PAY-142"), "In Progress");
    assert!(is_shown_closed(&t, "PAY-142"));
}

/// The engine reaches GitHub through the accounts, which have to pass the answer on.
#[tokio::test]
async fn the_accounts_pass_on_that_an_issue_is_closed() {
    let profile = Profile::new(ISSUES);
    that_moves(&profile);
    let (_, jira) = profile.both.accounts();
    jira.prepare().await;
    let fetched = jira.fetch(&Ask::everything()).await.expect("issues");
    let story = fetched.data.expect("data").stories.remove(0);

    let change = StatusMove {
        id: story.id,
        key: story.key,
        expected: story.status.id,
        to: vec![StatusId("closed".into())],
        via: None,
        fields: Vec::new(),
    };
    let moved = jira.move_story(&change).await.expect("moved");

    assert_eq!(moved.closed, IssueClosed::Yes);
}
