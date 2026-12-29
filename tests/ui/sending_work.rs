//! What an agent has built goes to the team, or back to the agent.

use cruisectl::domain::work::{Hold, Need, Phase, UserWish, WorkRequest, WorkView};
use cruisectl::domain::*;
use cruisectl::protocol::{ActionOutcome, ToEngine, ToUi};
use cruisectl::ui::app::Effect;

use super::detail_support::*;
use super::support::*;
use super::works_support::{question, *};

/// A draft, with the story that somebody works on.
const DRAFT: u32 = 88;
const ITS_STORY: &str = "PAY-142";
/// The team has this one, with its story in review.
const READY: u32 = 83;
const IN_REVIEW: &str = "PAY-133";

/// One work of an agent on this pull request.
fn working(story: &str, number: u32, change: impl FnOnce(&mut WorkView)) -> Snapshot {
    let mut s = showing_works(quiet_snapshot(), &[(story, Phase::Clean, None)]);
    let work = &mut works_in(&mut s)[0];
    work.pr = Some(pr_id(number));
    change(work);
    s
}

fn queue_of(s: Snapshot) -> Ui {
    let mut ui = Ui::showing(s);
    ui.command(":queue");
    ui
}

/// The tab of the agent on the page of its story.
fn page_of(s: Snapshot, story_number: u32) -> Ui {
    let mut ui = detail(s, story(story_number));
    ui.size = (80, 50);
    ui.keys("3");
    tell_page(&mut ui, Ok(red_page()));
    ui
}

fn title(number: u32) -> String {
    format!("Send {} ", pr_id(number))
}

fn deeds(effects: &[Effect]) -> Vec<(u64, Deed)> {
    let deeds = effects.iter().filter_map(|effect| match effect {
        Effect::Send(ToEngine::Do { id, errand, .. }) => Some((*id, errand.deed.clone())),
        _ => None,
    });
    deeds.collect()
}

fn tick(ui: &mut Ui) -> Vec<Effect> {
    ui.buffer();
    ui.app.on_tick(now())
}

/// There is one offer at a time, and at most two.
fn offers_nothing(ui: &mut Ui) {
    for _ in 0..3 {
        assert_eq!(deeds(&tick(ui)), []);
        assert!(!ui.shows("Please confirm"), "{}", ui.text());
    }
}

#[test]
fn a_work_goes_to_the_team_from_the_queue_and_from_its_page() {
    let mut ui = queue_of(working(ITS_STORY, DRAFT, |_| {}));
    assert!(ui.shows("p Send to the team"), "{}", ui.text());
    ui.keys("p");
    assert!(ui.shows(&title(DRAFT)), "{}", ui.text());

    let mut ui = queue_of(working(ITS_STORY, DRAFT, |_| {}));
    ui.click("Send to the team");
    assert!(ui.shows(&title(DRAFT)), "{}", ui.text());

    let mut ui = page_of(working(ITS_STORY, DRAFT, |_| {}), 142);
    assert!(ui.shows("p Send to the team"), "{}", ui.text());
    ui.keys("p");
    assert!(ui.shows(&title(DRAFT)), "{}", ui.text());
}

/// The key still works, but the question wants a word then.
#[test]
fn only_what_is_clean_is_offered_to_the_team() {
    let changes: [fn(&mut WorkView); 3] = [
        |work| work.phase = Phase::Checking,
        |work| work.phase = Phase::WithTeam,
        |work| work.hold = Some(Hold::Needs(Need::NoChange)),
    ];
    for change in changes {
        let mut ui = queue_of(working(ITS_STORY, DRAFT, change));
        assert!(!ui.shows("p Send to the team"), "{}", ui.text());
        ui.keys("p");
        assert!(ui.shows(&title(DRAFT)), "{}", ui.text());
    }
}

#[test]
fn without_a_pull_request_the_user_hears_why_nothing_happens() {
    let s = working(ITS_STORY, DRAFT, |work| {
        work.phase = Phase::Checking;
        work.pr = None;
    });
    let mut ui = queue_of(s);
    ui.keys("p");
    let why = "The agent hasn't opened a pull request yet.";
    assert!(ui.bottom().contains(why), "{}", ui.text());
}

