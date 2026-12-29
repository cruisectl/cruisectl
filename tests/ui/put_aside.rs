//! `:saved`, the list of work folders and commits of agents that were put aside.

use crossterm::event::{KeyCode, MouseEventKind};
use cruisectl::domain::put_aside::{
    AsideCommit, AsideEntry, AsideFiles, AsideId, AsideKind, AsideList, FirstOf, OnlyAside,
    UnreadAside,
};
use cruisectl::domain::{Content, Sha, Snapshot, Subject};
use cruisectl::protocol::{ToEngine, ToUi};
use cruisectl::ui::app::Effect;
use cruisectl::ui::{ScreenId, screens};
use jiff::SignedDuration;
use jiff::tz::{Offset, TimeZone};

use super::areas;
use super::lists::*;
use super::support::*;

const NOTHING: &str = "Nothing is put aside.";
const DAY: i64 = 24 * 60;

pub fn entry(kind: AsideKind, branch: &str, days: i64) -> AsideEntry {
    let since = ago(days * DAY);
    let folder = format!("{}~{}", since.as_millisecond(), branch.replace('/', "~"));
    AsideEntry {
        path: format!("/home/me/.local/share/cruisectl/trash/shop/pay/{folder}"),
        id: AsideId {
            repo: "shop/pay".into(),
            kind,
            folder,
        },
        branch: branch.into(),
        story: None,
        since,
        stays_until: (kind != AsideKind::LeftByAgent)
            .then(|| since + SignedDuration::from_hours(14 * 24)),
    }
}

/// One of each kind, the newest first.
pub fn three() -> AsideList {
    let folder = entry(AsideKind::WorkFolder, "feat/PAY-142-card-form", 3);
    let agent = entry(AsideKind::AgentGit, "fix/refund", 5);
    let left = entry(AsideKind::LeftByAgent, "docs/fees", 40);
    AsideList {
        entries: vec![
            AsideEntry {
                story: Some(story_key("PAY-142")),
                ..folder
            },
            agent,
            left,
        ],
        unread: Vec::new(),
    }
}

/// With what nobody could read.
pub fn all() -> AsideList {
    AsideList {
        unread: vec![UnreadAside {
            path: "/home/me/.local/share/cruisectl/trash/shop/old".into(),
            why: "Permission denied.".into(),
        }],
        ..three()
    }
}

pub fn first_of(total: usize) -> FirstOf<String> {
    FirstOf {
        first: vec!["src/card.rs".into()],
        total,
    }
}

pub fn commits(total: usize) -> FirstOf<AsideCommit> {
    let commit = AsideCommit {
        id: Sha("1f0c2ab".into()),
        title: "Add the card form".into(),
        date: None,
        is_amended: false,
    };
    FirstOf {
        first: vec![commit; total.min(1)],
        total,
    }
}

/// Nothing would be gone.
pub fn nothing() -> OnlyAside {
    let none = || FirstOf {
        first: Vec::new(),
        total: 0,
    };
    OnlyAside {
        own: commits(0),
        agent: commits(0),
        staged: none(),
        files: Some(AsideFiles {
            changed: none(),
            new: none(),
            ignored: none(),
        }),
        repos: none(),
        too_deep: none(),
    }
}

fn opened(data: Snapshot) -> Ui {
    open(":saved", data)
}

/// Answers whatever the screen asks next.
#[track_caller]
pub fn answer(ui: &mut Ui, about: &Subject, answer: Result<Content, &str>) {
    // Later than the last question, so that this one is due.
    let (ask, at) = ui.looks_for(now()).expect("a question");
    assert_eq!(at, *about);
    let answer = answer.map(Box::new).map_err(Into::into);
    ui.app.on_message(ToUi::Look { ask, at, answer });
    ui.buffer();
}

pub fn showing(list: AsideList) -> Ui {
    let mut ui = opened(real_snapshot());
    answer(&mut ui, &Subject::PutAside, Ok(Content::PutAside(list)));
    ui
}

