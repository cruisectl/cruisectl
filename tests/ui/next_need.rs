//! `gn`: from anywhere to what needs the user, one after the other.

use cruisectl::domain::{ItemRef, Snapshot, work_list};
use cruisectl::protocol::ToUi;

use super::detail_support::{body, show};
use super::lists::without_data;
use super::split_support::{LARGE, Split};
use super::support::*;
use super::way_back::{first, follow};

/// In the order of My work, as the data of the demo has it, and what the open page shows.
const NEEDS: [(&str, &str); 6] = [
    ("Nightly e2e failed on main", "Nightly e2e"),
    ("your review", "PAY-129"),
    ("your check", "PAY-142"),
    ("deploy to production waits", "Deploy production"),
    ("Jonas commented", "PAY-139"),
    ("unclear", "PAY-157"),
];

fn ui() -> Ui {
    let mut ui = Ui::showing(snapshot());
    ui.size = (120, 30);
    ui
}

fn without(gone: &str) -> Snapshot {
    let mut data = snapshot();
    let id = |item: &ItemRef| match item {
        ItemRef::Story(key) => key.0.clone(),
        other => format!("{other:?}"),
    };
    data.stories.retain(|story| story.key.0 != gone);
    data.prs
        .retain(|pr| pr.story.as_ref().is_none_or(|key| key.0 != gone));
    data.sessions.retain(|session| session.story.0 != gone);
    let left = work_list(&data).needs_you;
    assert!(left.iter().all(|need| id(&need.item) != gone));
    data
}

#[track_caller]
fn assert_at(ui: &Ui, at: usize) {
    let (reason, title) = NEEDS[at];
    let says = format!(" {} of 6 that need you: {reason}.", at + 1);
    assert!(ui.bottom().ends_with(&says), "{says}\n{}", ui.text());
    assert!(
        body(ui)[..6].join("\n").contains(title),
        "{title}\n{}",
        ui.text()
    );
}

#[test]
fn the_list_of_this_test_is_that_of_my_work() {
    let real = work_list(&snapshot()).needs_you;
    let real: Vec<_> = real.iter().map(|need| need.reason.as_str()).collect();
    assert_eq!(real, NEEDS.map(|(reason, _)| reason));
}

#[test]
fn gn_goes_through_all_that_needs_me() {
    let mut ui = ui();
    ui.keys("gb");
    for at in 0..NEEDS.len() {
        ui.keys("gn");
        assert_at(&ui, at);
    }
    ui.keys("gn");
    assert_at(&ui, 0);
    assert!(
        ui.bottom().starts_with(" Back at the first."),
        "{}",
        ui.bottom()
    );
}

#[test]
fn esc_leads_back_to_where_it_began() {
    let mut ui = ui();
    ui.keys("gb");
    let board = ui.lines()[..28].to_vec();
    ui.keys("gngngn");
    ui.key(ESC);
    assert_eq!(ui.lines()[..28], board);

    // Also to a story, and to those before it.
    let mut ui = first(snapshot());
    follow(&mut ui, 151);
    ui.keys("gngn");
    for story in [" PAY-151 ", " PAY-142 "] {
        ui.key(ESC);
        assert!(body(&ui)[0].starts_with(story), "{}", ui.text());
    }
}

#[test]
fn after_esc_it_begins_with_the_first_again() {
    let mut ui = ui();
    ui.keys("gngn");
    ui.key(ESC);
    ui.keys("gn");
    assert_at(&ui, 0);
    assert!(ui.bottom().starts_with(" 1 of "), "{}", ui.bottom());
}

#[test]
fn from_an_open_entry_it_goes_on_with_the_one_behind_it() {
    let mut ui = ui();
    ui.double_click("Token refresh");
    ui.keys("gn");
    assert_at(&ui, 2);
}

#[test]
fn from_a_page_that_isnt_in_the_list_it_begins_with_the_first() {
    let mut ui = ui();
    // Also if some entries were open before.
    ui.keys("gngn");
    ui.key(ESC);
    ui.double_click("Add rate limit");
    ui.keys("gn");
    assert_at(&ui, 0);
}

/// Such as after a review: the list is one shorter, and nothing may be passed over.
#[test]
fn what_is_settled_meanwhile_makes_no_gap() {
    let mut ui = ui();
    ui.keys("gngn");
    assert_at(&ui, 1);
    let mut data = snapshot();
    data.prs
        .retain(|pr| pr.story.as_ref().is_none_or(|key| key.0 != "PAY-129"));
    show(&mut ui, data);
    assert!(body(&ui)[0].contains("PAY-129"), "{}", ui.text());

    ui.keys("gn");

    let says = " 2 of 5 that need you: your check.";
    assert!(ui.bottom().ends_with(says), "{}", ui.text());
}

#[test]
fn whats_first_after_the_first_was_settled_is_new() {
    let mut ui = ui();
    ui.keys("gn");
    let mut data = snapshot();
    data.runs.clear();
    show(&mut ui, data);
    ui.keys("gn");
    assert!(ui.bottom().starts_with(" 1 of "), "{}", ui.text());
}

/// It was the last one. Then the first of the rest isn't new.
#[test]
fn behind_the_end_it_begins_again() {
    let mut ui = ui();
    for _ in 0..6 {
        ui.keys("gn");
    }
    assert_at(&ui, 5);
    show(&mut ui, without("PAY-157"));
    ui.keys("gn");
    let says = " 1 of 5 that need you: Nightly e2e failed on main.";
    assert!(ui.bottom().ends_with(says), "{}", ui.text());
}

