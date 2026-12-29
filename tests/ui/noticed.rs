//! `:noticed`, the list of what agents noticed outside of their stories.

use crossterm::event::KeyCode;
use cruisectl::domain::noticed::{
    Claims, InCommit, Noticed, NoticedGap, NoticedId, NoticedPage, NoticedPart, NoticedPutAway,
    Origin,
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
use super::signs::{in_colors, look_of, on_white};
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
    // Nobody knows whether some of it is gone.
    let asks = ui.looks_for(now()).map(|(_, at)| at);
    assert_eq!(asks, Some(Subject::Noticed));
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
fn a_note_of_a_work_without_a_story_opens_none() {
    let mut all = step(1, PAY, &json!([one(REFUND, None)]));
    all[0].from.story = story_key("tidy:3f2a9c0b");
    let mut ui = showing(page(all));
    assert!(ui.shows("From tidy:3f2a9c0b in shop/pay"), "{}", ui.text());

    ui.key(KeyCode::Enter);

    let why = "The agent worked on no story here, but on tidy:3f2a9c0b.";
    assert!(ui.shows(why), "{}", ui.text());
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

/// Such as `Mistake number 3`, all about the same file.
fn mistake(nth: u8) -> Vec<Noticed> {
    let what = format!("Mistake number {nth}");
    let all = json!([one(&what, Some("src/pay/refund.rs"))]);
    step(nth.into(), PAY, &all)
}

/// The engine has another list now.
fn read_again(ui: &mut Ui, page: NoticedPage) {
    let later = now() + jiff::SignedDuration::from_secs(30);
    let (ask, at) = ui.looks_for(later).expect("a question");
    let answer = Ok(Box::new(Content::Noticed(Box::new(page))));
    ui.app.on_message(ToUi::Look { ask, at, answer });
}

/// The newest one came after the group was opened, so the user has not seen it.
#[test]
fn a_question_about_many_names_all_of_them() {
    let mut ui = showing(page((1..=8).flat_map(mistake).collect()));
    ui.size = (80, 40);
    ui.key(KeyCode::Enter);
    read_again(&mut ui, page((1..=9).flat_map(mistake).collect()));

    ui.keys("x");

    let named: Vec<_> = (1..=9)
        .map(|nth| format!("- Mistake number {nth}"))
        .collect();
    let named: Vec<_> = named.iter().map(String::as_str).collect();
    assert_order(&ui, &named);
    assert_shows(&ui, &["Delete these 9 notes?"]);
    assert_eq!(put_away(&ui.keys("y")).noticed.len(), 9);
}

/// Else a new one could go without a word about it.
#[test]
fn a_yes_counts_only_once_the_last_one_was_on_the_screen() {
    let mut ui = showing(page((1..=30).flat_map(mistake).collect()));
    ui.keys("x");
    assert!(!ui.shows("Mistake number 30"), "{}", ui.text());

    assert_eq!(ui.keys("y"), []);

    for _ in 0..30 {
        ui.keys("j");
    }
    assert!(ui.shows("- Mistake number 30"), "{}", ui.text());
    assert_eq!(put_away(&ui.keys("y")).noticed.len(), 30);
}

#[test]
fn the_story_is_offered_once() {
    let mut ui = showing(page(four()));
    ui.size = (160, 40);
    go_to(&mut ui, "The export has no test");
    let hints = ui.hints();
    assert_eq!(hints.matches("Open story").count(), 1, "{hints}");

    ui.right_click("The export has no test");

    let menu = ui.text();
    assert!(menu.contains("Put away (x)"), "{menu}");
    assert_eq!(menu.matches("Open story").count(), 1, "{menu}");
}

#[test]
fn if_the_engine_stops_nobody_knows_what_became_of_a_note() {
    let mut ui = showing(page(four()));
    ui.keys("x");
    ui.keys("y");

    ui.app.on_disconnect();

    let text = "The engine stopped before it answered, so the notes may still be there. Look";
    assert_shows(&ui, &[text, "at :noticed again."]);
    ui.app.on_message(same_version());
    ui.app.on_message(ToUi::Snapshot(Box::new(real_snapshot())));
    let asks = ui.looks_for(now()).map(|(_, at)| at);
    assert_eq!(asks, Some(Subject::Noticed));
}

#[test]
fn a_list_that_could_not_be_read_is_not_on_github() {
    let mut ui = opened();
    answer(&mut ui, Err("The disk didn't answer."));

    ui.keys("R");

    assert!(ui.shows("Reading the notes again."), "{}", ui.text());
    assert!(!ui.shows("GitHub again"), "{}", ui.text());
    let asks = ui.looks_for(now()).map(|(_, at)| at);
    assert_eq!(asks, Some(Subject::Noticed));
}

/// The age gets longer while the list stays the same, and may need one more row.
#[test]
fn an_older_note_still_fits_the_window() {
    for length in 40..70 {
        let repo = format!("shop/{}", "p".repeat(length));
        let mut all = step(1, &repo, &json!([{ "what": REFUND }]));
        all[0].from.at = ago(9 * 60);
        let ui = showing(page(all));
        for hours in [0, 1, 100 * 24] {
            let later = now() + jiff::SignedDuration::from_hours(hours);
            let text = lines(&ui.buffer_at(later)).join("\n");
            assert!(!text.contains("too small"), "{length}\n{text}");
        }
    }
}

#[test]
fn another_width_needs_other_rows() {
    let all = json!([{ "what": REFUND, "why": "word ".repeat(60) }]);
    let mut ui = opened();
    ui.size = (300, 24);
    answer(&mut ui, Ok(page(step(1, PAY, &all))));
    ui.size = (80, 24);

    assert!(!ui.shows("too small"), "{}", ui.text());
    assert!(ui.shows("From PAY-142"), "{}", ui.text());
}

/// Else it would open by itself once its first note is gone.
#[test]
fn a_closed_group_stays_closed() {
    let mut ui = showing(page(four()));
    go_to(&mut ui, REFUND);
    ui.key(KeyCode::Enter);
    ui.key(KeyCode::Enter);

    read_again(&mut ui, page(four().split_off(1)));

    assert_shows(&ui, &["2 alike"]);
    assert!(!ui.shows("Refunds have no test"), "{}", ui.text());
}

/// An agent, or a repo, could turn the words of the list around.
#[test]
fn no_text_in_the_list_can_control_the_terminal() {
    const TURNS: &str = "\u{202e}";
    let text = serde_json::to_string(&four()).expect("json");
    let mut text = text.replace("shop/pay", &format!("shop/{TURNS}pay"));
    for what in [REFUND, "A refund of", "Refunds have", "The export"] {
        text = text.replace(what, &format!("{TURNS}{what}"));
    }
    let all: Vec<Noticed> = serde_json::from_str(&text).expect("json");
    let mut gaps = [gap(1, Some(2))];
    gaps[0].from.story = story_key(&format!("PAY-{TURNS}142"));
    let problem = format!("It is {TURNS}damaged.");
    let mut ui = showing(NoticedPage::new(all, &gaps, vec![problem]));
    ui.size = (80, 40);
    go_to(&mut ui, REFUND);
    ui.key(KeyCode::Enter);

    let there = [
        "PAY-142: 2 more notes",
        "It is damaged.",
        "The export has no test",
        PAY,
        "Refunds have no test",
    ];
    assert_shows(&ui, &there);
    assert!(!ui.text().contains(TURNS), "{}", ui.text());
}

#[test]
fn what_is_missing_has_the_color_of_a_warning() {
    let page = NoticedPage::new(four(), &[gap(1, Some(2))], vec!["It is damaged.".into()]);
    let mut ui = in_colors(showing(page));
    // The chosen row has colors of its own.
    go_to(&mut ui, "The export has no test");

    for text in ["! PAY-142: 2 more notes", "! It is damaged."] {
        assert_eq!(look_of(&ui, text).0, on_white().warning().fg, "{text}");
    }
}

#[test]
fn a_single_older_note_is_counted_too() {
    for (older, text) in [
        (1, "1 older note isn't here. Put others away to see it."),
        (2, "2 older notes aren't here. Put others away to see them."),
    ] {
        let ui = showing(NoticedPage {
            older,
            ..page(four())
        });
        assert!(ui.shows(text), "{}", ui.text());
    }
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

/// The engine opens a draft of the note that the user wrote before.
#[test]
fn a_draft_of_a_note_is_not_thrown_away_without_a_question() {
    let kept = || {
        let mut ui = showing(page(four()));
        let (ask, _) = made_of(&ui.keys("w"));
        let mut filled = new_story_support::page();
        filled.input.title = "Round refunds to the cent".into();
        filled.is_kept = true;
        new_story_support::answer(&mut ui, ask, StoryAnswer::Page(Box::new(filled)));
        ui.buffer();
        ui
    };

    let mut ui = kept();
    let effects = format!("{:?}", ui.key(KeyCode::Esc));
    assert!(!effects.contains("Drop"), "{effects}");
    assert!(!ui.shows("New story"), "{}", ui.text());

    let mut ui = kept();
    assert_eq!(ui.ctrl('x'), []);
    assert!(ui.shows("Throw this story away?"), "{}", ui.text());
}

fn form_of_a_note() -> (Ui, NoticedPart) {
    let mut ui = showing(page(four()));
    let (ask, _) = made_of(&ui.keys("w"));
    let part = NoticedPart {
        notes: vec![id(1)],
        stories: vec![story_key("PAY-142")],
    };
    let mut filled = new_story_support::page();
    filled.noticed = Some(part.clone());
    new_story_support::answer(&mut ui, ask, StoryAnswer::Page(Box::new(filled)));
    ui.buffer();
    (ui, part)
}

/// The text of the editor can be all that is left of the form.
#[test]
fn the_editor_gets_the_notes_that_its_text_is_about() {
    let (mut ui, part) = form_of_a_note();
    ui.key(KeyCode::Tab);

    let effects = ui.key(KeyCode::Enter);

    let [Effect::Edit(about)] = &effects[..] else {
        panic!("only the editor, not {effects:?}")
    };
    assert_eq!(about.noticed, Some(part));
}

/// An engine that was exchanged meanwhile doesn't know the draft any more.
#[test]
fn what_is_typed_goes_with_the_notes_that_it_is_about() {
    let (mut ui, part) = form_of_a_note();
    ui.keys("Round refunds");

    let (_, request) = new_story_support::asked(&ui.key(KeyCode::Esc));

    let StoryRequest::Keep { typing, .. } = request else {
        panic!("it is kept, not {request:?}")
    };
    assert_eq!(typing.noticed, Some(part));
}