/// The first of the three, with this in it.
pub fn looked(only: Result<OnlyAside, &str>) -> Ui {
    let list = three();
    let at = Subject::OnlyAside(list.entries[0].id.clone());
    let mut ui = showing(list);
    answer(
        &mut ui,
        &at,
        only.map(|only| Content::OnlyAside(Box::new(only))),
    );
    ui
}

/// What stands below the list, without the breaks of its lines.
pub fn below(ui: &Ui) -> String {
    let text = ui.text();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[track_caller]
pub fn assert_says(ui: &Ui, text: &str) {
    assert!(below(ui).contains(text), "no {text:?} in\n{}", ui.text());
}

#[test]
fn the_newest_is_first_with_its_story_and_how_long_it_stays() {
    let ui = showing(three());

    assert_order(&ui, &["PAY-142  feat", "fix/refund", "docs/fees"]);
    let row = cursor_row(&ui);
    let texts = ["PAY-142", "feat/PAY-142-card-form", "work folder", "3d"];
    for text in texts {
        assert!(row.contains(text), "no {text:?} in {row}");
    }
    insta::assert_snapshot!("put_aside_80x24", ui.text());
}

#[test]
fn a_large_window_names_the_repo_in_each_row() {
    let mut ui = showing(three());
    ui.size = (160, 45);
    ui.buffer();
    assert!(cursor_row(&ui).contains("  pay  "), "{}", ui.text());
}

#[test]
fn below_the_list_stands_what_it_is_and_where() {
    let mut ui = showing(three());

    assert_says(&ui, "feat/PAY-142-card-form in shop/pay");
    assert_says(&ui, "A whole work folder, put aside 3d ago.");
    assert_says(&ui, "/home/me/.local/share/cruisectl/trash/shop/pay/");

    go_to(&mut ui, "fix/refund");
    assert_says(&ui, "What an agent has committed, put aside 5d ago.");

    go_to(&mut ui, "docs/fees");
    assert_says(
        &ui,
        "What an agent has committed. Its work folder is gone. The last change was 40d ago.",
    );
}

/// The user must not take it for safe for longer than it is.
#[test]
fn how_long_it_stays_is_said_for_each_kind() {
    let stays = |entry: AsideEntry| {
        let list = AsideList {
            entries: vec![entry],
            unread: Vec::new(),
        };
        showing(list)
    };
    let until = ago(3 * DAY) + SignedDuration::from_hours(14 * 24);
    let day = TimeZone::UTC
        .to_datetime(until)
        .strftime("%-d %b")
        .to_string();

    let ui = stays(entry(AsideKind::WorkFolder, "a", 3));
    assert!(cursor_row(&ui).contains(&format!("until {day}")));
    assert_says(
        &ui,
        &format!(
            "It stays until {day} at least. After that, cruisectl deletes it when the engine \
             starts, unless something in it was changed since it was put aside."
        ),
    );

    let ui = stays(entry(AsideKind::WorkFolder, "a", 20));
    let row = cursor_row(&ui);
    assert!(row.contains("may go soon"), "{row}");
    assert!(row.contains('!'), "{row}");
    assert_says(
        &ui,
        "cruisectl may delete it the next time that the engine starts, unless something in it \
         was changed since it was put aside.",
    );

    for days in [3, 20] {
        let ui = stays(entry(AsideKind::AgentGit, "a", days));
        let row = cursor_row(&ui);
        assert!(row.contains("while needed"), "{row}");
        assert!(!row.contains('!'), "{row}");
        assert_says(&ui, "It stays while it has work that is nowhere else.");
    }

    let ui = stays(entry(AsideKind::LeftByAgent, "a", 20));
    let row = cursor_row(&ui);
    assert!(row.contains("stays"), "{row}");
    assert_says(&ui, "cruisectl never deletes it by itself.");
}

#[test]
fn the_day_is_that_of_the_user() {
    let list = || {
        let mut entry = entry(AsideKind::WorkFolder, "a", 3);
        entry.stays_until = Some("2030-12-31T23:30:00Z".parse().expect("a time"));
        AsideList {
            entries: vec![entry],
            unread: Vec::new(),
        }
    };
    assert!(cursor_row(&showing(list())).contains("until 31 Dec"));

    let zone = TimeZone::fixed(Offset::constant(1));
    let mut ui = open_in(zone, ":saved", real_snapshot());
    answer(&mut ui, &Subject::PutAside, Ok(Content::PutAside(list())));
    assert!(cursor_row(&ui).contains("until 1 Jan"));
}

#[test]
fn what_is_only_there_is_counted_for_the_one_under_the_cursor() {
    let ui = looked(Ok(OnlyAside {
        own: commits(2),
        agent: commits(1),
        staged: first_of(1),
        files: Some(AsideFiles {
            changed: first_of(3),
            new: first_of(1),
            ignored: first_of(250),
        }),
        ..nothing()
    }));

    assert_says(
        &ui,
        "Nowhere else, going by what was last loaded from GitHub: 2 commits, 1 commit of the \
         agent, 1 staged file, 3 changed files, 1 new file or folder, 250 ignored files or \
         folders.",
    );
    insta::assert_snapshot!("put_aside_looked_80x24", ui.text());
}

#[test]
fn it_says_when_nothing_is_only_there() {
    let ui = looked(Ok(nothing()));
    assert_says(
        &ui,
        "Nothing would be lost with it, going by what was last loaded from GitHub.",
    );
}

/// Else the user takes it for complete.
#[test]
fn what_nobody_looked_into_is_never_nothing() {
    let ui = looked(Ok(OnlyAside {
        files: None,
        repos: first_of(2),
        ..nothing()
    }));
    assert_says(
        &ui,
        "Nobody looked into 2 other repos in it, so its changed, new and ignored files aren't \
         counted.",
    );
    assert!(!below(&ui).contains("Nothing would be lost"));

    let ui = looked(Ok(OnlyAside {
        own: commits(1),
        files: None,
        too_deep: first_of(1),
        ..nothing()
    }));
    assert_says(&ui, "last loaded from GitHub: 1 commit.");
    assert_says(
        &ui,
        "Nobody looked into 1 folder that is very deep in it, so its changed, new and ignored \
         files aren't counted.",
    );

    let ui = looked(Ok(OnlyAside {
        files: None,
        ..nothing()
    }));
    assert_says(
        &ui,
        "Nobody looked at its files, so its changed, new and ignored files aren't counted.",
    );
    assert!(!below(&ui).contains("Nothing would be lost"));

    // Those that an agent has made are beside its commits, and its files were counted.
    let ui = looked(Ok(OnlyAside {
        repos: first_of(1),
        ..nothing()
    }));
    assert_says(&ui, "Nobody looked into 1 other repo in it.");
    assert!(!below(&ui).contains("counted"), "{}", ui.text());
    assert!(!below(&ui).contains("Nothing would be lost"));
}

/// As much as there can be.
fn everything() -> OnlyAside {
    OnlyAside {
        own: commits(12),
        agent: commits(11),
        staged: first_of(10),
        files: Some(AsideFiles {
            changed: first_of(33),
            new: first_of(12),
            ignored: first_of(250),
        }),
        repos: first_of(2),
        too_deep: first_of(3),
    }
}

const TOO_SMALL: &str = "The window is too small for the rest.";

#[test]
fn nothing_is_cut_off_as_long_as_the_window_has_room() {
    let mut ui = looked(Ok(everything()));
    for size in [(160, 45), (100, 30), (80, 45), (80, 24)] {
        ui.size = size;
        ui.buffer();
        assert_says(&ui, "250 ignored files or folders.");
        assert_says(&ui, "Nobody looked into 2 other repos in it.");
        assert!(!below(&ui).contains(TOO_SMALL), "{size:?}\n{}", ui.text());
    }
}

#[test]
fn what_nobody_looked_into_is_the_last_to_go_in_a_small_window() {
    let long = entry(AsideKind::WorkFolder, &"long-name-".repeat(30), 3);
    let at = Subject::OnlyAside(long.id.clone());
    let mut ui = showing(AsideList {
        entries: vec![long],
        unread: Vec::new(),
    });
    let only = Content::OnlyAside(Box::new(everything()));
    answer(&mut ui, &at, Ok(only));
    assert_says(&ui, TOO_SMALL);
    assert_says(&ui, "Nobody looked into 2 other repos in it.");
    assert_says(
        &ui,
        "Nobody looked into 3 folders that are very deep in it.",
    );
}

/// Later looks fail, first at the list and then at the entry, or the other way round.
#[test]
fn an_old_answer_stays_and_says_that_it_is_old() {
    let mut ui = looked(Ok(everything()));
    ui.size = (80, 45);
    let later = now() + SignedDuration::from_secs(60);
    for _ in 0..2 {
        let (ask, at) = ui.looks_for(later).expect("a question");
        let why = match at {
            Subject::PutAside => "The list can't be read.",
            _ => "The entry can't be read.",
        };
        let answer = Err(why.into());
        ui.app.on_message(ToUi::Look { ask, at, answer });
    }
    ui.buffer();
    let text = below(&ui);
    for why in ["The list can't be read.", "The entry can't be read."] {
        let start = text.split(why).next().expect("a start");
        assert!(text.contains(why), "no {why:?} in\n{}", ui.text());
        assert!(start.contains("! This is from"), "{}", ui.text());
    }
    assert_eq!(text.matches("! This is from").count(), 2, "{}", ui.text());
    assert_says(&ui, "Nobody looked into 2 other repos in it.");
    assert_shows(&ui, &["fix/refund"]);
}

/// Names that are no text can look the same.
#[test]
fn two_unread_ones_with_the_same_name_are_two_rows() {
    let twin = |why: &str| UnreadAside {
        path: "/data/trash/shop/odd".into(),
        why: why.into(),
    };
    let mut ui = showing(AsideList {
        unread: vec![twin("First reason."), twin("Second reason.")],
        ..three()
    });
    ui.keys("gg");
    let first = below(&ui);
    ui.keys("j");
    let second = below(&ui);
    ui.keys("j");
    let third = cursor_row(&ui);
    let cursors = ui.text().matches('❯').count();

    assert!(first.contains("First reason.") && !first.contains("Second"));
    assert!(second.contains("Second reason.") && !second.contains("First"));
    assert!(third.contains("PAY-142"), "{third}");
    assert_eq!(cursors, 1, "{}", ui.text());
}

#[test]
fn until_the_answer_comes_it_says_that_it_looks() {
    let ui = showing(three());
    assert_says(&ui, "Looking at what is nowhere else...");
}

#[test]
fn a_look_that_fails_says_why_and_the_list_stays() {
    let ui = looked(Err("Git can't read it."));
    assert_says(&ui, "! Git can't read it.");
    assert_shows(&ui, &["fix/refund"]);
}

/// Each look is work for Git, and a folder can be large.
#[test]
fn only_the_one_under_the_cursor_is_looked_into() {
    let list = three();
    let second = Subject::OnlyAside(list.entries[1].id.clone());
    let mut ui = looked(Ok(nothing()));
    assert_eq!(ui.looks_for(now()), None);

    ui.keys("j");
    let (_, at) = ui.looks_for(now()).expect("a question");

    assert_eq!(at, second);
}

#[test]
fn what_could_not_be_read_comes_first_with_its_reason() {
    let mut ui = showing(all());
    assert_order(
        &ui,
        &[
            "Could not be read",
            "trash/shop/old",
            "Put aside",
            "PAY-142",
        ],
    );
    insta::assert_snapshot!("put_aside_unread_80x24", ui.text());

    go_to(&mut ui, "trash/shop/old");

    assert_says(&ui, "/home/me/.local/share/cruisectl/trash/shop/old");
    assert_says(&ui, "Permission denied.");
    assert_says(&ui, "So nobody knows whether work is in it.");
    assert_eq!(ui.looks_for(now()), None);
}

#[test]
fn without_anything_it_says_so_but_not_if_something_could_not_be_read() {
    assert_says(&showing(AsideList::default()), NOTHING);

    let unread = AsideList {
        entries: Vec::new(),
        ..all()
    };
    let ui = showing(unread);
    assert!(!below(&ui).contains(NOTHING), "{}", ui.text());
    assert_shows(&ui, &["trash/shop/old"]);
}

#[test]
fn before_the_list_is_there_nothing_looks_empty() {
    let mut ui = opened(real_snapshot());
    ui.looks_for(now());
    assert_says(&ui, "Loading...");
    assert!(!below(&ui).contains(NOTHING), "{}", ui.text());

    let mut ui = opened(real_snapshot());
    answer(&mut ui, &Subject::PutAside, Err("The disk is gone."));
    assert_says(&ui, "! The disk is gone.");
    assert!(!below(&ui).contains(NOTHING), "{}", ui.text());
}

/// It is on this computer, and GitHub has nothing to do with it.
#[test]
fn reading_it_again_does_not_name_github() {
    let mut ui = opened(real_snapshot());
    answer(&mut ui, &Subject::PutAside, Err("The disk is gone."));

    let effects = ui.keys("R");

    assert!(effects.contains(&Effect::Send(ToEngine::Sync)));
    assert_says(&ui, "Reading the saved work again.");
}

#[test]
fn the_demo_asks_for_nothing_and_says_why() {
    let mut ui = opened(Snapshot {
        demo: true,
        ..real_snapshot()
    });
    assert_eq!(ui.looks_for(now()), None);
    assert_says(&ui, "The demo puts nothing aside.");
}

#[test]
fn a_filter_finds_the_branch_the_story_and_the_repo() {
    for (filter, found) in [
        ("refund", "fix/refund"),
        ("pay-142", "feat/PAY-142"),
        ("shop/pay", "docs/fees"),
        ("shop/old", "trash/shop/old"),
    ] {
        let mut ui = showing(all());
        ui.keys("/");
        ui.keys(filter);
        ui.key(ENTER);
        assert!(ui.shows(found), "{filter}\n{}", ui.text());
    }
    let mut ui = showing(all());
    ui.keys("/refund");
    ui.key(ENTER);
    assert!(!ui.shows("docs/fees"), "{}", ui.text());
}

#[test]
fn a_click_chooses_a_row() {
    let mut ui = showing(all());
    ui.click("docs/fees");
    assert!(cursor_row(&ui).contains("docs/fees"), "{}", ui.text());
    ui.click("trash/shop/old");
    assert!(cursor_row(&ui).contains("shop/old"), "{}", ui.text());
}

/// The names come from a folder that anybody can have changed.
#[test]
fn a_name_can_not_control_the_terminal() {
    // The last one is an invisible letter, which would otherwise get to the terminal
    // everywhere.
    let odd = "a\u{1b}[31mred\u{e0041}\u{202e}";
    let list = AsideList {
        entries: vec![AsideEntry {
            path: odd.into(),
            story: Some(story_key(odd)),
            id: AsideId {
                repo: odd.into(),
                ..entry(AsideKind::WorkFolder, "a", 1).id
            },
            ..entry(AsideKind::WorkFolder, odd, 1)
        }],
        unread: vec![UnreadAside {
            path: odd.into(),
            why: odd.into(),
        }],
    };
    let mut ui = showing(list);
    for _ in 0..2 {
        let text = ui.text();
        assert!(text.contains("red"), "{text}");
        assert!(
            !text.contains(['\u{1b}', '\u{202e}', '\u{e0041}']),
            "{text}"
        );
        ui.key(KeyCode::Down);
    }
}

#[test]
fn a_small_window_keeps_the_list_and_says_that_the_rest_is_missing() {
    let mut pages = screens::all().into_iter();
    let page = pages.find(|page| page.id == ScreenId::PutAside);
    let page = page.expect("the screen");

    let (shown, _) = areas::draw(&page, &real_snapshot(), (60, 8));

    let shown = lines(&shown).join("\n");
    for text in ["shop/old", "feat/PAY", "The window is too small"] {
        assert!(shown.contains(text), "no {text:?} in\n{shown}");
    }
}

/// Else the rows jump whenever the cursor moves or an answer comes.
#[test]
fn the_list_keeps_its_height() {
    let before = showing(three());
    let after = looked(Ok(OnlyAside {
        own: commits(2),
        files: None,
        repos: first_of(1),
        ..nothing()
    }));
    let place = |ui: &Ui| line_of(ui, "feat/PAY-142-card-form in shop/pay");
    assert_eq!(place(&before), place(&after));

    let mut moved = showing(three());
    go_to(&mut moved, "docs/fees");
    assert_eq!(place(&before), line_of(&moved, "docs/fees in shop/pay"));
}

/// What the menu says about the next match.
fn menu(ui: &mut Ui) -> String {
    ui.key(KeyCode::Char(' '));
    ui.keys("next match");
    let text = below(ui);
    assert!(text.contains("Next match"), "{}", ui.text());
    ui.key(ESC);
    text
}

#[test]
fn with_a_filter_n_goes_on_and_esc_clears_it() {
    let mut ui = showing(three());
    assert!(!ui.shows("Clear the filter"), "{}", ui.text());
    assert!(menu(&mut ui).contains("search for something first"));
    ui.keys("/shop");
    ui.key(ENTER);
    let first = cursor_row(&ui);

    assert_shows(&ui, &["Clear the filter"]);
    assert!(!menu(&mut ui).contains("search for something first"));
    ui.keys("n");

    assert_ne!(cursor_row(&ui), first);
    ui.keys("/refund");
    ui.key(ENTER);
    assert!(!ui.shows("docs/fees"), "{}", ui.text());
    ui.key(ESC);
    assert_shows(&ui, &["docs/fees"]);
}

#[test]
fn a_key_without_a_use_says_so() {
    let mut ui = showing(all());
    ui.key(ENTER);
    assert_says(&ui, "There is nothing to open here");
}

/// Else the user reads what would be lost with another one.
#[test]
fn after_the_wheel_the_text_is_about_the_row_with_the_cursor() {
    let mut list = three();
    let more = (0..40).map(|n| entry(AsideKind::AgentGit, &format!("fix/n{n}"), 41 + n));
    list.entries.extend(more);
    let mut ui = showing(list);
    let place = ui.place_of("fix/refund");
    for _ in 0..8 {
        ui.mouse(MouseEventKind::ScrollDown, place);
        // One frame only: the next one would be right in any case.
        let frame = lines(&ui.buffer());
        let row = frame.iter().find(|line| line.contains('❯'));
        let mut words = row.expect("a cursor").split_whitespace();
        let branch = words.find(|word| word.contains('/')).expect("a branch");
        let name = format!("{branch} in shop/pay");
        assert!(frame.iter().any(|line| line.contains(&name)), "{frame:#?}");
    }
}

#[test]
fn a_small_window_shows_a_long_name_whole_or_marks_it_as_cut() {
    let shown = |times, only| {
        let long = entry(AsideKind::WorkFolder, &"long-name-".repeat(times), 3);
        let at = Subject::OnlyAside(long.id.clone());
        let mut ui = showing(AsideList {
            entries: vec![long],
            unread: Vec::new(),
        });
        answer(&mut ui, &at, Ok(Content::OnlyAside(Box::new(only))));
        assert_says(&ui, TOO_SMALL);
        ui
    };
    let ends = |ui: &Ui| {
        let text = below(ui);
        let (_, text) = text.split_once("Put aside 1").expect("the list");
        text.matches("in shop/pay").count()
    };

    let ui = shown(80, everything());
    assert_eq!(ends(&ui), 0, "{}", ui.text());
    assert!(ui.lines().iter().any(|line| {
        line.trim_start().starts_with("long-name-") && line.trim_end().ends_with('…')
    }));

    let ui = shown(40, nothing());
    assert_order(&ui, &["in shop/pay", "Nothing would be lost"]);
}
