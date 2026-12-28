use super::*;
use crate::domain::fixtures::*;
use crate::domain::{Cleanliness, MergeState, Repo, RepoRight, Sha, Story};

mod agent_tests;
mod check_tests;
mod pr_tests;
mod text_tests;

fn repo() -> Repo {
    Repo {
        id: "shop/pay".into(),
        default_branch: Some("main".into()),
        right: RepoRight::Write,
        synced_at: Some(at(1)),
        knows_prs: true,
        has_older_runs: false,
        quick_environments: Vec::new(),
    }
}

/// Alex's story in progress, with all of GitHub read.
fn known() -> Snapshot {
    Snapshot {
        stories: vec![started("PAY-1")],
        repos: vec![repo()],
        ..snapshot()
    }
}

/// A pull request of the story that is fine in every way.
fn fine() -> Pr {
    Pr {
        story: Some(key("PAY-1")),
        clean: Cleanliness::Clean(Sha("c01".into())),
        merge: MergeState::Ready,
        remarks: Some(Vec::new()),
        open_threads: Some(0),
        ..pr(1)
    }
}

fn with_pr(pr: Pr) -> Snapshot {
    Snapshot {
        prs: vec![pr],
        ..known()
    }
}

fn blocked(by: Vec<MergeBlock>) -> MergeState {
    let gaps = Vec::new();
    MergeState::Blocked { by, gaps }
}

fn why(s: &Snapshot) -> WhyStuck {
    WhyStuck::of_story(&key("PAY-1"), s)
}

fn of_pr(pr: Pr) -> WhyStuck {
    WhyStuck::of_pr(&pr_id(1), &with_pr(pr))
}

fn texts(why: &WhyStuck) -> Vec<String> {
    why.reasons.iter().map(|x| x.why.short()).collect()
}

/// The only reason.
fn only(why: &WhyStuck) -> &StuckReason {
    assert_eq!(why.reasons.len(), 1, "{why:?}");
    &why.reasons[0]
}

#[test]
fn a_story_that_nothing_holds_up_says_so() {
    assert!(why(&known()).is_free());
    assert!(why(&with_pr(fine())).is_free());
    assert!(of_pr(fine()).is_free());
}

#[test]
fn what_was_not_read_is_never_fine() {
    let unread = |s: &Snapshot| {
        let why = why(s);
        assert!(!why.is_free(), "{why:?}");
        assert_eq!(why.reasons, []);
        why.unread
    };
    let mut s = known();
    s.repos[0].knows_prs = false;
    assert_eq!(unread(&s), [StuckUnread::PrsOfStory]);
    s.repos.clear();
    assert_eq!(unread(&s), [StuckUnread::PrsOfStory]);
    // The login works, and there is no repo.
    s.github_me = Some(alex());
    assert!(why(&s).is_free());

    let s = Snapshot {
        stories: Vec::new(),
        ..known()
    };
    assert_eq!(unread(&s), [StuckUnread::Story]);
    let s = Snapshot {
        works: None,
        demo: false,
        ..known()
    };
    assert_eq!(unread(&s), [StuckUnread::Works]);
    assert!(why(&Snapshot { demo: true, ..s }).is_free());
    let s = Snapshot {
        is_cut: true,
        ..known()
    };
    assert_eq!(unread(&s), [StuckUnread::Cut]);
    let pause = crate::domain::samples::pause(None);
    let s = Snapshot {
        pauses: vec![pause.clone()],
        ..known()
    };
    assert_eq!(unread(&s), [StuckUnread::Paused(pause)]);
    // Without a pause, only this tells that a service can't be reached.
    let problems = vec!["You are offline.".into()];
    let s = Snapshot {
        problems,
        ..known()
    };
    assert_eq!(unread(&s), [StuckUnread::Trouble]);

    let gone = WhyStuck::of_pr(&pr_id(9), &known());
    assert_eq!(gone.unread, [StuckUnread::Pr(pr_id(9))]);
}

#[test]
fn a_right_that_is_missing_in_jira_counts_for_my_open_stories_only() {
    let with = |story: Story, right| {
        let s = Snapshot {
            stories: vec![story],
            denied: vec![crate::domain::Denied {
                project: "PAY".into(),
                right,
            }],
            ..known()
        };
        texts(&why(&s))
    };
    let mine = || started("PAY-1");
    assert_eq!(
        with(mine(), Right::Move),
        ["you may not move stories of PAY"]
    );
    assert!(with(mine(), Right::Rank).is_empty());
    let theirs = Story {
        assignee: Some(lena()),
        ..mine()
    };
    assert!(with(theirs, Right::Move).is_empty());
    let done = Story {
        status: crate::domain::samples::status("Done"),
        ..mine()
    };
    assert!(with(done, Right::Move).is_empty());
}