/// Who looks something up in between goes on where they were.
#[test]
fn a_link_from_the_open_entry_doesnt_begin_anew() {
    let mut ui = ui();
    ui.keys("gngngn");
    follow(&mut ui, 151);
    ui.keys("gn");
    assert_at(&ui, 3);
    ui.key(ESC);
    assert!(ui.shows("Needs you  6"), "{}", ui.text());
}

#[test]
fn from_a_link_it_leads_back_to_the_only_entry() {
    let mut data = quiet();
    let stories = snapshot().stories.into_iter();
    let is_linked = |key: &str| ["PAY-142", "PAY-151"].contains(&key);
    data.stories = stories.filter(|story| is_linked(&story.key.0)).collect();
    data.columns = snapshot().columns;
    let needs = work_list(&data).needs_you;
    assert_eq!(needs.len(), 1, "{needs:?}");
    let mut ui = Ui::showing(data);
    ui.size = (120, 30);
    ui.keys("gn");
    assert!(body(&ui)[0].contains("PAY-142"), "{}", ui.text());
    follow(&mut ui, 151);
    ui.keys("gn");
    assert!(body(&ui)[0].contains("PAY-142"), "{}", ui.text());
}

/// Everything was read, and there is nothing to do.
fn quiet() -> Snapshot {
    Snapshot {
        works: Some(Vec::new()),
        ..without_data(snapshot())
    }
}

#[test]
fn it_says_when_nothing_or_nothing_else_needs_me() {
    let mut calm = Ui::showing(quiet());
    let before = calm.lines()[..20].to_vec();
    calm.keys("gn");
    assert_eq!(calm.bottom(), " Nothing needs you.");
    assert_eq!(calm.lines()[..20], before);

    let mut data = quiet();
    let story = snapshot()
        .stories
        .into_iter()
        .find(|x| x.key.0 == "PAY-157");
    data.stories = story.into_iter().collect();
    let mut one = Ui::showing(data);
    one.keys("gn");
    let says = " 1 of 1 that need you: unclear.";
    assert!(one.bottom().ends_with(says), "{}", one.text());
    one.keys("gn");
    assert_eq!(one.bottom(), " Nothing else needs you.");
    assert!(body(&one)[0].contains("PAY-157"), "{}", one.text());
}

/// What wasn't read may not be called nothing.
#[test]
fn it_never_says_nothing_about_what_it_hasnt_read() {
    let says = |change: &dyn Fn(&mut Snapshot)| {
        let mut data = quiet();
        change(&mut data);
        let mut ui = Ui::showing(data);
        ui.keys("gn");
        ui.bottom()
    };
    let loading = " What needs you isn't loaded yet. Try again in a moment.";
    assert_eq!(says(&|data| data.synced_at = None), loading);

    let missing = " Nothing that has loaded needs you. Some data is missing.";
    assert_eq!(says(&|data| data.works = None), missing);
    assert_eq!(says(&|data| data.repos[0].synced_at = None), missing);
    let trouble = |data: &mut Snapshot| data.problems.push("GitHub does not answer.".into());
    assert_eq!(says(&trouble), missing);

    let mut early = Ui::fresh();
    early.keys("gn");
    assert_eq!(early.bottom(), " What needs you isn't loaded yet.");
}

#[test]
fn the_cursor_of_my_work_goes_along() {
    let mut ui = ui();
    ui.keys("gngngn");
    ui.key(ESC);
    ui.key(ENTER);
    assert!(body(&ui)[0].contains("PAY-142"), "{}", ui.text());
}

#[test]
fn it_leaves_the_help_and_a_program() {
    let mut help = ui();
    help.keys("?");
    help.keys("gn");
    assert_at(&help, 0);

    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    split.ui.keys("gn");
    assert!(
        split.ui.shows("1 of 6 that need you"),
        "{}",
        split.ui.text()
    );
    split.ui.keys("gn");
    let text = split.ui.text();
    assert!(text.contains("2 of 6 that need you"), "{text}");
    assert!(text.contains("shell in alpha"), "{text}");
}

#[test]
fn another_account_begins_anew() {
    let of = |site: &str| {
        let mut data = snapshot();
        data.account = Some(super::accounts::account(site));
        ToUi::Snapshot(Box::new(data))
    };
    let mut ui = ui();
    ui.app.on_message(of("one.example"));
    ui.keys("gngn");
    ui.app.on_message(of("two.example"));
    ui.keys("gn");
    assert!(ui.bottom().starts_with(" 1 of "), "{}", ui.text());
}

#[test]
fn the_hints_after_g_and_the_menu_have_it() {
    let mut ui = Ui::showing(snapshot());
    ui.keys("g");
    assert!(
        ui.hints().starts_with(" n Next  w My work  b Board"),
        "{}",
        ui.hints()
    );
    ui.click("n Next");
    assert!(
        ui.bottom().contains("1 of 6 that need you"),
        "{}",
        ui.text()
    );
    ui.keys(" ");
    ui.keys("needs you");
    ui.key(ENTER);
    assert!(
        ui.bottom().contains("2 of 6 that need you"),
        "{}",
        ui.text()
    );
}
