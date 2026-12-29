//! `gn`: from anywhere to what needs the user, one after the other.

use cruisectl::domain::{ItemRef, MergeBlock, MergeState, Snapshot, StoryKey, WorkItem, work_list};
use cruisectl::protocol::ToUi;

use super::detail_support::{ago, body, person, session_in, show, title_of_page, with};
use super::lists::without_data;
use super::split_support::{LARGE, Split, with_shells};
use super::support::*;
use super::way_back::{first, follow, read};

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

fn remove_run(data: &mut Snapshot, at: usize) {
    let ItemRef::Run(id) = work_list(data).needs_you[at].item.clone() else {
        panic!("no run");
    };
    data.runs.retain(|run| run.id != id);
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
        ui.lines()[..8].join("\n").contains(title),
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
        assert!(title_of_page(&ui).starts_with(story), "{}", ui.text());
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

/// The third entry is the story where it began, too.
#[test]
fn esc_leads_back_to_a_story_that_needs_me_itself() {
    let mut ui = first(snapshot());
    follow(&mut ui, 151);
    ui.keys("gngngn");
    assert!(title_of_page(&ui).starts_with(" PAY-142 "), "{}", ui.text());
    for story in [" PAY-151 ", " PAY-142 "] {
        ui.key(ESC);
        assert!(title_of_page(&ui).starts_with(story), "{}", ui.text());
    }

    // Once round and one further. It is as it was left.
    let mut ui = self::ui();
    ui.keys("gl");
    ui.double_click("PAY-142");
    let first_tab = body(&ui)[..12].to_vec();
    ui.keys("2");
    let before = body(&ui)[..12].to_vec();
    assert_ne!(first_tab, before);
    ui.keys("gngngngngngn");
    assert_eq!(body(&ui)[..12], first_tab);
    ui.keys("gn");
    ui.key(ESC);
    assert_eq!(body(&ui)[..12], before);
}

/// The way through the entries ended with Esc.
#[test]
fn a_story_opened_by_hand_stays_below() {
    let mut ui = ui();
    ui.keys("gngngn");
    ui.key(ESC);
    ui.keys("gl");
    ui.double_click("PAY-142");
    ui.keys("gn");
    assert_at(&ui, 3);
    ui.key(ESC);
    assert!(title_of_page(&ui).starts_with(" PAY-142 "), "{}", ui.text());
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
    assert!(title_of_page(&ui).contains("PAY-129"), "{}", ui.text());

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

/// Such as with one sync: the open one, and one that was seen before it.
#[test]
fn what_is_settled_before_the_open_one_makes_no_gap_either() {
    let mut ui = ui();
    ui.keys("gngngn");
    let data = with(|data| {
        data.sessions.retain(|session| session.story.0 != "PAY-142");
        remove_run(data, 0);
    });
    show(&mut ui, data);
    ui.keys("gn");
    let says = " 2 of 4 that need you: deploy to production waits.";
    assert!(ui.bottom().ends_with(says), "{}", ui.text());
}

/// The oldest is first, and an answer of one's own makes it newer.
#[test]
fn an_entry_that_moves_back_in_the_list_makes_no_gap() {
    let mut ui = ui();
    ui.keys("gngngn");
    show(&mut ui, with(|data| session_in(data, 142).since = ago(0)));
    for says in [
        " 3 of 6 that need you: deploy to production waits.",
        " 4 of 6 that need you: Jonas commented.",
        " 6 of 6 that need you: unclear.",
        " Back at the first. 1 of 6 that need you: Nightly e2e failed on main.",
    ] {
        ui.keys("gn");
        assert_eq!(ui.bottom(), says, "{}", ui.text());
    }
}

/// Only Esc ends the way through them.
#[test]
fn after_a_page_that_closed_by_itself_it_goes_on() {
    let mut ui = ui();
    ui.keys("gngngngn");
    show(&mut ui, with(|data| remove_run(data, 3)));
    assert_eq!(ui.bottom(), " This run isn't there any more.");
    let mut other = ui;
    other.keys("gn");
    let says = " 4 of 5 that need you: Jonas commented.";
    assert!(other.bottom().ends_with(says), "{}", other.text());

    let mut ui = self::ui();
    ui.keys("gngngngn");
    show(&mut ui, with(|data| remove_run(data, 3)));
    ui.keys("gbgn");
    assert!(ui.bottom().starts_with(" 1 of 5 "), "{}", ui.text());
}

#[test]
fn a_page_opened_by_hand_after_that_ends_it() {
    let mut ui = ui();
    ui.keys("gngngngn");
    show(&mut ui, with(|data| remove_run(data, 3)));
    ui.double_click("Add rate limit");
    ui.key(ESC);
    ui.keys("gn");
    assert!(ui.bottom().starts_with(" 1 of 5 "), "{}", ui.text());
}

#[test]
fn an_entry_that_was_settled_and_comes_back_is_new() {
    let mut ui = ui();
    ui.keys("gngn");
    let data = with(|data| {
        let is_other = |key: &StoryKey| key.0 != "PAY-129";
        data.prs.retain(|pr| pr.story.as_ref().is_none_or(is_other));
    });
    show(&mut ui, data);
    ui.keys("gn");
    show(&mut ui, snapshot());
    ui.keys("gn");
    assert_at(&ui, 1);
}

/// The user is there already.
#[test]
fn an_entry_that_a_link_led_to_isnt_the_next() {
    let mut ui = ui();
    ui.keys("gngn");
    read(&mut ui, 129, &[142]);
    follow(&mut ui, 142);
    ui.keys("gn");
    assert_at(&ui, 3);
}

#[test]
fn a_new_round_leaves_out_the_open_entry() {
    let two = |minutes| {
        with(|data| {
            let is_one = |key: &StoryKey| ["PAY-129", "PAY-142"].contains(&&*key.0);
            data.stories.retain(|story| is_one(&story.key));
            data.prs.retain(|pr| pr.story.as_ref().is_some_and(is_one));
            data.runs.clear();
            session_in(data, 142).since = ago(minutes);
        })
    };
    let mut ui = Ui::showing(two(1));
    assert_eq!(work_list(&two(1)).needs_you.len(), 2);
    ui.keys("gngn");
    assert!(title_of_page(&ui).contains("PAY-142"), "{}", ui.text());
    // Now it is the first of both.
    show(&mut ui, two(60 * 24));
    ui.keys("gn");
    assert_eq!(ui.bottom(), " 2 of 2 that need you: your review.");
}

/// The list is open then, so there is nothing to close.
#[test]
fn esc_ends_the_round_on_the_list_too() {
    let mut ui = ui();
    ui.keys("gngngngn");
    show(&mut ui, with(|data| remove_run(data, 3)));
    ui.key(ESC);
    ui.keys("gn");
    assert!(ui.bottom().starts_with(" 1 of 5 "), "{}", ui.text());
}

#[test]
fn ctrl_o_to_another_screen_ends_the_round_too() {
    let mut ui = ui();
    ui.keys("gb");
    ui.keys("gngngngn");
    show(&mut ui, with(|data| remove_run(data, 3)));
    ui.ctrl('o');
    assert!(ui.lines()[0].contains("[My work"), "{}", ui.text());
    ui.keys("gn");
    assert!(ui.bottom().starts_with(" 1 of 5 "), "{}", ui.text());
}

/// An agent can be done with a story before Jira has told it.
#[test]
fn an_entry_that_cant_be_opened_is_named() {
    let hide = |data: &mut Snapshot| {
        data.stories.retain(|story| story.key.0 != "PAY-142");
        let is_other = |key: &StoryKey| key.0 != "PAY-142";
        data.prs.retain(|pr| pr.story.as_ref().is_none_or(is_other));
    };
    let mut among = Ui::showing(with(hide));
    among.size = (120, 30);
    among.keys("gngn");
    assert!(
        title_of_page(&among).contains("PAY-129"),
        "{}",
        among.text()
    );
    among.keys("gn");
    let says = " 3 of 6 that need you: your check. PAY-142 isn't there any more.";
    assert_eq!(among.bottom(), says);
    assert!(
        title_of_page(&among).contains("PAY-129"),
        "{}",
        among.text()
    );
    among.keys("gn");
    assert_at(&among, 3);

    // It is the first, and nothing is open.
    let mut first = Ui::showing(with(|data| {
        hide(data);
        data.runs.clear();
        let is_other = |key: &StoryKey| key.0 != "PAY-129";
        data.prs.retain(|pr| pr.story.as_ref().is_none_or(is_other));
    }));
    first.keys("gn");
    assert!(
        first.shows("PAY-142 isn't there any more."),
        "{}",
        first.text()
    );
    first.keys("gn");
    assert!(first.bottom().starts_with(" 2 of "), "{}", first.text());

    let mut data = quiet();
    let sessions = snapshot().sessions.into_iter();
    data.sessions = sessions.filter(|x| x.story.0 == "PAY-142").collect();
    let mut alone = Ui::showing(data.clone());
    alone.keys("gn");
    let says = " 1 of 1 that need you: your check. PAY-142 isn't there any more.";
    assert_eq!(alone.bottom(), says);
    alone.keys("gn");
    assert_eq!(alone.bottom(), says);

    data.synced_at = None;
    let mut early = Ui::showing(data);
    early.keys("gn");
    let says = " 1 of 1 that need you: your check. PAY-142 isn't loaded yet.";
    assert!(early.shows(says), "{}", early.text());
}

/// Both have the same page.
#[test]
fn two_pull_requests_of_one_story_take_turns() {
    let mut ui = Ui::showing(with(|data| {
        let me = data.me.clone();
        let is_it = |key: &StoryKey| key.0 == "PAY-129";
        data.stories.retain(|story| is_it(&story.key));
        data.stories[0].assignee = Some(person("Lena"));
        data.prs.retain(|pr| pr.story.as_ref().is_some_and(is_it));
        data.prs[0].author = me;
        let mut second = data.prs[0].clone();
        second.id.number = 999;
        data.prs.push(second);
        data.runs.clear();
        data.sessions.clear();
    }));
    for says in [" 1 of 2 ", " 2 of 2 ", " Back at the first. 1 of 2 "] {
        ui.keys("gn");
        assert!(ui.bottom().starts_with(says), "{says}\n{}", ui.text());
    }
}

/// It stands in the list as the pull request, and its page is the story.
#[test]
fn from_a_colleagues_story_with_my_pull_request_it_goes_on_behind_it() {
    let data = with(|data| {
        let me = data.me.clone();
        let is_it = |key: &StoryKey| key.0 == "PAY-129";
        let story = data.stories.iter_mut().find(|x| is_it(&x.key));
        story.expect("the story").assignee = Some(person("Lena"));
        let mut prs = data.prs.iter_mut();
        let pr = prs.find(|pr| pr.story.as_ref().is_some_and(is_it));
        let pr = pr.expect("its pull request");
        pr.author = me;
        pr.merge = MergeState::Blocked {
            by: vec![MergeBlock::Conflict],
            gaps: Vec::new(),
        };
    });
    let needs = work_list(&data).needs_you;
    let is_mine = |need: &WorkItem| matches!(need.item, ItemRef::Pr(_));
    let at = needs.iter().position(is_mine).expect("my pull request");
    let mut ui = Ui::showing(data);
    ui.size = (120, 30);
    ui.keys("gl");
    ui.double_click("PAY-129");
    ui.keys("gn");
    let says = format!(" {} of {} that need you", at + 2, needs.len());
    assert!(ui.bottom().starts_with(&says), "{says}\n{}", ui.text());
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
    read(&mut ui, 142, &[151]);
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
    let is_linked = |key: &str| ["PAY-157", "PAY-151"].contains(&key);
    data.stories = stories.filter(|story| is_linked(&story.key.0)).collect();
    let needs = work_list(&data).needs_you;
    assert_eq!(needs.len(), 1, "{needs:?}");
    let mut ui = Ui::showing(data);
    ui.size = (120, 30);
    ui.keys("gn");
    read(&mut ui, 157, &[151]);
    follow(&mut ui, 151);
    ui.keys("gn");
    assert!(title_of_page(&ui).contains("PAY-157"), "{}", ui.text());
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
    assert!(title_of_page(&one).contains("PAY-157"), "{}", one.text());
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
    assert!(title_of_page(&ui).contains("PAY-142"), "{}", ui.text());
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
    let of = |site: &str, change: &dyn Fn(&mut Snapshot)| {
        let mut data = with(change);
        data.account = Some(super::accounts::account(site));
        for session in &mut data.sessions {
            session.account.clone_from(&data.account);
        }
        ToUi::Snapshot(Box::new(data))
    };
    let mut ui = ui();
    ui.app.on_message(of("one.example", &|_| {}));
    ui.keys("gngn");
    ui.app.on_message(of("two.example", &|_| {}));
    ui.keys("gn");
    assert!(ui.bottom().starts_with(" 1 of "), "{}", ui.text());

    // Also if the last page closed by itself.
    ui.keys("gngngn");
    ui.app
        .on_message(of("two.example", &|data| remove_run(data, 3)));
    ui.app.on_message(of("three.example", &|_| {}));
    ui.keys("gn");
    assert!(ui.bottom().starts_with(" 1 of "), "{}", ui.text());
}

/// The run stays open, because GitHub is the same. What was seen before it has the key of
/// another story now.
#[test]
fn a_run_beside_the_agents_forgets_the_stories_of_another_account() {
    let of = |site: &str, minutes| {
        let mut data = with_shells(6);
        session_in(&mut data, 142).since = ago(minutes);
        data.account = Some(super::accounts::account(site));
        for session in &mut data.sessions {
            session.account.clone_from(&data.account);
        }
        ToUi::Snapshot(Box::new(data))
    };
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    split.ui.app.on_message(of("one.example", 35));
    split.ui.keys("gngngngn");
    assert!(split.ui.shows("4 of 6 "), "{}", split.ui.text());
    split.window("h");
    split.ui.app.on_message(of("two.example", 0));
    split.window("l");
    let mut shown = Vec::new();
    for _ in 0..3 {
        split.ui.keys("gn");
        shown.push(split.ui.shows("5 of 6 that need you: your check."));
    }
    assert!(shown.contains(&true), "{}", split.ui.text());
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
