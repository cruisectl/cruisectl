//! What a pull request in the list shows of the work that made it.

use std::collections::HashMap;

use super::*;
use crate::domain::fixtures::pr;
use crate::domain::{Cleanliness, Gap, Pr, Repo, RepoRight, Sha};
use crate::ports::{GitHubData, GitHubFetched};

/// The user has nothing to judge any more, neither there nor before the merge.
#[tokio::test(start_paused = true)]
async fn a_change_of_the_checks_that_the_work_has_judged_is_no_doubt_in_the_list() {
    let office = Office::open(Plan::default()).await;
    office.begin().await;
    let work = office.until_phase(Phase::Clean).await;
    let head = office.world.truth().remote[&work.branch].sha.clone();
    let changed = Cleanliness::Unknown(vec![Gap::ChecksChanged(".github/ci.yml".into())]);
    let list = |head: &Sha| GitHubFetched {
        data: Some(GitHubData {
            me: None,
            prs: vec![Pr {
                id: work.pr.clone().expect("a pull request"),
                head: head.clone(),
                clean: changed.clone(),
                ..pr(1)
            }],
            repos: vec![Repo {
                id: REPO.into(),
                default_branch: Some("main".into()),
                right: RepoRight::Write,
                synced_at: None,
                knows_prs: true,
                has_older_runs: false,
                quick_environments: Vec::new(),
            }],
            runs: Vec::new(),
        }),
        missing: Vec::new(),
        cut: Vec::new(),
        gone: Vec::new(),
        problems: Vec::new(),
    };

    office.t.fake.tell_github(list(&head));
    office.t.engine.sync().await;
    let clean = Cleanliness::Clean(head);
    assert_eq!(office.t.now().prs[0].clean, clean);

    // The works tell it again, and it is shown although they look the same.
    {
        let mut state = office.t.engine.lock();
        state.github.set_judged(HashMap::new());
        office.t.engine.publish(&mut state);
    }
    assert_eq!(office.t.now().prs[0].clean, changed);
    office.until("shown", |now| now.prs[0].clean == clean).await;

    // Somebody else has pushed since.
    office.t.fake.tell_github(list(&Sha("newer".into())));
    office.t.engine.sync().await;
    assert_eq!(office.t.now().prs[0].clean, changed);
}
