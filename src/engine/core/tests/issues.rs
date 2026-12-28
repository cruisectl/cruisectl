//! A board of issues, which comes with the login of GitHub.

use async_trait::async_trait;

use super::*;
use crate::domain::{BoardId, StoryDetails};
use crate::engine::github_account::issues::tests::{Both, ISSUES, JIRA, of};
use crate::engine::github_account::tests::TOKEN;
use crate::ports::{
    AccountNow, Ask, Fetched, Jira, Ports, RankMove, Refusal, SprintMove, Unplanned,
};
use crate::secrets::SecretStore;
use crate::store::mark_github;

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
    profile.both.world.write(ISSUES, &[]);

    engine.try_login_again();
    engine.sync().await;

    assert_eq!(keys(&engine), ["shop/pay#1"]);
    assert_eq!(account_of(&engine), of("alex"));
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

    async fn move_story(&self, _: &StatusMove) -> Result<Status, PortError> {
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