#[test]
fn a_closed_pull_request_counts_until_there_is_another_one() {
    let closed = |number, second| Pr {
        id: pr_id(number),
        state: PrState::Closed(at(second)),
        ..fine()
    };
    let with = |prs: Vec<Pr>| why(&Snapshot { prs, ..known() });

    let both = with(vec![closed(1, 5), closed(2, 9)]);
    let reason = only(&both);
    assert_eq!(reason.why, StuckBy::ClosedUnmerged);
    assert_eq!((reason.since, &reason.pr), (Some(at(9)), &Some(pr_id(2))));
    assert_eq!(reason.turn, StuckTurn::You);

    let open_again = || Pr {
        id: pr_id(3),
        ..fine()
    };
    let open = open_again();
    let merged = Pr {
        state: PrState::Merged(at(1)),
        ..open.clone()
    };
    assert!(with(vec![closed(1, 5), open]).is_free());
    assert!(with(vec![closed(1, 5), merged]).is_free());
    // Whoever asks about this one gets the answer all the same.
    let s = Snapshot {
        prs: vec![closed(1, 5), open_again()],
        ..known()
    };
    assert_eq!(
        texts(&WhyStuck::of_pr(&pr_id(1), &s)),
        ["closed without a merge"]
    );
    let mut s = with_pr(closed(1, 5));
    s.stories[0].status = crate::domain::samples::status("Done");
    assert!(why(&s).is_free());
}

#[test]
fn a_merged_pull_request_is_held_up_by_nothing() {
    let merged = Pr {
        state: PrState::Merged(at(9)),
        draft: true,
        remarks: None,
        ..fine()
    };
    assert!(of_pr(merged).is_free());
}

#[test]
fn a_pull_request_that_only_an_agent_knows_belongs_to_the_story() {
    let unlinked = Pr {
        story: None,
        draft: true,
        ..fine()
    };
    let mut s = with_pr(unlinked);
    assert!(why(&s).is_free());
    s.works = Some(vec![WorkView {
        pr: Some(pr_id(1)),
        ..work("PAY-1", crate::domain::work::Phase::WithTeam, 5)
    }]);
    assert_eq!(texts(&why(&s)), ["still a draft"]);
}

#[test]
fn an_unclear_story_is_only_free_once_it_has_begun() {
    let doubt = |readiness, status: fn(&str) -> Story, prs: Vec<Pr>| {
        let why = why(&Snapshot {
            stories: vec![Story {
                readiness,
                ..status("PAY-1")
            }],
            prs,
            ..known()
        });
        assert_eq!(why.is_free(), why.doubt.is_none());
        why.doubt
    };
    let unclear = || Readiness::Unclear("Who pays?".into());
    assert_eq!(doubt(unclear(), story, vec![]), Some(StuckDoubt::Unclear));
    let too_big = Readiness::TooBig("Split it.".into());
    assert_eq!(doubt(too_big, story, vec![]), Some(StuckDoubt::TooBig));
    assert_eq!(doubt(unclear(), started, vec![]), None);
    assert_eq!(doubt(unclear(), story, vec![fine()]), None);
    for fine in [Readiness::Ready, Readiness::Unknown] {
        assert_eq!(doubt(fine, story, vec![]), None);
    }
}

#[test]
fn a_reason_is_about_the_same_whatever_its_state() {
    let of = |why, number| StuckReason {
        why,
        turn: StuckTurn::You,
        since: None,
        pr: Some(pr_id(number)),
        opens: StuckPlace::Checks,
    };
    let check = |name: &str, state| StuckBy::Check {
        name: name.into(),
        workflow: None,
        state,
        need: Need::Required,
        waits_for: Vec::new(),
    };
    let comments = |by: &str, count| StuckBy::Comments {
        by: by.into(),
        count,
    };
    let threads = |count| StuckBy::Merge(MergeBlock::OpenThreads(count));
    let agent = |stands| StuckBy::Agent {
        name: Some("claude".into()),
        stands,
    };
    let same = [
        (check("a", None), check("a", Some(RunState::Failed))),
        (comments("Lena", 1), comments("Lena", 2)),
        (threads(1), threads(2)),
        (StuckBy::UnreadThreads(1), threads(1)),
        (StuckBy::AiComments(1), StuckBy::AiComments(2)),
        (StuckBy::Weakened(1), StuckBy::Weakened(2)),
        (agent(StuckAgent::Failed), agent(StuckAgent::Finished)),
    ];
    for (one, other) in same {
        assert_eq!(of(one.clone(), 1).topic(), of(other, 1).topic());
        assert_ne!(of(one.clone(), 1).topic(), of(one, 2).topic());
    }
    let others = [
        check("a", None),
        check("b", None),
        comments("Lena", 1),
        comments("Jonas", 1),
        StuckBy::ReviewOf("Lena".into()),
        StuckBy::ReviewOf("Jonas".into()),
        StuckBy::ChangesWanted("Lena".into()),
        StuckBy::AiComments(1),
        StuckBy::Merge(MergeBlock::Conflict),
        StuckBy::Merge(MergeBlock::Draft),
        threads(1),
        agent(StuckAgent::Failed),
    ];
    let topics: std::collections::BTreeSet<_> = others.map(|why| of(why, 1).topic()).into();
    assert_eq!(topics.len(), 12, "{topics:?}");
}