/// Of a story with two pull requests, the other one can be in front.
#[test]
fn the_page_of_the_agent_is_about_its_own_pull_request() {
    let mut s = working(ITS_STORY, DRAFT, |_| {});
    let key = StoryKey(ITS_STORY.into());
    for number in [83, 85] {
        let other = pr_in(&mut s, number);
        (other.story, other.link) = (Some(key.clone()), Link::Manual);
    }
    let mut ui = page_of(s.clone(), 142);
    ui.keys("p");
    assert!(ui.shows(&title(DRAFT)), "{}", ui.text());

    // Whatever else is done there is about the one in front.
    let mut ui = page_of(s, 142);
    ui.command(":merge");
    assert!(
        !ui.shows(&format!("Merge {}", pr_id(DRAFT))),
        "{}",
        ui.text()
    );
    assert!(ui.shows("Merge shop/"), "{}", ui.text());
}

#[test]
fn a_right_click_offers_it_once() {
    for change in [Phase::Clean, Phase::Checking] {
        let s = working(ITS_STORY, DRAFT, |work| work.phase = change);
        let mut ui = queue_of(s);
        ui.right_click(ITS_STORY);
        let count = ui.text().matches("Send to the team (p)").count();
        assert_eq!(count, 1, "{}", ui.text());
    }
}

/// The user has written what to change, and the engine has it.
fn sent_back(s: Snapshot, story_number: u32) -> Ui {
    let mut ui = page_of(s, story_number);
    let effects = ui.keys("C");
    has_notes(&mut ui, &effects, None);
    ui.keys("Round down");
    let (id, request) = asked_once(&ui.ctrl('s'));
    let WorkRequest::Tell { what, .. } = request else {
        panic!("{request:?}");
    };
    assert_eq!(what, UserWish::SendBack("Round down".into()));
    let done = ActionOutcome::Done(String::new());
    ui.app.on_message(outcome(id, done));
    ui
}

fn one_note(s: &Snapshot, number: u32) -> ReviewDraft {
    let id = pr_id(number);
    let pr = s.prs.iter().find(|pr| pr.id == id).expect("known");
    let note = LineRemark {
        id: uuid::Uuid::from_u128(1),
        path: "src/pay.rs".into(),
        side: Side::New,
        line: 3,
        from: None,
        code: "pay();".into(),
        near: None,
        file: None,
        written_at: None,
        body: "Round down".into(),
    };
    ReviewDraft {
        given: Vec::new(),
        folder: None,
        head: pr.head.clone(),
        of: id.into(),
        verdict: None,
        body: String::new(),
        lines: vec![note],
        lost: Vec::new(),
        at: now(),
    }
}

fn with_team(work: &mut WorkView) {
    work.phase = Phase::WithTeam;
}

#[test]
fn what_goes_back_to_the_agent_can_be_a_draft_again_and_its_story_goes_back() {
    let mut ui = sent_back(working(IN_REVIEW, READY, with_team), 133);
    // It goes on meanwhile, and has pushed nothing.
    let mut news = working(IN_REVIEW, READY, |work| {
        work.phase = Phase::Doing(cruisectl::domain::work::Step::Fix);
    });
    let head = pr_in(&mut news, READY).head.clone();
    show(&mut ui, news);
    let asked = deeds(&tick(&mut ui));
    let [(id, deed)] = &asked[..] else {
        panic!("{asked:?}");
    };
    let draft = Deed::SetDraft {
        pr: pr_id(READY),
        head,
        draft: true,
    };
    assert_eq!(*deed, draft);
    // The engine asks before that. A no keeps it, and the story has its own question.
    let ask = ActionOutcome::NeedsConfirmation("Make it a draft?".into());
    ui.app.on_message(outcome(*id, ask));
    ui.keys("n");
    tick(&mut ui);
    let text = question(&ui);
    let expected = "The agent works on PAY-133 again. \
                    Move the story from \"In Review\" to \"In Progress\"?";
    assert!(text.starts_with(expected), "{text}");
    let effects = ui.keys("y");
    let [Effect::Send(ToEngine::Act { action, .. })] = &effects[..] else {
        panic!("{effects:?}");
    };
    let back = Action::move_story(StoryKey(IN_REVIEW.into()), status("In Progress").id);
    assert_eq!(*action, back);
    assert_eq!(deeds(&tick(&mut ui)), []);
}

/// Notes alone take it away from the team just as well.
#[test]
fn what_goes_back_with_notes_alone_can_be_a_draft_again() {
    let s = working(IN_REVIEW, READY, with_team);
    let mut ui = page_of(s.clone(), 133);
    let effects = ui.keys("C");
    let notes = one_note(&s, READY);
    has_notes(&mut ui, &effects, Some(notes));
    let (id, _) = asked_once(&ui.ctrl('s'));
    ui.app
        .on_message(outcome(id, ActionOutcome::Done(String::new())));
    let asked = deeds(&tick(&mut ui));
    assert!(
        matches!(&asked[..], [(_, Deed::SetDraft { draft: true, .. })]),
        "{asked:?}"
    );
}

