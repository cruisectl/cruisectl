//! Pull requests of agents, whose changes of the checks were judged here.

use super::*;
use crate::domain::weakened::WeakId;
use crate::domain::{Gap, JudgedChecks, Sha};

fn changed() -> Cleanliness {
    Cleanliness::Unknown(vec![Gap::ChecksChanged(".github/workflows/ci.yml".into())])
}

fn clean() -> Cleanliness {
    Cleanliness::Clean(pr(1).head)
}

/// The works know this about the first pull request.
fn known(head: &Sha, open: &[&str]) -> HashMap<PrId, JudgedChecks> {
    let judged = JudgedChecks {
        head: head.clone(),
        open: open.iter().map(|id| WeakId((*id).into())).collect(),
    };
    HashMap::from([(pr_id(1), judged)])
}

fn hub(base: &str) -> Hub {
    let listed = Pr {
        clean: changed(),
        base: base.into(),
        ..pr(1)
    };
    Hub::of_saved(GitHubData {
        prs: vec![listed.remembering(None)],
        ..data(&[&repo_id()], 1)
    })
}

fn shown(hub: &Hub) -> Cleanliness {
    hub.shown_prs().remove(0).clean
}

#[test]
fn a_pull_request_shows_what_its_work_has_judged() {
    let mut hub = hub("main");
    assert_eq!(shown(&hub), changed());

    assert!(hub.set_judged(known(&pr(1).head, &[])));
    assert!(!hub.set_judged(known(&pr(1).head, &[])), "nothing is new");
    assert_eq!(shown(&hub), clean());
    let plan = plan_with(Vec::new(), changed());
    assert_eq!(shown_plan(&hub, plan), clean());

    assert!(hub.set_judged(known(&pr(1).head, &["w"])));
    let flaws = vec![Flaw::Weakened(WeakId("w".into()))];
    let gaps = Vec::new();
    assert_eq!(shown(&hub), Cleanliness::NotClean { flaws, gaps });

    // The user has forgotten the work.
    assert!(hub.set_judged(HashMap::new()));
    assert_eq!(shown(&hub), changed());
}

#[test]
fn another_pull_request_has_its_own_judgment() {
    let mut hub = hub("main");
    let mut judged = known(&pr(1).head, &[]);
    let of_first = judged.remove(&pr_id(1)).expect("a judgment");
    hub.set_judged(HashMap::from([(pr_id(2), of_first)]));

    assert_eq!(shown(&hub), changed());
}

/// What was read for the merge can be newer than the list.
#[test]
fn a_newer_commit_is_not_judged_yet() {
    let mut hub = hub("main");
    hub.set_judged(known(&pr(1).head, &[]));

    let plan = MergePlan {
        head: Sha("newer".into()),
        ..plan_with(Vec::new(), changed())
    };
    assert_eq!(shown_plan(&hub, plan), changed());

    hub.set_judged(known(&Sha("older".into()), &[]));
    assert_eq!(shown(&hub), changed());
}

/// The work has compared its commit with the main branch only.
#[test]
fn for_another_target_the_changes_stay_a_doubt() {
    let mut to_release = hub("release");
    to_release.set_judged(known(&pr(1).head, &[]));
    assert_eq!(shown(&to_release), changed());

    let mut hub = hub("main");
    hub.set_judged(known(&pr(1).head, &[]));
    let plan = MergePlan {
        base: "release".into(),
        ..plan_with(Vec::new(), changed())
    };
    assert_eq!(shown_plan(&hub, plan), changed());

    // In another repo, that is the main one.
    let other = Repo {
        default_branch: Some("release".into()),
        ..repo("acme/other")
    };
    to_release.data.repos.insert(0, other);
    assert_eq!(shown(&to_release), changed());

    // Nobody knows which branch is the main one.
    hub.data.repos[0].default_branch = None;
    assert_eq!(shown(&hub), changed());
    hub.data.repos.clear();
    assert_eq!(shown(&hub), changed());
}
