//! The finished work folders of a real computer go too, with only GitHub made up.

use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use tokio::time::{sleep, timeout};

use super::{Host, Parts};
use crate::agent::made_up::with_login;
use crate::domain::fixtures::pr;
use crate::domain::{Pr, PrState};
use crate::engine::Engine;
use crate::engine::hosting::folders::REST;
use crate::engine::hosting::folders::tests::finished::merged_in;
use crate::engine::hosting::folders::tests::{BRANCH, Site};
use crate::engine::hub::Hub;
use crate::engine::works::Clock;
use crate::ports::GitHubData;
use crate::secrets::Hidden;
use crate::store::Store;

/// A month later.
struct Later;

impl Clock for Later {
    fn now(&self) -> Timestamp {
        Timestamp::now() + REST + REST + REST + REST
    }
}

#[tokio::test]
async fn a_finished_work_folder_goes_to_the_trash_without_a_question() {
    let site = Site::new().await;
    let head = merged_in(&site).await;
    let store = Store::open(&site.world.path("data.db")).expect("store");
    let engine = Engine::new(crate::demo::ports(Timestamp::now()), store, true);
    let mut merged = Pr {
        branch: BRANCH.into(),
        state: PrState::Merged(Timestamp::now()),
        head,
        ..pr(1)
    };
    merged.id.repo = "shop/pay".into();
    engine.change(|state| {
        state.github = Hub::of_saved(GitHubData {
            me: None,
            repos: Vec::new(),
            prs: vec![merged],
            runs: Vec::new(),
        });
    });
    let data = site.world.path("works");
    let runner = Arc::new(with_login(&data, Vec::new()));
    let settings = site.read_settings();
    let parts = Parts {
        folders: site.folders_for(runner.clone(), settings.clone()),
        runner,
        settings,
        hidden: Hidden::default(),
        clock: Arc::new(Later),
    };
    engine.set_host(Host::put_together(&engine, &data, parts));

    let has_gone = async {
        while site.trashed() == 0 {
            sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::select! {
        () = engine.run_works() => panic!("it runs until the engine ends"),
        gone = timeout(Duration::from_secs(60), has_gone) => gone.expect("it should go"),
    }
}
