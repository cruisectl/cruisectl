//! A board of issues, which comes with the login of GitHub.

use super::*;
use crate::engine::github_account::issues::tests::{Both, ISSUES, JIRA, of};
use crate::ports::{AccountNow, Ports};
use crate::secrets::SecretStore;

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
    for settings in [&*other_project, &*other_user, JIRA] {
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

#[tokio::test]
async fn the_login_of_the_other_service_changes_nothing_on_the_board() {
    let profile = Profile::new(ISSUES);
    let engine = profile.synced().await;
    engine.logged_out(Service::Jira);
    assert_eq!(keys(&engine), ["shop/pay#1"]);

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
