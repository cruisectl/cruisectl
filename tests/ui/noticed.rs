//! `:noticed`, the list of what agents noticed outside of their stories.

use crossterm::event::KeyCode;
use cruisectl::domain::noticed::{
    Claims, InCommit, Noticed, NoticedGap, NoticedId, NoticedPage, NoticedPutAway, Origin,
};
use cruisectl::domain::work::WorkRequest;
use cruisectl::domain::{
    BoardId, Content, JiraAccount, Snapshot, StoryAnswer, StoryRequest, Subject, UnsavedStage,
};
use cruisectl::protocol::{ActionOutcome, ToEngine, ToUi};
use cruisectl::ui::app::Effect;
use serde_json::{Value, json};
use uuid::Uuid;

use super::lists::*;
use super::new_story_support;
use super::support::*;

const REFUND: &str = "The refund rounds to whole francs";
const WHY: &str = "Customers get too little back.";
const PAY: &str = "shop/pay";
const NOTHING: &str = "Nothing is here.";

fn origin(step: u128, repo: &str) -> Origin {
    Origin {
        site: None,
        repo: repo.into(),
        story: story_key("PAY-142"),
        step: Uuid::from_u128(step),
        // The higher the step, the newer it is.
        at: ago(1000 - i64::try_from(step).expect("small") * 100),
    }
}

/// What one step of an agent has noticed.
fn step(step: u128, repo: &str, all: &Value) -> Vec<Noticed> {
    let claims = Claims::read(all, str::to_owned);
    claims.keep(&origin(step, repo), |path| match path {
        "src/none.rs" => InCommit::No,
        "src/unread.rs" => InCommit::Unknown,
        _ => InCommit::Yes { lines: None },
    })
}

fn one(what: &str, file: Option<&str>) -> Value {
    json!({ "file": file, "line": 12, "what": what, "why": WHY })
}

/// Three about one file, and one of another repo.
fn four() -> Vec<Noticed> {
    let refund = Some("src/pay/refund.rs");
    [
        step(1, PAY, &json!([one(REFUND, refund)])),
        step(
            2,
            PAY,
            &json!([one("A refund of nothing is accepted", refund)]),
        ),
        step(3, PAY, &json!([one("Refunds have no test", refund)])),
        step(4, "shop/web", &json!([one("The export has no test", None)])),
    ]
    .concat()
}

fn gap(step: u128, left_out: Option<usize>) -> NoticedGap {
    let from = origin(step, PAY);
    NoticedGap { from, left_out }
}

fn page(noticed: Vec<Noticed>) -> NoticedPage {
    NoticedPage::new(noticed, &[], Vec::new())
}

/// One in each of several repos.
pub fn several() -> NoticedPage {
    let one = |step: u8| {
        let repo = format!("shop/part-{step}");
        self::step(step.into(), &repo, &json!([one(REFUND, None)]))
    };
    page((1..=4).flat_map(one).collect())
}

fn opened() -> Ui {
    open(":noticed", real_snapshot())
}

#[track_caller]
fn answer(ui: &mut Ui, answer: Result<NoticedPage, &str>) {
    let (ask, at) = ui.looks_for(now()).expect("a question");
    assert_eq!(at, Subject::Noticed);
    let answer = answer.map(|page| Box::new(Content::Noticed(Box::new(page))));
    let answer = answer.map_err(Into::into);
    ui.app.on_message(ToUi::Look { ask, at, answer });
    ui.buffer();
}

fn showing(page: NoticedPage) -> Ui {
    let mut ui = opened();
    answer(&mut ui, Ok(page));
    ui
}

fn id(step: u128) -> NoticedId {
    let step = Uuid::from_u128(step);
    NoticedId { step, nth: 0 }
}

