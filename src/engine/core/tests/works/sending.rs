//! Sending the pull request of a work to the team.

use super::super::database;
use super::super::fake_hands::Hands;
use super::*;
use crate::domain::fixtures::pr;
use crate::domain::work::Open;
use crate::domain::{
    Cleanliness, Consent, Content, Deed, Errand, Flaw, Made, Pr, Repo, RepoRight, Sha, Subject,
    ToTeam,
};
use crate::engine::works::Book as _;
use crate::ports::{GitHubData, GitHubFetched, PortError, Ports};
use ActionOutcome::{NeedsConfirmation, NeedsTyped};

/// A work whose draft is in the list, and hands that send nothing for real.
async fn office(plan: Plan, clean: impl Fn(&Sha) -> Cleanliness) -> (Office, Arc<Hands>, Pr) {
    let mut office = Office::closed(plan).await;
    let hands = Hands::new(database(&office.t.dir));
    let ports = Ports {
        hands: hands.clone(),
        ..office.t.fake.ports()
    };
    let store = open_store(&office.t.dir);
    office.t.engine = Engine::with_pause(ports, store, true, Duration::ZERO);
    office.t.engine.sync().await;
    office.run();
    office.until("loaded", |now| now.works.is_some()).await;
    office.begin().await;
    let work = office.until_phase(Phase::Clean).await;
    let head = office.world.truth().remote[&work.branch].sha.clone();
    let draft = Pr {
        id: work.pr.clone().expect("a pull request"),
        clean: clean(&head),
        head,
        draft: true,
        ..pr(1)
    };
    show(&office, &draft).await;
    (office, hands, draft)
}

async fn show(office: &Office, pr: &Pr) {
    office.t.fake.tell_github(GitHubFetched {
        data: Some(GitHubData {
            me: None,
            prs: vec![pr.clone()],
            repos: vec![Repo {
                id: REPO.into(),
                default_branch: Some("main".into()),
                right: RepoRight::Write,
                synced_at: None,
                knows_prs: true,
                quick_environments: Vec::new(),
            }],
            runs: Vec::new(),
        }),
        missing: Vec::new(),
        cut: Vec::new(),
        gone: Vec::new(),
        problems: Vec::new(),
    });
    office.t.engine.sync().await;
}

fn errand(pr: &Pr) -> Errand {
    Errand {
        team: Some(ToTeam::default()),
        ..Deed::SetDraft {
            pr: pr.id.clone(),
            head: pr.head.clone(),
            draft: false,
        }
        .into()
    }
}

async fn order(office: &Office, errand: &Errand, consent: Consent) -> ActionOutcome {
    let me = office.t.now().github_me.clone().expect("a login").id;
    let engine = &office.t.engine;
    let deed = engine.do_deed(office.t.me, 1, Some(&me), errand.clone(), &consent);
    deed.await
}

fn unclean(_: &Sha) -> Cleanliness {
    Cleanliness::NotClean {
        flaws: vec![Flaw::CheckFailed("lint".into())],
        gaps: Vec::new(),
    }
}

fn clean(head: &Sha) -> Cleanliness {
    Cleanliness::Clean(head.clone())
}

#[tokio::test(start_paused = true)]
async fn the_work_hears_that_the_team_has_it() {
    let (office, hands, pr) = office(Plan::default(), clean).await;
    let errand = errand(&pr);
    let asked = order(&office, &errand, Consent::None).await;
    assert!(matches!(asked, NeedsConfirmation(_)), "{asked:?}");
    assert_eq!(office.works()[0].phase, Phase::Clean);

    let made = order(&office, &errand, Consent::Yes).await;

    assert!(matches!(made, ActionOutcome::Made { .. }), "{made:?}");
    assert_eq!(hands.deeds().len(), 1);
    let work = office.until_phase(Phase::WithTeam).await;
    assert_eq!(work.hold, None);
}

#[tokio::test(start_paused = true)]
async fn what_is_not_clean_needs_the_word_and_is_no_news_then() {
    let (office, hands, pr) = office(Plan::default(), unclean).await;
    let errand = errand(&pr);
    let asked = order(&office, &errand, Consent::None).await;
    let NeedsTyped { question, word } = asked else {
        panic!("{asked:?}");
    };
    assert!(question.contains("lint"), "{question}");
    assert_eq!(word, "override");
    let again = order(&office, &errand, Consent::Yes).await;
    assert!(matches!(again, NeedsTyped { .. }), "{again:?}");
    assert!(hands.deeds().is_empty());

    let made = order(&office, &errand, Consent::Typed(word)).await;

    assert!(matches!(made, ActionOutcome::Made { .. }), "{made:?}");
    office.until_phase(Phase::WithTeam).await;
    let saved = office.t.engine.book().works().await.expect("read").items;
    let open = &saved[0].work.open;
    assert!(
        matches!(&open[..], [Open::Check { name, .. }] if name == "lint"),
        "{open:?}"
    );
}

