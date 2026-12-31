//! What the user wants from works that are there.

use jiff::SignedDuration;

use super::*;
use crate::domain::agreed::Way;
use crate::domain::proof::CriterionId;
use crate::domain::work::{
    Change, FindingId, LostFile, LostId, Need, Open, Picked, Standstill, Step,
};
use crate::domain::{Content, RemarkId, Subject};
use crate::secrets::{Hidden, Secret};
use crate::store::{NoteKind, StepPart};

const NOTHING_CHANGED: &str = "That isn't possible at this point, so nothing was changed. Look at \
    the work again.";

#[tokio::test(start_paused = true)]
async fn a_wish_is_seen_as_soon_as_it_is_answered() {
    let office = Office::open(Plan::default()).await;
    let id = office.begin().await;

    assert_eq!(office.tell(id, UserWish::Pause).await, done(""));
    assert_eq!(office.works()[0].hold, Some(Hold::Paused));
    assert_eq!(office.tell(id, UserWish::Go).await, done(""));
    assert_eq!(office.works()[0].hold, None);

    let nobody = WorkId(Uuid::nil());
    let gone = office.tell(nobody, UserWish::Pause).await;
    assert_eq!(gone, failed("This work isn't there any more."));
}

/// Its data is here, so it doesn't need a login on GitHub.
#[tokio::test(start_paused = true)]
async fn a_work_can_be_opened_without_github() {
    let office = Office::open(Plan::default()).await;
    let id = office.begin().await;
    office.until_phase(Phase::Clean).await;

    let page = office.t.engine.look_at(Subject::Work(id)).await;

    let Ok(Content::Work(page)) = page.map(|page| *page) else {
        panic!("no page");
    };
    assert!(!page.steps.is_empty());
    let nobody = office
        .t
        .engine
        .look_at(Subject::Work(WorkId(Uuid::nil())))
        .await;
    assert_eq!(nobody, Err("This work isn't there any more.".into()));
}

/// Two windows can be open, and the question can be another one by the time of the key.
#[tokio::test(start_paused = true)]
async fn an_answer_counts_only_for_the_question_that_the_user_saw() {
    let office = Office::open(Plan::default()).await;
    let id = office.begin().await;
    let before = office.works()[0].since;
    sleep(Duration::from_secs(2)).await;
    assert_eq!(office.tell(id, UserWish::Pause).await, done(""));
    let now = office.works()[0].since;
    assert_ne!(before, now);

    let text = "This work has moved on since you looked, so nothing was changed. Look at it again.";
    for wish in [UserWish::Go, UserWish::CheckAgain] {
        let old = office.tell_about(id, before, wish).await;
        assert_eq!(old, failed(text));
    }
    assert_eq!(office.works()[0].hold, Some(Hold::Paused));
    let new = office.tell_about(id, now, UserWish::Go).await;
    assert_eq!(new, done(""));
    // Nobody has to read anything to end a work.
    let drop = office.tell_about(id, before, UserWish::Drop).await;
    assert_eq!(drop, done(""));
}

/// The reviewer can have said something else about the same point by then.
#[tokio::test(start_paused = true)]
async fn a_decision_about_a_finding_counts_only_for_what_the_user_saw() {
    let office = Office::open(Plan::default()).await;
    let id = office.begin().await;
    office.until_phase(Phase::Clean).await;
    let now = office.works()[0].since;
    let before = now - SignedDuration::from_secs(1);
    let point = Open::Finding(FindingId("gone".into()));
    for leave in [None, Some("It is fine.".to_string())] {
        let wish = UserWish::Decide {
            point: Box::new(point.clone()),
            leave,
        };

        let old = office.tell_about(id, before, wish.clone()).await;
        let new = office.tell_about(id, now, wish).await;

        let text =
            "This work has moved on since you looked, so nothing was changed. Look at it again.";
        assert_eq!(old, failed(text));
        assert_ne!(new, failed(text));
    }
}