/// What the engine is told to put away.
fn put_away(effects: &[Effect]) -> NoticedPutAway {
    match effects {
        [Effect::Send(ToEngine::Work { request, .. })] => match &**request {
            WorkRequest::PutAway(away) => away.clone(),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

#[test]
fn what_is_alike_is_one_row_and_each_repo_has_its_own_heading() {
    let ui = showing(page(four()));

    assert_order(&ui, &["shop/web", "The export has no test", PAY, REFUND]);
    assert_shows(&ui, &["3 alike", "refund.rs:12", "3 notes", "1 note"]);
    assert!(!ui.shows("A refund of nothing"), "{}", ui.text());
    insta::assert_snapshot!("noticed_80x24", ui.text());
}

#[test]
fn enter_shows_all_of_a_group_and_hides_them_again() {
    let mut ui = showing(page(four()));
    go_to(&mut ui, REFUND);
    assert!(ui.hints().contains("Enter Show all"), "{}", ui.hints());

    ui.key(KeyCode::Enter);

    let all = ["A refund of nothing is accepted", "Refunds have no test"];
    assert_order(&ui, &all);
    assert!(ui.hints().contains("Enter Show one"), "{}", ui.hints());
    insta::assert_snapshot!("noticed_group_80x24", ui.text());
    ui.key(KeyCode::Enter);
    assert!(!ui.shows(all[0]), "{}", ui.text());
}

#[test]
fn two_clicks_do_the_same() {
    let mut ui = showing(page(four()));

    ui.double_click(REFUND);

    assert!(ui.shows("Refunds have no test"), "{}", ui.text());
}

#[test]
fn all_that_the_agent_said_is_below_the_list() {
    let mut ui = showing(page(four()));
    go_to(&mut ui, REFUND);

    let texts = [
        "Why it matters: Customers get too little back.",
        "src/pay/refund.rs:12",
        "From PAY-142 in shop/pay, 15h ago",
        "2 more are about the same file or say nearly the same.",
    ];
    assert_shows(&ui, &texts);
}

#[test]
fn a_long_note_is_there_to_its_end() {
    let what = format!("{} the end of what", "word ".repeat(36));
    let why = format!("{} the end of why", "word ".repeat(95));
    let path = "src/a_long_folder/another_long_folder/a_third_folder/with_a_long_name.rs";
    let all = json!([{ "file": path, "line": 7, "what": what, "why": why }]);

    let ui = showing(page(step(1, PAY, &all)));

    assert_shows(
        &ui,
        &["the end of what", "the end of why", "_long_name.rs:7"],
    );
    assert_shows(&ui, &["From PAY-142"]);
}

#[test]
fn what_is_not_known_about_a_file_or_a_reason_is_said() {
    let about = |file: Option<&str>| {
        let all = json!([{ "file": file, "what": REFUND }]);
        showing(page(step(1, PAY, &all)))
    };
    for (file, text) in [
        (None, "The agent named no file."),
        (
            Some("src/none.rs"),
            "The agent named a file that isn't there.",
        ),
        (
            Some("src/unread.rs"),
            "src/unread.rs, but nobody could look whether it is there.",
        ),
    ] {
        let ui = about(file);
        assert_shows(&ui, &[text, "The agent didn't say why it matters."]);
    }
}

/// A path is the real one, whatever its name has in it.
#[test]
fn a_path_can_not_control_the_terminal() {
    let mut all = step(1, PAY, &json!([one(REFUND, Some("src/a.rs"))]));
    let text = serde_json::to_string(&all).expect("json");
    let text = text.replace("src/a.rs", "src/\\u001b[31mred.rs");
    all = serde_json::from_str(&text).expect("json");

    let ui = showing(page(all));

    assert!(ui.shows("red.rs"), "{}", ui.text());
    assert!(!ui.text().contains('\u{1b}'), "{}", ui.text());
}

/// The user would take the list for complete.
#[test]
fn what_is_missing_comes_first() {
    let gaps = [gap(1, Some(2)), gap(2, None)];
    let problem = "Could not read 1 report about what an agent noticed, so it was skipped.";
    let page = NoticedPage::new(four(), &gaps, vec![problem.into()]);
    let page = NoticedPage { older: 4, ..page };

    let ui = showing(page);

    let rows = [
        "Not complete",
        "PAY-142: at least 2 more notes are missing",
        "4 older notes aren't here",
        "Could not read 1 report",
        "shop/web",
    ];
    assert_order(&ui, &rows);
    insta::assert_snapshot!("noticed_gaps_80x24", ui.text());
}

#[test]
fn what_is_missing_is_told_in_full_below_the_list() {
    let problem = "Could not read 1 report about what an agent noticed, so it was skipped.";
    let page = NoticedPage::new(four(), &[], vec![problem.into()]);
    let mut ui = showing(NoticedPage { older: 4, ..page });

    go_to(&mut ui, "4 older notes");
    assert_shows(&ui, &["Put others away to see them."]);

    go_to(&mut ui, "Could not read");
    assert_shows(&ui, &[problem]);
}

#[test]
fn the_number_of_missing_notes_is_told_as_far_as_it_is_known() {
    for (gaps, text) in [
        (vec![gap(1, Some(1))], "PAY-142: 1 more note is missing"),
        (
            vec![gap(1, Some(1)), gap(2, Some(2))],
            "PAY-142: 3 more notes are missing",
        ),
        (
            vec![gap(1, None)],
            "PAY-142: nobody could read what an agent noticed",
        ),
    ] {
        let ui = showing(NoticedPage::new(Vec::new(), &gaps, Vec::new()));
        assert!(ui.shows(text), "{text}\n{}", ui.text());
        assert!(!ui.shows(NOTHING), "{}", ui.text());
    }
}

#[test]
fn a_group_goes_away_only_after_a_yes() {
    let mut ui = showing(page(four()));
    go_to(&mut ui, REFUND);
    assert!(ui.hints().contains("x Put away"), "{}", ui.hints());

    assert_eq!(ui.keys("x"), []);

    let question = [
        "Delete these 3 notes?",
        REFUND,
        "A refund of nothing is accepted",
    ];
    assert_shows(&ui, &question);
    assert!(ui.shows("Nothing can bring them back."), "{}", ui.text());
    insta::assert_snapshot!("noticed_question_80x24", ui.text());
    let away = put_away(&ui.keys("y"));
    assert_eq!(away.noticed, [id(1), id(2), id(3)]);
    assert_eq!(away.gaps, Vec::<Uuid>::new());
}

#[test]
fn a_group_stays_open_without_its_first_one() {
    let mut ui = showing(page(four()));
    go_to(&mut ui, REFUND);
    ui.key(KeyCode::Enter);

    let later = now() + jiff::SignedDuration::from_secs(30);
    let (ask, at) = ui.looks_for(later).expect("a question");
    let left = Content::Noticed(Box::new(page(four().split_off(1))));
    let answer = Ok(Box::new(left));
    ui.app.on_message(ToUi::Look { ask, at, answer });

    assert_shows(&ui, &["2 alike", "Refunds have no test"]);
}

/// What the story needs next has nothing to do with the note.
#[test]
fn the_next_step_of_its_story_is_not_offered() {
    let ui = showing(page(four()));
    assert!(
        ui.hints().trim_start().starts_with("Enter Open story"),
        "{}",
        ui.hints()
    );
}

#[test]
fn a_no_deletes_nothing() {
    let mut ui = showing(page(four()));
    ui.keys("x");
    assert_eq!(ui.keys("n"), []);
    assert!(ui.shows("The export has no test"), "{}", ui.text());
}

#[test]
fn of_an_open_group_a_single_one_goes_away() {
    let mut ui = showing(page(four()));
    go_to(&mut ui, REFUND);
    ui.key(KeyCode::Enter);
    go_to(&mut ui, "A refund of nothing");

    ui.keys("x");

    assert!(ui.shows("Delete this note?"), "{}", ui.text());
    assert_eq!(put_away(&ui.keys("y")).noticed, [id(2)]);
}

/// The question names what was on the screen when the user pressed the key.
#[test]
fn what_came_after_the_question_stays() {
    let mut ui = showing(page(four()));
    go_to(&mut ui, REFUND);
    ui.keys("x");
    let newer = step(5, PAY, &json!([one(REFUND, Some("src/pay/refund.rs"))]));
    let later = now() + jiff::SignedDuration::from_secs(30);
    let (ask, at) = ui.looks_for(later).expect("a question");
    let newer = page([four(), newer].concat());
    let newer = Ok(Box::new(Content::Noticed(Box::new(newer))));
    let answer = ToUi::Look {
        ask,
        at,
        answer: newer,
    };
    ui.app.on_message(answer);

    assert_eq!(put_away(&ui.keys("y")).noticed, [id(1), id(2), id(3)]);
}

#[test]
fn a_note_about_what_is_missing_goes_away_too() {
    let gaps = [gap(1, Some(2)), gap(2, None)];
    let mut ui = showing(NoticedPage::new(four(), &gaps, Vec::new()));
    go_to(&mut ui, "2 more notes");

    ui.keys("x");

    let away = put_away(&ui.keys("y"));
    assert_eq!(away.noticed, []);
    assert_eq!(away.gaps, [1, 2].map(Uuid::from_u128));
}

/// It says something about all of the list, and stays true.
#[test]
fn what_can_not_be_read_can_not_be_put_away() {
    let mut ui = showing(NoticedPage::new(
        Vec::new(),
        &[],
        vec!["It is damaged.".into()],
    ));
    assert!(!ui.hints().contains("Put away"), "{}", ui.hints());

    assert_eq!(ui.keys("x"), []);

    assert!(!ui.shows("Delete"), "{}", ui.text());
    assert!(
        ui.shows("There is nothing to put away here."),
        "{}",
        ui.text()
    );
}

#[test]
fn the_list_is_read_again_once_something_is_gone() {
    let mut ui = showing(page(four()));
    ui.keys("x");
    let effects = ui.keys("y");
    let [Effect::Send(ToEngine::Work { id, .. })] = effects[..] else {
        panic!("{effects:?}");
    };
    assert_eq!(ui.looks_for(now()), None);

    ui.app
        .on_message(outcome(id, ActionOutcome::Done(String::new())));

    let asks = ui.looks_for(now()).map(|(_, at)| at);
    assert_eq!(asks, Some(Subject::Noticed));
}

#[test]
fn a_failure_is_told_and_the_list_stays() {
    let mut ui = showing(page(four()));
    ui.keys("x");
    let effects = ui.keys("y");
    let [Effect::Send(ToEngine::Work { id, .. })] = effects[..] else {
        panic!("{effects:?}");
    };

    ui.app.on_message(failed(id, "The disk is full."));

    assert_shows(&ui, &["The disk is full.", "The export has no test"]);
}

#[test]
fn enter_opens_the_story_of_a_single_note() {
    let mut ui = showing(page(four()));
    go_to(&mut ui, "The export has no test");
    assert!(ui.hints().contains("Enter Open story"), "{}", ui.hints());

    ui.key(KeyCode::Enter);

    assert_shows(&ui, &["PAY-142", "Retry failed webhooks", "Overview"]);
}

/// Another site can have a story with the same key.
#[test]
fn a_story_of_another_site_does_not_open() {
    let mut all = step(1, PAY, &json!([one(REFUND, None)]));
    all[0].from.site = Some("other.atlassian.net".into());
    let mut ui = showing(page(all));
    assert!(
        ui.shows("From PAY-142 at other.atlassian.net"),
        "{}",
        ui.text()
    );

    ui.key(KeyCode::Enter);

    assert!(ui.shows("PAY-142 isn't on the board."), "{}", ui.text());
    assert!(ui.shows(REFUND), "{}", ui.text());
}

#[test]
fn the_site_is_only_named_if_it_is_another_one() {
    let mut all = step(1, PAY, &json!([one(REFUND, None)]));
    all[0].from.site = Some("example.atlassian.net".into());
    let account = JiraAccount {
        site: "Example.atlassian.net".into(),
        email: "me@example.com".into(),
        board: BoardId::Jira(1),
    };
    let snapshot = Snapshot {
        account: Some(account),
        ..real_snapshot()
    };
    let mut ui = open(":noticed", snapshot);
    answer(&mut ui, Ok(page(all)));

    assert!(ui.shows("From PAY-142 in shop/pay"), "{}", ui.text());
    assert!(ui.hints().contains("Open story"), "{}", ui.hints());
}

#[test]
fn on_the_page_of_a_story_or_in_the_help_no_note_goes_away() {
    for key in [KeyCode::Enter, KeyCode::Char('?')] {
        let mut ui = showing(page(four()));
        ui.key(key);
        ui.keys("x");
        assert!(!ui.shows("Delete"), "{}", ui.text());
    }
}

/// Else the question would not fit the window.
#[test]
fn a_question_about_many_names_the_first_and_counts_the_others() {
    let file = Some("src/pay/refund.rs");
    let one = |nth: u8| {
        let what = format!("Mistake number {nth}");
        step(nth.into(), PAY, &json!([one(&what, file)]))
    };
    let mut ui = showing(page((1..=10).flat_map(one).collect()));

    ui.keys("x");

    let texts = ["Delete these 10 notes?", "- Mistake number 8", "and 2 more"];
    assert_shows(&ui, &texts);
    assert!(!ui.shows("Mistake number 9"), "{}", ui.text());
    assert_eq!(put_away(&ui.keys("y")).noticed.len(), 10);
}

#[test]
fn a_small_window_keeps_the_list_and_says_that_there_is_more() {
    let what = format!("The import has no test {}", "word ".repeat(35));
    let why = "word ".repeat(95);
    let path = format!("src/{}a.rs", "folder/".repeat(68));
    let long = json!([{ "file": path, "what": what, "why": why }]);
    let mut ui = showing(page([four(), step(5, "shop/web", &long)].concat()));

    go_to(&mut ui, "The import has no test");

    let texts = [
        "The export has no test",
        REFUND,
        "The window is too small for the rest.",
    ];
    assert_shows(&ui, &texts);
}

#[test]
fn a_list_that_could_not_be_read_again_says_so() {
    let mut ui = showing(page(four()));
    let later = now() + jiff::SignedDuration::from_secs(30);
    let (ask, at) = ui.looks_for(later).expect("a question");
    let answer = Err("The disk didn't answer.".into());

    ui.app.on_message(ToUi::Look { ask, at, answer });

    assert_shows(&ui, &["The disk didn't answer.", REFUND]);
}

#[test]
fn loading_nothing_and_a_failure_do_not_look_the_same() {
    let mut ui = opened();
    assert!(!ui.shows(NOTHING), "{}", ui.text());
    assert!(ui.shows("Loading"), "{}", ui.text());

    answer(&mut ui, Err("The disk didn't answer."));
    assert!(ui.shows("The disk didn't answer."), "{}", ui.text());
    assert!(!ui.shows(NOTHING), "{}", ui.text());

    let ui = showing(NoticedPage::default());
    assert_shows(&ui, &[NOTHING, "outside of their stories"]);
}

#[test]
fn a_demo_says_that_no_agent_works_by_itself() {
    let mut ui = Ui::demo();
    ui.command(":noticed");

    assert!(
        ui.shows("In a demo, no agent builds a story by itself."),
        "{}",
        ui.text()
    );
    assert_eq!(ui.looks_for(now()), None);
}

#[test]
fn a_filter_finds_the_words_the_file_and_the_story() {
    for text in ["export", "refund.rs", "too little", "PAY-142"] {
        let mut ui = showing(page(four()));
        ui.keys("/");
        ui.keys(text);
        ui.key(KeyCode::Enter);
        assert!(!ui.shows("Nothing matches"), "{text}\n{}", ui.text());
    }
}

/// One in a closed group would be hidden from who looks for it.
#[test]
fn a_filter_finds_what_is_in_a_closed_group() {
    let mut ui = showing(page(four()));
    ui.keys("/");
    ui.keys("nothing is accepted");
    ui.key(KeyCode::Enter);

    assert!(ui.shows(REFUND), "{}", ui.text());
    assert!(!ui.shows("The export has no test"), "{}", ui.text());
}

#[test]
fn a_right_click_offers_to_put_it_away() {
    let mut ui = showing(page(four()));
    ui.right_click(REFUND);
    assert!(ui.shows("Put away"), "{}", ui.text());
}

/// The question for the engine, and the notes that the story is made of.
#[track_caller]
fn made_of(effects: &[Effect]) -> (u64, Vec<NoticedId>) {
    match new_story_support::asked(effects) {
        (ask, StoryRequest::FromNoticed { noticed }) => (ask, noticed),
        (_, other) => panic!("{other:?}"),
    }
}

#[test]
fn a_group_becomes_a_story() {
    let mut ui = showing(page(four()));
    go_to(&mut ui, REFUND);
    assert!(ui.hints().contains("w Make a story"), "{}", ui.hints());

    let (ask, notes) = made_of(&ui.keys("w"));

    assert_eq!(notes, [id(1), id(2), id(3)]);
    let filled = new_story_support::page();
    new_story_support::answer(&mut ui, ask, StoryAnswer::Page(Box::new(filled)));
    assert!(ui.shows("New story"), "{}", ui.text());
}

#[test]
fn of_an_open_group_a_single_one_becomes_a_story() {
    let mut ui = showing(page(four()));
    go_to(&mut ui, REFUND);
    ui.key(KeyCode::Enter);
    go_to(&mut ui, "Refunds have no test");

    assert_eq!(made_of(&ui.keys("w")).1, [id(3)]);
}

#[test]
fn the_mouse_makes_a_story_of_a_note_too() {
    let mut ui = showing(page(four()));
    go_to(&mut ui, "The export has no test");

    let effects = ui.click("Make a story");

    assert_eq!(made_of(&effects).1, [id(4)]);
}

#[test]
fn where_no_note_is_w_writes_an_ordinary_story() {
    let gaps = [gap(1, Some(2))];
    let mut ui = showing(NoticedPage::new(four(), &gaps, Vec::new()));
    go_to(&mut ui, "2 more notes");
    assert!(!ui.hints().contains("Make a story"), "{}", ui.hints());
    ui.keys(" story");
    assert!(ui.shows("Write a new story"), "{}", ui.text());
    ui.key(KeyCode::Esc);

    let (_, request) = new_story_support::asked(&ui.keys("w"));

    assert_eq!(request, StoryRequest::Start { sprint: None });
}

/// The first try had no answer, so the user sends it from its card.
#[test]
fn after_a_story_is_created_anyway_the_list_is_read_again() {
    let mut ui = showing(page(four()));
    ui.command(":backlog");
    let stories = [(7, None, UnsavedStage::NotFound)];
    let data = Snapshot {
        demo: false,
        ..new_story_support::unsaved(&stories)
    };
    ui.app.on_message(ToUi::Snapshot(Box::new(data)));
    ui.keys("G");
    ui.key(KeyCode::Enter);
    let (ask, _) = new_story_support::asked(&ui.click("Create it anyway"));

    let done = StoryAnswer::Done("Created PAY-201.".into());
    new_story_support::answer(&mut ui, ask, done);
    ui.command(":noticed");

    let asks = ui.looks_for(now()).map(|(_, at)| at);
    assert_eq!(asks, Some(Subject::Noticed));
}

/// The story of the note is open then, and the list isn't there to be seen.
#[test]
fn on_the_page_of_a_story_w_is_not_about_a_note() {
    let mut ui = showing(page(four()));
    ui.key(KeyCode::Enter);

    let (_, request) = new_story_support::asked(&ui.keys("w"));

    assert_eq!(request, StoryRequest::Start { sprint: None });
}

/// The note is a story now, so it isn't in the list any more.
#[test]
fn the_list_is_read_again_once_the_story_is_there() {
    for end in [
        StoryAnswer::Done("Created PAY-201 and linked it to PAY-142.".into()),
        StoryAnswer::Failed("PAY-201 was created, but not all of it.".into()),
    ] {
        let mut ui = showing(page(four()));
        let (ask, _) = made_of(&ui.keys("w"));
        let mut filled = new_story_support::page();
        filled.input.title = "Round refunds".into();
        let priority = json!({"id": "high"});
        filled.input.fields.insert("priority".into(), priority);
        new_story_support::answer(&mut ui, ask, StoryAnswer::Page(Box::new(filled)));
        ui.buffer();
        let (ask, _) = new_story_support::asked(&ui.key(KeyCode::F(2)));
        assert_eq!(ui.looks_for(now()), None);

        new_story_support::answer(&mut ui, ask, end);

        let asks = ui.looks_for(now()).map(|(_, at)| at);
        assert_eq!(asks, Some(Subject::Noticed));
    }
}

#[test]
fn a_note_that_is_no_story_any_more_is_told() {
    let mut ui = showing(page(four()));
    let (ask, _) = made_of(&ui.keys("w"));
    let why = "This note isn't in :noticed any more.";

    new_story_support::answer(&mut ui, ask, StoryAnswer::Failed(why.into()));

    assert_shows(&ui, &[why, "The export has no test"]);
    let asks = ui.looks_for(now()).map(|(_, at)| at);
    assert_eq!(asks, Some(Subject::Noticed));
}