/// Then the draft is still a draft, and the work goes on.
#[tokio::test(start_paused = true)]
async fn a_work_hears_nothing_if_github_refuses() {
    let (office, hands, pr) = office(Plan::default(), clean).await;
    let errand = errand(&pr);
    order(&office, &errand, Consent::None).await;
    hands.answer(Err(PortError::NotSent("No.".into())));
    let outcome = order(&office, &errand, Consent::Yes).await;
    assert!(matches!(outcome, ActionOutcome::Failed(_)), "{outcome:?}");
    sleep(MINUTE).await;
    assert_eq!(office.works()[0].phase, Phase::Clean);
}

/// Nobody can be sure that the team has it.
#[tokio::test(start_paused = true)]
async fn a_work_hears_nothing_of_what_is_only_on_its_way() {
    let (office, hands, pr) = office(Plan::default(), clean).await;
    let errand = errand(&pr);
    order(&office, &errand, Consent::None).await;
    hands.answer(Ok(Made::Pending(None)));
    order(&office, &errand, Consent::Yes).await;
    assert_eq!(office.works()[0].phase, Phase::Clean);
}

#[tokio::test(start_paused = true)]
async fn a_look_has_the_notes_also_if_github_does_not_answer() {
    let (office, _, pr) = office(Plan::default(), clean).await;
    // The demo doesn't know this one.
    let look = office
        .t
        .engine
        .look_at(Subject::ToTeam(pr.id.clone()))
        .await;
    let Content::ToTeam(team) = *look.expect("notes") else {
        panic!("something else");
    };
    let why = "The demo doesn't have this.";
    assert_eq!(team.owners.unread.as_deref(), Some(why));
    assert!(team.work.is_some());
}

#[tokio::test(start_paused = true)]
async fn a_look_at_a_pull_request_without_a_work_has_its_owners() {
    let office = Office::open(Plan::default()).await;
    let other = office.t.now().prs[0].id.clone();
    let look = office.t.engine.look_at(Subject::ToTeam(other)).await;
    let Content::ToTeam(team) = *look.expect("notes") else {
        panic!("something else");
    };
    assert_eq!((team.owners.names.len(), team.work), (1, None));
}

/// A question that came after the user had read all of it stays a question.
#[tokio::test(start_paused = true)]
async fn a_change_between_the_question_and_the_yes_is_asked_about_again() {
    let (office, hands, pr) = office(Plan::default(), clean).await;
    let errand = errand(&pr);
    order(&office, &errand, Consent::None).await;
    let work = office.works()[0].id;
    office.tell(work, UserWish::Pause).await;
    office.until_held().await;
    let asked = order(&office, &errand, Consent::Yes).await;
    let NeedsTyped { question, .. } = asked else {
        panic!("{asked:?}");
    };
    assert!(question.contains("You have paused it."), "{question}");
    assert!(hands.deeds().is_empty());
}

/// Nobody has reviewed these, so none has a proof.
#[tokio::test(start_paused = true)]
async fn a_look_names_the_criteria_without_a_proof() {
    let (office, _, pr) = office(Plan::default(), clean).await;
    let now = office.t.now();
    let key = &office.works()[0].story;
    let story = now.stories.iter().find(|story| story.key == *key);
    let criteria = &story.expect("on the board").criteria;
    assert!(!criteria.is_empty());

    let look = office.t.engine.look_at(Subject::ToTeam(pr.id)).await;

    let Content::ToTeam(team) = *look.expect("notes") else {
        panic!("something else");
    };
    let unproven = team.work.expect("a work").unproven;
    let named: Vec<_> = unproven.iter().map(|one| &one.criterion).collect();
    assert_eq!(named, criteria.iter().collect::<Vec<_>>());
}

/// The new login may not even see the repo.
#[tokio::test(start_paused = true)]
async fn another_login_during_the_look_ends_it() {
    let (office, _, pr) = office(Plan::default(), clean).await;
    office.t.fake.look_takes(Duration::from_secs(5));
    let engine = office.t.engine.clone();
    tokio::spawn(async move {
        sleep(Duration::from_secs(1)).await;
        engine.login_changed(Service::Github);
    });
    let look = office.t.engine.look_at(Subject::ToTeam(pr.id)).await;
    assert_eq!(look, Err("The login changed meanwhile.".into()));
}