/// Somebody else can have answered for the file, and the time of the question stays the same.
#[tokio::test(start_paused = true)]
async fn an_answer_about_a_file_counts_only_while_it_is_asked() {
    let plan = Plan {
        has_moved_main: true,
        main_wants: Some("+tax".into()),
        ..Plan::default()
    };
    let office = Office::open(plan).await;
    let id = office.begin().await;
    let held = office.until_held().await;
    let Some(Hold::Needs(Need::LinesLost { files, .. })) = &held.hold else {
        panic!("{:?}", held.hold);
    };
    let file = files[0].file.clone();
    let answer = |name: &str| UserWish::DecideLoss {
        file: LostFile {
            name: name.into(),
            id: LostId(if name == file.name {
                file.id.0.clone()
            } else {
                name.into()
            }),
        },
        agreed: None,
    };

    let other = office.tell(id, answer("other.rs")).await;
    let text = "This file isn't asked about any more, so nothing was changed. Look at the work \
        again.";
    assert_eq!(other, failed(text));
    assert_eq!(office.works()[0].hold, held.hold);
    assert_eq!(office.tell(id, answer(&file.name)).await, done(""));
}

#[tokio::test(start_paused = true)]
async fn a_story_is_checked_again_when_the_user_wants_it() {
    let plan = Plan {
        unclear_checks: 1,
        ..Plan::default()
    };
    let office = Office::open(plan).await;
    let id = office.begin().await;
    let held = office.until_held().await.hold;
    assert!(
        matches!(held, Some(Hold::Needs(Need::NotReady(_)))),
        "{held:?}"
    );

    assert_eq!(office.tell(id, UserWish::CheckAgain).await, done(""));
    office.until_phase(Phase::Clean).await;

    let steps = open_store(&office.t.dir)
        .work_steps(id)
        .expect("load")
        .items;
    let checks = steps.iter().filter(|line| {
        let StepPart::Began(record) = &line.part else {
            return false;
        };
        record.step == Step::Readiness
    });
    assert_eq!(checks.count(), 2);
}

/// Only the engine can see which files there are.
#[tokio::test(start_paused = true)]
async fn a_folder_that_is_handed_back_is_looked_at() {
    let office = Office::open(Plan::default()).await;
    let id = office.begin().await;
    let early = office.tell(id, UserWish::HandBack).await;
    assert_eq!(early, failed(NOTHING_CHANGED));
    office
        .until_work("a branch", |work| work.pr.is_some())
        .await;
    office.until_phase(Phase::Clean).await;

    assert_eq!(office.tell(id, UserWish::TakeOver).await, done(""));
    assert_eq!(office.works()[0].hold, Some(Hold::TakenOver));
    let branch = office.works()[0].branch.clone();
    let folder = |edit: &str| {
        let mut truth = office.world.truth();
        let folder = truth.folders.get_mut(&branch).expect("a folder");
        folder.files.push_str(edit);
    };
    folder("+mine");
    assert_eq!(office.tell(id, UserWish::HandBack).await, done(""));

    assert_eq!(office.works()[0].hold, None);
    office.until_phase(Phase::Clean).await;
    let remote = office.world.truth().remote[&branch].clone();
    assert!(remote.files.ends_with("+mine"), "{}", remote.files);
}