#[test]
fn a_draft_goes_back_to_the_agent_without_a_question() {
    let mut ui = sent_back(working(ITS_STORY, DRAFT, |_| {}), 142);
    offers_nothing(&mut ui);
}

/// Somebody has marked it as ready on GitHub, and the work asks about what is left.
#[test]
fn what_people_can_read_can_be_a_draft_again_wherever_the_work_is() {
    let s = working(IN_REVIEW, READY, |work| work.phase = Phase::Checking);
    let mut ui = sent_back(s, 133);
    let asked = deeds(&tick(&mut ui));
    assert!(
        matches!(&asked[..], [(_, Deed::SetDraft { draft: true, .. })]),
        "{asked:?}"
    );
}

/// The story is somewhere else on the board than its work, but not because of the agent.
#[test]
fn a_story_stays_if_people_could_not_read_the_work_before() {
    let draft: fn(&mut Pr) = |pr| pr.draft = true;
    let merged: fn(&mut Pr) = |pr| pr.state = PrState::Merged(now());
    for change in [draft, merged] {
        let mut s = working(IN_REVIEW, READY, |work| work.phase = Phase::Checking);
        change(pr_in(&mut s, READY));
        offers_nothing(&mut sent_back(s, 133));
    }
}

/// The new one may not even see it.
#[test]
fn another_login_at_github_is_not_asked_about_a_draft() {
    let mut ui = sent_back(working(IN_REVIEW, READY, with_team), 133);
    let mut news = working(IN_REVIEW, READY, with_team);
    news.github_me = Some(Person {
        id: "7".into(),
        ..news.github_me.clone().expect("a login")
    });
    show(&mut ui, news);
    assert_eq!(deeds(&tick(&mut ui)), []);
}

/// Only what is still so is offered.
#[test]
fn what_changed_meanwhile_is_not_offered() {
    let draft: fn(&mut Pr) = |pr| pr.draft = true;
    let merged: fn(&mut Pr) = |pr| pr.state = PrState::Merged(now());
    for (change, status_now) in [(draft, "In Progress"), (merged, "Done"), (draft, "To Do")] {
        let mut ui = sent_back(working(IN_REVIEW, READY, with_team), 133);
        let mut news = working(IN_REVIEW, READY, with_team);
        change(pr_in(&mut news, READY));
        let mut stories = news.stories.iter_mut();
        let story = stories.find(|story| story.key.0 == IN_REVIEW);
        story.expect("in the demo").status = status(status_now);
        show(&mut ui, news);
        offers_nothing(&mut ui);
    }
}

/// The question would be about a story that isn't here any more.
#[test]
fn another_account_is_offered_no_story() {
    let mut ui = sent_back(working(IN_REVIEW, READY, with_team), 133);
    let mut news = working(IN_REVIEW, READY, with_team);
    pr_in(&mut news, READY).draft = true;
    news.account = Some(elsewhere());
    show(&mut ui, news);
    offers_nothing(&mut ui);
}

fn elsewhere() -> JiraAccount {
    JiraAccount {
        site: "other.example.com".into(),
        email: "alex@example.com".into(),
        board: BoardId::Jira(7),
    }
}

/// It is on another site, or the board has no column for the work.
#[test]
fn a_story_that_nobody_can_move_back_stays() {
    let elsewhere = working(IN_REVIEW, READY, |work| {
        with_team(work);
        work.account = Some(elsewhere());
    });
    let mut no_column = working(IN_REVIEW, READY, with_team);
    no_column
        .columns
        .retain(|column| column.name != "In Progress");
    for mut s in [elsewhere, no_column] {
        pr_in(&mut s, READY).draft = true;
        let mut ui = open_at_queue_or_page(s);
        let effects = ui.keys("C");
        has_notes(&mut ui, &effects, None);
        ui.keys("Round down");
        let (id, _) = asked_once(&ui.ctrl('s'));
        let done = ActionOutcome::Done(String::new());
        ui.app.on_message(outcome(id, done));
        offers_nothing(&mut ui);
    }
}

/// The page of a work whose story isn't here is the one of the work.
fn open_at_queue_or_page(s: Snapshot) -> Ui {
    let mut ui = queue_of(s);
    ui.key(ENTER);
    let time = now();
    if let Some((ask, at)) = ui.looks_for(time) {
        let answer = Ok(Box::new(Content::Work(Box::new(red_page()))));
        ui.app.on_message(ToUi::Look { ask, at, answer });
    }
    ui
}
