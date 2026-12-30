//! What the demo makes up about agents that build stories by themselves.

use super::*;
use crate::domain::folder_changes::FolderOwner;
use crate::domain::half_merge::{MergeAt, MergeEnd};
use crate::domain::proof::ProofPage;
use crate::domain::work::{Phase, WorkView};
use crate::domain::{Consent, Content, Deed, Errand, Pr, PrId, Subject};

struct Demo {
    engine: Engine,
    dir: TempDir,
}

impl Demo {
    async fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let ports = crate::demo::ports(jiff::Timestamp::now());
        let engine = Engine::with_pause(ports, open_store(&dir), true, Duration::ZERO);
        engine.sync().await;
        engine.start_demo(dir.path()).await;
        Self { engine, dir }
    }

    fn work(&self, is_it: impl Fn(&WorkView) -> bool) -> WorkView {
        let now = self.engine.updates().borrow().clone();
        let mut works = now.works.iter().flatten();
        works.find(|work| is_it(work)).expect("a work").clone()
    }

    /// The one that is ready for the team.
    fn ready(&self) -> (WorkView, PrId) {
        let work = self.work(|work| work.phase == Phase::Clean);
        let pr = work.pr.clone().expect("a pull request");
        (work, pr)
    }

    async fn look(&self, at: Subject) -> Content {
        let content = self.engine.look_at(at.clone()).await;
        *content.unwrap_or_else(|why| panic!("{at:?}: {why}"))
    }

    async fn until(&self, phase: Phase) {
        let is_there = |now: &Snapshot| now.works.iter().flatten().any(|x| x.phase == phase);
        let mut now = self.engine.subscribe();
        let limit = Duration::from_secs(60);
        let found = tokio::time::timeout(limit, now.wait_for(|now| is_there(now))).await;
        assert!(found.is_ok(), "never {phase:?}");
    }

    /// Needs no more than a yes.
    async fn make(&self, request: u64, deed: impl Fn(&Pr) -> Deed) {
        let now = self.engine.updates().borrow().clone();
        let me = now.github_me.clone().expect("a login").id;
        let id = self.work(|work| work.pr.is_some()).pr;
        let mut prs = now.prs.iter();
        let pr = prs.find(|pr| Some(&pr.id) == id.as_ref()).expect("a PR");
        let mut errand: Errand = deed(pr).into();
        if matches!(errand.deed, Deed::SetDraft { draft: false, .. }) {
            let Content::ToTeam(team) = self.look(Subject::ToTeam(pr.id.clone())).await else {
                panic!("other content");
            };
            errand.team = Some(*team);
        }
        let order = async |consent: &Consent| {
            let engine = &self.engine;
            let window = Uuid::from_u128(1);
            let doing = engine.do_deed(window, request, Some(&me), errand.clone(), consent);
            doing.await
        };
        let asked = order(&Consent::None).await;
        assert!(matches!(asked, NeedsConfirmation(_)), "{asked:?}");
        let made = order(&Consent::Yes).await;
        assert!(matches!(made, ActionOutcome::Made { .. }), "{made:?}");
    }
}

#[tokio::test]
async fn the_demo_shows_the_pages_of_its_works() {
    let demo = Demo::new().await;
    let (work, pr) = demo.ready();
    let Content::Proofs(page) = demo.look(Subject::Proofs(work.id)).await else {
        panic!("other content");
    };
    let criteria = page.criteria.expect("criteria");
    let proven = criteria.iter().find(|proof| proof.opens.is_some());
    let criterion = proven.expect("a proof").criterion.clone();
    let proof = demo.look(Subject::Proof(work.id, criterion)).await;
    assert!(matches!(proof, Content::Proof(_)), "{proof:?}");
    let page = demo.look(Subject::Work(work.id)).await;
    assert!(matches!(page, Content::Work(_)), "{page:?}");

    // The question before the pull request goes to the team names what has no proof.
    let Content::ToTeam(team) = demo.look(Subject::ToTeam(pr)).await else {
        panic!("other content");
    };
    let about = team.work.expect("what agents did");
    let open = |state: &crate::domain::proof::ProofState| !state.holds();
    assert!(about.unproven.iter().any(|x| open(&x.state)));

    let Content::PutAside(list) = demo.look(Subject::PutAside).await else {
        panic!("other content");
    };
    let only = Subject::OnlyAside(list.entries[0].id.clone());
    let only = demo.look(only).await;
    assert!(matches!(only, Content::OnlyAside(_)), "{only:?}");

    let dropped = demo.work(|work| work.phase == Phase::Dropped).id;
    for of in [FolderOwner::Work(dropped), session_with_changes(&demo)] {
        let changes = demo.look(Subject::FolderChanges(of)).await;
        assert!(matches!(changes, Content::FolderChanges(Some(_))), "{of:?}");
    }
}

