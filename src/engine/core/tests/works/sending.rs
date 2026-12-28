//! Sending the pull request of a work to the team.

use super::super::database;
use super::super::fake_hands::Hands;
use super::*;
use crate::domain::fixtures::pr;
use crate::domain::work::{Need, Open, Step};
use crate::domain::{
    AboutWork, Cleanliness, Consent, Content, Deed, Errand, Flaw, HowBig, Made, Most, Pr, Repo,
    RepoRight, Sha, Subject, ToTeam,
};
use crate::engine::works::Book as _;
use crate::ports::{Found, GitHubData, GitHubFetched, PortError, Ports};
use ActionOutcome::{NeedsConfirmation, NeedsTyped};

/// A work whose draft is in the list, and hands that send nothing for real.
async fn office(plan: Plan, clean: impl Fn(&Sha) -> Cleanliness) -> (Office, Arc<Hands>, Pr) {
    let is_clean = |work: &WorkView| work.phase == Phase::Clean;
    Box::pin(office_when(plan, clean, is_clean)).await
}

/// The same with a work that has come this far.
async fn office_when(
    plan: Plan,
    clean: impl Fn(&Sha) -> Cleanliness,
    is_there: impl Fn(&WorkView) -> bool,
) -> (Office, Arc<Hands>, Pr) {
    let mut office = Box::pin(Office::closed(plan)).await;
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
    Box::pin(office.begin()).await;
    let work = office.until_work("there", is_there).await;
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
                has_older_runs: false,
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
    let team = ToTeam {
        work: Some(AboutWork::default()),
        ..ToTeam::default()
    };
    Errand {
        team: Some(team),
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
    assert_eq!(team.size, HowBig::Unread);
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

#[tokio::test(start_paused = true)]
async fn a_look_says_from_which_size_on_a_change_is_too_big() {
    let office = Office::open(Plan::default()).await;
    let pr = office.t.now().prs[0].id.clone();
    let set = |most| *office.t.fake.most_lines.lock().expect("lock") = most;
    let look = async || {
        let look = office.t.engine.look_at(Subject::ToTeam(pr.clone())).await;
        let Content::ToTeam(team) = *look.expect("notes") else {
            panic!("something else");
        };
        team.size
    };
    let broken = || Err(PortError::Refused("The settings are broken.".into()));
    for (says, most) in [
        (Ok(Some(1)), Most::Set(1)),
        (Ok(None), Most::Usual),
        (broken(), Most::Unread),
    ] {
        set(says);
        let HowBig::Known { size, most: read } = look().await else {
            panic!("no size");
        };
        assert_eq!(read, most);
        assert!(size.lines > 1, "{size:?}");
    }
    set(Ok(Some(0)));
    assert_eq!(look().await, HowBig::Unasked);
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
    let criteria = ["Visa works", "An empty number is refused"].map(String::from);
    let plan = Plan {
        criteria: criteria.to_vec(),
        ..Plan::default()
    };
    let (office, _, pr) = office(plan, clean).await;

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

/// The agent has repaired something, and somebody looks for weakened checks before the push.
fn before_a_push(work: &WorkView) -> bool {
    work.phase == Phase::Doing(Step::Inspect) && work.round == 1
}

fn to_fix() -> Plan {
    Plan {
        needs_fix: true,
        ..Plan::default()
    }
}

/// Says yes until it goes out. The work goes on meanwhile, so that can be more than once.
async fn overrides(office: &Office, hands: &Hands, errand: &Errand) -> ActionOutcome {
    let mut asked = order(office, errand, Consent::None).await;
    for _ in 0..20 {
        asked = match asked {
            NeedsTyped { word, .. } => order(office, errand, Consent::Typed(word)).await,
            outcome => panic!("{outcome:?}"),
        };
        if !hands.deeds().is_empty() {
            return asked;
        }
    }
    panic!("it asks again and again: {asked:?}");
}

fn on_github(office: &Office, work: &WorkView) -> Sha {
    office.world.truth().remote[&work.branch].sha.clone()
}

/// Others would see a commit that no check, no review and no user has seen.
#[tokio::test(start_paused = true)]
async fn nothing_is_pushed_between_the_yes_and_the_answer() {
    let (office, hands, pr) = office_when(to_fix(), unclean, before_a_push).await;
    hands.take_seconds(30);
    let made = overrides(&office, &hands, &errand(&pr)).await;
    assert!(matches!(made, ActionOutcome::Made { .. }), "{made:?}");
    let work = office.until_phase(Phase::WithTeam).await;
    sleep(MINUTE).await;
    assert_eq!(on_github(&office, &work), pr.head);
    assert_eq!(hands.deeds().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_work_goes_on_where_it_was_if_github_refuses() {
    let (office, hands, pr) = office_when(to_fix(), unclean, before_a_push).await;
    hands.answer(Err(PortError::NotSent("No.".into())));
    let refused = overrides(&office, &hands, &errand(&pr)).await;
    assert!(matches!(refused, ActionOutcome::Failed(_)), "{refused:?}");
    let work = office.until_phase(Phase::Clean).await;
    assert_ne!(on_github(&office, &work), pr.head, "the fix is there");
}

/// The team may have it, so the user has to look first.
#[tokio::test(start_paused = true)]
async fn without_an_answer_the_next_push_is_a_question() {
    let (office, hands, pr) = office_when(to_fix(), unclean, before_a_push).await;
    hands.answer(Err(PortError::NoAnswer("Gone.".into())));
    let outcome = overrides(&office, &hands, &errand(&pr)).await;
    assert!(
        !matches!(outcome, ActionOutcome::Made { .. }),
        "{outcome:?}"
    );
    let held = office.until_held().await;
    assert!(
        matches!(held.hold, Some(Hold::Needs(Need::NotFinished { .. }))),
        "{held:?}"
    );
    assert_eq!(on_github(&office, &held), pr.head);
}

/// Nobody can stop it, and what it brings isn't in the question.
#[tokio::test(start_paused = true)]
async fn a_push_that_runs_comes_first() {
    let plan = Plan {
        push_takes: Some(MINUTE),
        ..to_fix()
    };
    let is_pushing = |work: &WorkView| work.step == Some(Step::Push) && work.round == 1;
    let (office, hands, pr) = office_when(plan, unclean, is_pushing).await;
    sleep(Duration::from_secs(5)).await;
    let errand = errand(&pr);
    let NeedsTyped { question, word } = order(&office, &errand, Consent::None).await else {
        panic!("no question");
    };
    let says = "cruisectl is pushing to it right now.";
    assert!(question.contains(says), "{question}");
    let refused = order(&office, &errand, Consent::Typed(word)).await;
    let ActionOutcome::Failed(why) = refused else {
        panic!("{refused:?}");
    };
    assert!(why.contains(says), "{why}");
    assert!(hands.deeds().is_empty());
    let again = order(&office, &errand, Consent::None).await;
    assert!(matches!(again, NeedsTyped { .. }), "{again:?}");
    let work = office.until_phase(Phase::Clean).await;
    assert_ne!(on_github(&office, &work), pr.head, "it wasn't stopped");
}

/// Nothing runs then, and nothing will by itself, so the user mustn't wait for it.
#[tokio::test(start_paused = true)]
async fn a_push_that_a_pause_has_stopped_is_not_called_running() {
    let plan = Plan {
        push_takes: Some(MINUTE),
        ..to_fix()
    };
    let is_pushing = |work: &WorkView| work.step == Some(Step::Push) && work.round == 1;
    let (office, hands, pr) = office_when(plan, unclean, is_pushing).await;
    sleep(Duration::from_secs(5)).await;
    let id = office.works()[0].id;
    office.tell(id, UserWish::Pause).await;
    let errand = errand(&pr);
    let NeedsTyped { question, word } = order(&office, &errand, Consent::None).await else {
        panic!("no question");
    };
    let refused = order(&office, &errand, Consent::Typed(word)).await;
    let ActionOutcome::Failed(why) = refused else {
        panic!("{refused:?}");
    };
    for text in [question, why] {
        assert!(text.contains("Let the work go on first."), "{text}");
        assert!(!text.contains("right now"), "{text}");
    }
    assert!(hands.deeds().is_empty());
}

/// The next engine doesn't know whether the team has it, and asks before it pushes.
#[tokio::test(start_paused = true)]
async fn an_end_of_the_engine_before_the_answer_does_not_stop_the_work_for_ever() {
    let (mut office, hands, pr) = office_when(to_fix(), unclean, before_a_push).await;
    hands.take_seconds(60 * 60);
    let errand = errand(&pr);
    let is_out = async {
        while hands.deeds().is_empty() {
            sleep(Duration::from_secs(1)).await;
        }
    };
    tokio::select! {
        outcome = overrides(&office, &hands, &errand) => panic!("{outcome:?}"),
        () = is_out => {}
    }
    office.stop().await;
    office.next_engine().await;
    office.run();
    let held = office.until_held().await;
    assert_eq!(on_github(&office, &held), pr.head);
    office.tell(held.id, UserWish::Go).await;
    let work = office.until_phase(Phase::Clean).await;
    assert_ne!(on_github(&office, &work), pr.head);
}

/// For example, because the works weren't loaded when somebody looked.
#[tokio::test(start_paused = true)]
async fn nobody_sends_what_an_agent_left_without_a_word_about_it() {
    let (office, _, pr) = office(Plan::default(), clean).await;
    let without = Errand {
        team: Some(ToTeam::default()),
        ..errand(&pr)
    };
    let asked = order(&office, &without, Consent::None).await;
    let NeedsTyped { question, .. } = asked else {
        panic!("{asked:?}");
    };
    let unknown = "Nobody has looked yet which criteria lack a proof";
    assert!(question.contains(unknown), "{question}");
}

/// Otherwise it would stand still until the next start of the engine.
#[tokio::test(start_paused = true)]
async fn a_work_hears_it_later_if_the_disk_is_full() {
    let (office, hands, pr) = office(Plan::default(), clean).await;
    let errand = errand(&pr);
    order(&office, &errand, Consent::None).await;
    hands.take_seconds(30);
    let disk = async {
        while hands.deeds().is_empty() {
            sleep(Duration::from_secs(1)).await;
        }
        let other = rusqlite::Connection::open(database(&office.t.dir)).expect("open");
        let full = "CREATE TRIGGER full BEFORE UPDATE ON works
            BEGIN SELECT RAISE(ABORT, 'no'); END";
        other.execute_batch(full).expect("damage");
        other
    };
    let (made, disk) = tokio::join!(order(&office, &errand, Consent::Yes), disk);
    assert!(matches!(made, ActionOutcome::Made { .. }), "{made:?}");
    sleep(MINUTE).await;
    assert_eq!(office.works()[0].phase, Phase::Clean);
    disk.execute_batch("DROP TRIGGER full").expect("repair");
    office.until_phase(Phase::WithTeam).await;
}

/// It waited for another change of the same pull request, and is asked about once more.
#[tokio::test(start_paused = true)]
async fn a_work_goes_on_if_the_question_has_changed() {
    let (office, hands, pr) = office(Plan::default(), clean).await;
    let errand = errand(&pr);
    order(&office, &errand, Consent::None).await;
    let first = Errand::from(Deed::AskReviewers {
        pr: pr.id.clone(),
        head: pr.head.clone(),
        people: vec!["lena".into()],
    });
    let me = office.t.now().github_me.clone().expect("a login").id;
    let engine = &office.t.engine;
    let ask = |consent| {
        let first = first.clone();
        let me = me.clone();
        async move {
            engine
                .do_deed(office.t.me, 2, Some(&me), first, &consent)
                .await
        }
    };
    ask(Consent::None).await;
    hands.take_seconds(30);
    let work = office.works()[0].id;
    let pause = async {
        sleep(Duration::from_secs(5)).await;
        office.tell(work, UserWish::Pause).await
    };
    let send = async {
        sleep(Duration::from_secs(1)).await;
        order(&office, &errand, Consent::Yes).await
    };
    let (_, asked, _) = tokio::join!(ask(Consent::Yes), send, pause);
    assert!(matches!(asked, NeedsTyped { .. }), "{asked:?}");
    assert_eq!(hands.deeds().len(), 1);
    let gone_on = office.tell(work, UserWish::Go).await;
    assert!(matches!(gone_on, ActionOutcome::Done(_)), "{gone_on:?}");
}

/// Somebody looks for it on GitHub before the user is asked about another try.
#[tokio::test(start_paused = true)]
async fn the_work_hears_it_if_it_is_found_later() {
    let (office, hands, pr) = office(Plan::default(), clean).await;
    let errand = errand(&pr);
    order(&office, &errand, Consent::None).await;
    hands.answer(Err(PortError::NoAnswer("Gone.".into())));
    order(&office, &errand, Consent::Yes).await;
    assert_eq!(office.works()[0].phase, Phase::Clean);
    for _ in 0..5 {
        hands.find(Ok(Found::Made(Made::Done)));
    }
    let found = order(&office, &errand, Consent::None).await;
    assert!(matches!(found, ActionOutcome::Made { .. }), "{found:?}");
    office.until_phase(Phase::WithTeam).await;
    assert_eq!(hands.deeds().len(), 1);
}

/// Nobody has read what came up since the first yes, so it is still a question.
#[tokio::test(start_paused = true)]
async fn what_came_up_before_it_is_found_is_not_left_out_in_silence() {
    let (office, hands, pr) = office_when(to_fix(), unclean, before_a_push).await;
    let errand = errand(&pr);
    hands.answer(Err(PortError::NoAnswer("Gone.".into())));
    overrides(&office, &hands, &errand).await;
    let held = office.until_held().await;
    assert!(held.left.is_some(), "{held:?}");
    for _ in 0..5 {
        hands.find(Ok(Found::Made(Made::Done)));
    }
    let found = order(&office, &errand, Consent::None).await;
    assert!(matches!(found, ActionOutcome::Made { .. }), "{found:?}");
    let work = office.works()[0].clone();
    assert_eq!((work.hold, work.left), (held.hold, held.left));
}