/// The reason is asked for later, so it has to be there with the yes.
#[tokio::test(start_paused = true)]
async fn an_accepted_check_is_saved_with_the_reason_of_the_user() {
    let plan = Plan {
        weakened: Some("w1".into()),
        ..Plan::default()
    };
    let office = Office::open(plan).await;
    let id = office.begin().await;
    let held = office.until_work("held", |work| work.hold.is_some()).await;
    let Some(Hold::Weakened(checks)) = held.hold else {
        panic!("{:?}", held.hold);
    };
    let accept = |reason: &str| UserWish::Accept {
        checks: checks.clone(),
        reason: reason.into(),
    };
    let text = "Write why this is fine.";
    assert_eq!(office.tell(id, accept(" \n")).await, failed(text));
    let notes = || {
        let store = open_store(&office.t.dir);
        store.notes(NoteKind::Accepted, id).expect("load").items
    };
    assert_eq!(notes(), []);

    assert_eq!(
        office.tell(id, accept("It was a bad test.")).await,
        done("")
    );

    let [note] = &notes()[..] else {
        panic!("one note");
    };
    assert_eq!((&*note.id, note.version), ("w1", 1));
    assert_eq!(note.json["reason"], "It was a bad test.");
    office.until_phase(Phase::Clean).await;
    // One that nobody asked about is not accepted.
    assert_eq!(office.tell(id, accept("x")).await, failed(NOTHING_CHANGED));
    assert_eq!(notes().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_user_decides_which_story_comes_first() {
    let office = Office::open(Plan::default()).await;
    *office.settings.lock().expect("no panic") = Ok(format!("{}[loop]\nagents = 1\n", of_repo("")));
    sleep(MINUTE + Duration::from_secs(1)).await;
    for story in ["PAY-155", "PAY-157", "PAY-158"] {
        let start = office.handing_over_of(story);
        let outcome = office
            .t
            .engine
            .work(WorkRequest::Start(Box::new(start)))
            .await;
        assert!(matches!(outcome, Done(_)), "{outcome:?}");
    }
    office
        .until_work("a step", |work| work.step.is_some())
        .await;
    let place = |story: &str| {
        let works = office.works();
        let work = works.iter().find(|work| work.story == key(story));
        work.expect("a work").place
    };
    assert_eq!(
        ["PAY-155", "PAY-157", "PAY-158"].map(place),
        [None, Some(0), Some(1)]
    );

    let last = office.works()[2].id;
    let request = WorkRequest::Move {
        work: last,
        place: 0,
    };
    assert_eq!(office.t.engine.work(request).await, done(""));

    assert_eq!(["PAY-157", "PAY-158"].map(place), [Some(1), Some(0)]);
}

#[tokio::test(start_paused = true)]
async fn an_answer_to_a_question_that_was_settled_changes_nothing() {
    let office = Office::open(Plan::default()).await;
    let id = office.begin().await;
    office.until_phase(Phase::Clean).await;
    assert_eq!(office.tell(id, UserWish::Pause).await, done(""));
    let seen = office.works()[0].since;
    sleep(Duration::from_secs(2)).await;
    assert_eq!(office.tell_about(id, seen, UserWish::Go).await, done(""));

    let late = UserWish::SendBack("one".into());
    let outcome = office.tell_about(id, seen, late).await;
    assert!(
        matches!(&outcome, Failed(why) if why.contains("has moved on")),
        "{outcome:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_work_with_red_tests_says_that_nothing_is_committed() {
    let plan = Plan {
        tests_want: Some("+never".into()),
        agents_try_more: true,
        ..Plan::default()
    };
    let office = Office::open(plan).await;
    office.begin().await;
    let held = office.until_held().await;
    assert_eq!(held.hold, Some(Hold::Needs(Need::TestsRed)));
    assert_eq!(held.left.map(|left| left.change), Some(Change::Yes));
}

/// The user may have installed what the tests lacked, and an agent would only cost more.
#[tokio::test(start_paused = true)]
async fn an_agent_that_leaves_red_tests_asks_the_user_who_can_run_them_again() {
    let plan = Plan {
        tests_want: Some("+never".into()),
        ..Plan::default()
    };
    let office = Office::open(plan).await;
    let id = office.begin().await;
    let held = office.until_held().await;
    let nothing = Need::NoProgress {
        sign: Standstill::NothingChanged,
        open: Vec::new(),
    };
    assert_eq!(held.hold, Some(Hold::Needs(nothing)));
    assert_eq!(held.left.map(|left| left.change), Some(Change::Yes));
    let builds = |office: &Office| {
        let truth = office.world.truth();
        truth
            .runs
            .iter()
            .filter(|(_, step)| step == "Build")
            .count()
    };
    // The first one, the repair, and the same once more.
    assert_eq!(builds(&office), 3);

    office.world.truth().plan.tests_want = None;
    assert_eq!(office.tell(id, UserWish::Go).await, done(""));

    office.until_phase(Phase::Clean).await;
    assert_eq!(builds(&office), 3);
}

/// Its pull request waits for a login that nobody has any more.
async fn asking_for_login() -> (Office, WorkId) {
    let office = Office::open(Plan {
        has_other_login: true,
        ..Plan::default()
    })
    .await;
    let id = office.begin().await;
    office.until_held().await;
    office.t.engine.lock().github.me_now = Some(NEW_LOGIN.into());
    let mut truth = office.world.truth();
    truth.plan.people.me = Some(NEW_LOGIN.into());
    truth.plan.has_other_login = false;
    drop(truth);
    (office, id)
}

const NEW_LOGIN: &str = "github-lena";

#[tokio::test(start_paused = true)]
async fn a_work_goes_on_as_the_login_that_the_user_has_now() {
    let (office, id) = asking_for_login().await;
    let work = &office.works()[0];
    assert_eq!(work.me.as_deref(), Some(ME));
    assert!(work.takes_other_login(), "{:?}", work.hold);

    let outcome = office.tell(id, UserWish::GoAs(NEW_LOGIN.into())).await;

    assert_eq!(outcome, done(""));
    assert_eq!(office.works()[0].me.as_deref(), Some(NEW_LOGIN));
    office.until_phase(Phase::Clean).await;
}

/// Nobody may act for a login that the user doesn't have or hasn't seen.
#[tokio::test(start_paused = true)]
async fn a_work_never_goes_on_as_a_login_that_is_not_there() {
    let (office, id) = asking_for_login().await;
    let before = office.works();

    let other = office.tell(id, UserWish::GoAs("github-kim".into())).await;

    let text = "You are logged in to GitHub as somebody else now. Look at it again first.";
    assert_eq!(other, failed(text));
    office.t.engine.lock().github.me_now = None;
    let nobody = office.tell(id, UserWish::GoAs(NEW_LOGIN.into())).await;
    assert!(
        matches!(&nobody, Failed(why) if why.contains("doesn't know yet who is logged in")),
        "{nobody:?}"
    );
    assert_eq!(office.works(), before);
}

#[tokio::test(start_paused = true)]
async fn another_login_is_no_answer_to_another_question() {
    let (office, id) = asking_for_login().await;
    let seen = office.works()[0].since;
    sleep(Duration::from_secs(2)).await;
    let wish = || UserWish::GoAs(NEW_LOGIN.into());

    let early = office.tell_about(id, seen - MINUTE, wish()).await;

    let text = "This work has moved on since you looked, so nothing was changed. Look at it again.";
    assert_eq!(early, failed(text));
    office.t.engine.lock().github.me_now = Some(ME.into());
    let office = Office::open(Plan::default()).await;
    let id = office.begin().await;
    assert_eq!(office.tell(id, UserWish::Pause).await, done(""));
    // It asks about nothing on GitHub.
    let paused = office.tell(id, UserWish::GoAs(ME.into())).await;
    assert_eq!(paused, failed(NOTHING_CHANGED));
}

fn saved_works(office: &Office) -> usize {
    let store = open_store(&office.t.dir);
    store.works().expect("load").items.len()
}

/// With what the only work here has left behind as it is now.
fn forgetting(office: &Office) -> UserWish {
    let left = office.works().first().and_then(|work| work.left.clone());
    UserWish::Forget { left }
}

/// One whose uncommitted files are only here, so that it never leaves by itself.
async fn dropped_with_changes() -> (Office, WorkId) {
    let office = Office::open(Plan::default()).await;
    let id = office.begin().await;
    office.until_phase(Phase::Doing(Step::Test)).await;
    assert_eq!(office.tell(id, UserWish::Drop).await, done(""));
    let is_quiet = |work: &WorkView| work.phase == Phase::Dropped && work.step.is_none();
    let work = office.until_work("quiet", is_quiet).await;
    assert!(work.left.is_some() && work.has_begun);
    (office, id)
}

#[tokio::test(start_paused = true)]
async fn a_work_that_is_over_is_forgotten_at_the_word_of_the_user() {
    let (mut office, id) = dropped_with_changes().await;
    let folder = format!("{:?}", office.world.truth().folders);

    assert_eq!(office.tell(id, forgetting(&office)).await, done(""));

    assert_eq!(office.works(), []);
    assert_eq!(saved_works(&office), 0);
    // Nobody touches what it did.
    assert_eq!(format!("{:?}", office.world.truth().folders), folder);
    let again = office.tell(id, forgetting(&office)).await;
    assert_eq!(again, failed("This work isn't there any more."));
    office.stop().await;
    office.next_engine().await;
    office.run();
    office.until("loaded", |now| now.works.is_some()).await;
    assert_eq!(office.works(), []);
}

#[tokio::test(start_paused = true)]
async fn a_work_that_is_not_over_is_never_forgotten() {
    let office = Office::open(Plan::default()).await;
    let id = office.begin().await;
    assert_eq!(office.tell(id, UserWish::Pause).await, done(""));

    let outcome = office.tell(id, forgetting(&office)).await;

    assert_eq!(outcome, failed("This work isn't over. Drop it first."));
    assert_eq!(office.works().len(), 1);
}

/// Another window may show it as it was before, with less that is only here.
#[tokio::test(start_paused = true)]
async fn a_work_is_forgotten_only_as_the_user_saw_it() {
    let (office, id) = dropped_with_changes().await;
    let seen = office.works()[0].since - MINUTE;

    let outcome = office.tell_about(id, seen, forgetting(&office)).await;

    let text = "This work has moved on since you looked, so nothing was changed. Look at it again.";
    assert_eq!(outcome, failed(text));
    assert_eq!(office.works().len(), 1);
}

/// Without the work, nobody would know of the program in its folder.
#[tokio::test(start_paused = true)]
async fn a_work_stays_until_its_last_step_has_ended() {
    let mut office = Office::open(Plan::default()).await;
    let id = office.begin().await;
    office.until_phase(Phase::Doing(Step::Plan)).await;
    office.world.truth().plan.is_loud = true;
    office.stop().await;
    office.next_engine().await;
    office.run();
    let waits = |work: &WorkView| work.wait.is_some() && work.step.is_none();
    office.until_work("waiting", waits).await;
    assert_eq!(office.tell(id, UserWish::Drop).await, done(""));

    let at_once = office.tell(id, forgetting(&office)).await;
    // Nobody looks for its end any more.
    sleep(Duration::from_secs(60 * 60)).await;
    let later = office.tell(id, forgetting(&office)).await;

    let text = "Its last step is still ending, so nothing was changed. Try again in a moment.";
    assert_eq!(at_once, failed(text));
    let text = "Nobody can tell whether its last step has ended, so nothing was changed. The next \
        start of the engine looks again: close cruisectl, run cruisectl stop, and open it.";
    assert_eq!(later, failed(text));
    assert_eq!(office.works().len(), 1);
}

/// The question names what is left behind, and nobody tells the user of anything else.
#[tokio::test(start_paused = true)]
async fn a_yes_counts_only_for_what_the_question_named() {
    let office = Office::open(Plan::default()).await;
    let id = office.begin().await;
    let is_building = |work: &WorkView| work.step == Some(Step::Build);
    office.until_work("building", is_building).await;
    assert_eq!(office.tell(id, UserWish::Drop).await, done(""));
    let (seen, asked) = (office.works()[0].since, forgetting(&office));
    let is_quiet = |work: &WorkView| work.phase == Phase::Dropped && work.step.is_none();
    let quiet = office.until_work("quiet", is_quiet).await;
    // The end of the step changes nothing but what is left behind.
    assert_eq!(quiet.since, seen);
    assert_ne!(asked, forgetting(&office));

    let old = office.tell_about(id, seen, asked).await;

    let text = "This work has moved on since you looked, so nothing was changed. Look at it again.";
    assert_eq!(old, failed(text));
    assert_eq!(office.works().len(), 1);
    assert_eq!(office.tell(id, forgetting(&office)).await, done(""));
    assert_eq!(office.works(), []);
}

/// It has no branch and no folder, so nobody may say that they stay.
#[tokio::test(start_paused = true)]
async fn a_work_that_was_dropped_before_it_began_says_so() {
    let office = Office::open(Plan::default()).await;
    *office.settings.lock().expect("no panic") = Ok(format!("{}[loop]\nagents = 1\n", of_repo("")));
    sleep(MINUTE + Duration::from_secs(1)).await;
    for story in ["PAY-155", "PAY-157"] {
        let start = office.handing_over_of(story);
        let outcome = office
            .t
            .engine
            .work(WorkRequest::Start(Box::new(start)))
            .await;
        assert!(matches!(outcome, Done(_)), "{outcome:?}");
    }
    office
        .until_work("a step", |work| work.step.is_some())
        .await;
    let last = office.works()[1].id;

    assert_eq!(office.tell(last, UserWish::Drop).await, done(""));

    let begun = office
        .works()
        .iter()
        .map(|work| work.has_begun)
        .collect::<Vec<_>>();
    assert_eq!(begun, [true, false]);
}

#[tokio::test(start_paused = true)]
async fn a_work_that_can_not_be_deleted_stays_in_the_list() {
    let (office, id) = dropped_with_changes().await;
    let other = rusqlite::Connection::open(database(&office.t.dir)).expect("open");
    let sql = "CREATE TRIGGER kept BEFORE DELETE ON works BEGIN SELECT RAISE(ABORT, 'no'); END";
    other.execute_batch(sql).expect("damage");

    let outcome = office.tell(id, forgetting(&office)).await;

    assert!(matches!(outcome, Failed(_)), "{outcome:?}");
    assert_eq!(office.works().len(), 1);
}

fn picks(text: &str) -> UserWish {
    UserWish::Pick(Picked {
        remark: RemarkId(text.into()),
        text: text.into(),
        place: None,
        is_cut: false,
    })
}

/// A long comment takes time to read, and the agent goes on meanwhile. Only a question that
/// came up since must not be answered unread.
#[tokio::test(start_paused = true)]
async fn a_picked_comment_counts_unless_the_work_asks_something_new() {
    let office = Office::open(Plan::default()).await;
    let id = office.begin().await;
    let seen = office.works()[0].since;
    office.until_phase(Phase::Clean).await;
    assert_ne!(office.works()[0].since, seen);

    let given = office.tell_about(id, seen, picks("One")).await;
    assert_eq!(given, done("The agent gets this comment."));

    assert_eq!(office.tell(id, UserWish::Pause).await, done(""));
    let late = office.tell_about(id, seen, picks("Two")).await;
    assert!(
        matches!(&late, Failed(why) if why.contains("has moved on")),
        "{late:?}"
    );
    let now = office.works()[0].since;
    let given = office.tell_about(id, now, picks("Two")).await;
    assert_eq!(given, done("The agent gets this comment."));
}

/// It is no answer to a question, so it doesn't matter when the user has looked.
#[tokio::test(start_paused = true)]
async fn a_check_of_the_user_gets_to_the_work() {
    let plan = Plan {
        criteria: vec!["Visa works".into()],
        ..Plan::default()
    };
    let office = Office::open(plan).await;
    let id = office.begin().await;
    let set = UserWish::SetCheck {
        criterion: CriterionId::of("Nobody wants this"),
        way: Way::look("The form").expect("a check"),
    };
    let gone = "The story doesn't have this criterion any more, so nothing was changed. Look at \
                the story again.";
    let outcome = office.tell_about(id, Timestamp::UNIX_EPOCH, set).await;
    assert_eq!(outcome, failed(gone));
}

/// Both agents get it, and another program can have sent it.
#[tokio::test(start_paused = true)]
async fn a_check_of_the_user_is_cleaned_before_anybody_gets_it() {
    let plan = Plan {
        criteria: vec!["Visa works".into()],
        ..Plan::default()
    };
    let office = Office::open(plan).await;
    let login = ["ghp", "_abcdefgh", "12345678"].concat();
    let hidden = Hidden::default();
    hidden.add(vec![Secret::new(login.as_str())]);
    office.t.engine.hide_in_comments(hidden);
    let id = office.begin().await;
    let set = async |at: &str| {
        let way = serde_json::json!({ "Look": { "at": at } });
        let wish = UserWish::SetCheck {
            criterion: CriterionId::of("Visa works"),
            way: serde_json::from_value(way).expect("a check"),
        };
        office.tell_about(id, Timestamp::UNIX_EPOCH, wish).await
    };
    let kept = || {
        let notes = open_store(&office.t.dir).notes(NoteKind::Proof, id);
        let notes = notes.expect("load").items.into_iter();
        let mut lists = notes.filter(|note| note.id == "agreed-checks");
        lists.next().map(|note| note.json.to_string())
    };

    let long = set(&"x".repeat(300_000)).await;
    let why = "A check has at most 2,000 characters. Make it shorter.";
    assert_eq!((long, kept()), (failed(why), None));
    assert_eq!(set(" ").await, failed("Say how to check it."));

    assert_eq!(set(&format!("Log in\u{1b} with {login}")).await, done(""));
    let kept = kept().expect("a list");
    assert!(kept.contains("Log in with ***"), "{kept}");
}