/// Its agent has no pull request yet.
fn session_with_changes(demo: &Demo) -> FolderOwner {
    let now = demo.engine.updates().borrow().clone();
    let has_pr = |story| now.prs.iter().any(|pr| pr.story.as_ref() == Some(story));
    let mut sessions = now.sessions.iter();
    let session = sessions.find(|session| !has_pr(&session.story));
    FolderOwner::Session(session.expect("a session").id)
}

/// Such as one that has no folders for a moment.
#[tokio::test]
async fn only_a_demo_makes_up_what_is_on_this_computer() {
    let demo = Demo::new().await;
    let (work, _) = demo.ready();
    let Content::PutAside(list) = demo.look(Subject::PutAside).await else {
        panic!("other content");
    };
    let at = MergeAt {
        repo: work.repo.clone(),
        branch: work.branch,
    };
    let page = demo.look(Subject::Proofs(work.id)).await;
    let Content::Proofs(ProofPage {
        criteria: Some(criteria),
        ..
    }) = page
    else {
        panic!("other content");
    };
    let dir = tempfile::tempdir().expect("temp dir");
    let ports = crate::demo::ports(jiff::Timestamp::now());
    let real = Engine::with_pause(ports, open_store(&dir), false, Duration::ZERO);
    real.sync().await;
    for at in [
        Subject::Work(work.id),
        Subject::Proofs(work.id),
        Subject::Proof(work.id, criteria[0].criterion.clone()),
        Subject::PutAside,
        Subject::OnlyAside(list.entries[0].id.clone()),
        Subject::HalfMerge(at),
        Subject::FolderChanges(FolderOwner::Work(work.id)),
        Subject::Repo(work.repo),
        Subject::Repos,
    ] {
        let answer = real.look_at(at.clone()).await;
        assert!(answer.is_err(), "{at:?}: {answer:?}");
    }
    assert!(real.stand_still(work.id).await.is_err());
}

#[tokio::test]
async fn nobody_can_change_what_the_demo_has_made_up() {
    let demo = Demo::new().await;
    let Content::PutAside(list) = demo.look(Subject::PutAside).await else {
        panic!("other content");
    };
    let saved = "In the demo, saved work is only made up, so nothing was changed.";
    let id = &list.entries[0].id;
    assert_eq!(demo.engine.put_back(id).await, Err(saved.into()));
    let deleted = demo.engine.delete_aside(id, None).await;
    assert_eq!(deleted, Err(saved.into()));

    let work = demo.work(|work| work.phase == Phase::Dropped);
    let at = MergeAt {
        repo: work.repo,
        branch: work.branch,
    };
    let folder = demo.look(Subject::HalfMerge(at.clone())).await;
    assert!(matches!(folder, Content::HalfMerge(Some(_))), "{folder:?}");
    let ended = demo.engine.end_merge(&at, &MergeEnd::Undo).await;
    let merge = "In the demo, this merge is only made up, so nothing was changed.";
    assert_eq!(ended, Err(merge.into()));
}

#[tokio::test]
async fn the_work_of_the_demo_follows_its_pull_request() {
    let demo = Demo::new().await;
    let draft = |draft: bool| {
        move |pr: &Pr| Deed::SetDraft {
            pr: pr.id.clone(),
            head: pr.head.clone(),
            draft,
        }
    };
    demo.make(1, draft(false)).await;
    demo.until(Phase::WithTeam).await;
    let work = demo.work(|work| work.phase == Phase::WithTeam);
    let now = demo.engine.updates().borrow().clone();
    let its = now.prs.iter().find(|pr| Some(&pr.id) == work.pr.as_ref());
    assert_eq!(Some(work.since), its.map(|pr| pr.updated));
    // The pull request of the other one is closed.
    demo.work(|work| work.phase == Phase::Dropped && work.pr.is_some());
    demo.make(2, draft(true)).await;
    demo.until(Phase::Clean).await;
    demo.make(3, draft(false)).await;
    demo.until(Phase::WithTeam).await;
    drop(demo.dir);
}
