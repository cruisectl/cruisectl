//! The words on the screens of a board with issues of GitHub. Nothing there may send the user
//! to Jira.

use crossterm::event::KeyCode;
use cruisectl::domain::*;
use uuid::Uuid;

use super::accounts::of;
use super::choosing::ways;
use super::detail_support::show;
use super::empty::never_synced;
use super::issues::{on_github, reading, says};
use super::lists::*;
use super::marks::{codex, mark, unclear, with_mark};
use super::posts_support::{SAVED, answer, asked, close, dropped, page, typed};
use super::split_support::{LARGE, Split, with_shells};
use super::support::*;
use super::terminal_support::{Running, with_shell};

/// Each stage of a comment that GitHub doesn't have, or has for other readers.
fn stages() -> [PostStage; 7] {
    let why = || "Try again.".to_string();
    [
        PostStage::Writing,
        PostStage::Sending,
        PostStage::Unclear,
        PostStage::Unknown(why()),
        PostStage::Missing,
        PostStage::Refused(why()),
        PostStage::Arrived,
    ]
}

fn with_posts(stages: &[PostStage]) -> Snapshot {
    let mut data = on_github(real_snapshot());
    let post = |(id, stage): (u128, &PostStage)| UnsentPost {
        id: Uuid::from_u128(id),
        key: StoryKey("shop/pay#155".into()),
        kind: PostKind::Comment,
        start: "It works offline.".into(),
        stage: stage.clone(),
        since: now(),
        is_on_disk: true,
    };
    data.posts = (1..).zip(stages).map(post).collect();
    data
}

fn names_only_github(ui: &Ui) {
    assert!(!ui.text().contains("Jira"), "{}", ui.text());
}

#[test]
fn no_screen_of_issues_names_jira() {
    let trouble = |s: &mut Snapshot| {
        s.synced_at = None;
        s.problems = vec!["GitHub can't be reached.".into()];
    };
    let mut early = without_data(on_github(real_snapshot()));
    trouble(&mut early);
    let mut alone = early.clone();
    alone.problems = vec![no_connection("GitHub")];
    for data in [on_github(real_snapshot()), early, alone] {
        for screen in [":board", ":backlog", ":work", ":agents", ":log"] {
            let mut ui = open(screen, data.clone());
            ui.size = (120, 60);
            names_only_github(&ui);
            ui.key(KeyCode::Char(' '));
            names_only_github(&ui);
        }
    }
}

#[test]
fn before_the_first_answer_the_screens_wait_for_github() {
    let mut data = without_data(on_github(real_snapshot()));
    data.synced_at = None;
    data.problems = vec!["Something is wrong.".into()];
    for screen in [":board", ":backlog", ":work"] {
        says(&open(screen, data.clone()), "No data from GitHub yet.");
    }
    data.problems = vec![no_connection("GitHub")];
    for screen in [":board", ":backlog", ":work"] {
        says(&open(screen, data.clone()), &no_connection("GitHub"));
    }
}

#[test]
fn a_comment_that_is_not_sent_yet_is_about_github() {
    let mut ui = open(":board", with_posts(&stages()));
    ui.size = (120, 60);
    names_only_github(&ui);
    ui.command(":unsent");
    names_only_github(&ui);
    assert_shows(
        &ui,
        &[
            "looking for it on GitHub",
            "unclear whether GitHub has",
            "GitHub refused it",
        ],
    );

    ui.key(ESC);
    ui.key(ENTER);
    ui.keys("2");
    assert_shows(&ui, &["looking for it on GitHub", "GitHub refused it"]);
    names_only_github(&ui);
}

#[test]
fn news_about_comments_name_github() {
    let missing = PostStage::Missing;
    let arrived = PostStage::Arrived;
    for (stages, text) in [
        (
            vec![missing.clone()],
            "1 comment or log entry isn't on GitHub yet.",
        ),
        (
            vec![missing.clone(); 2],
            "2 comments or log entries aren't on GitHub yet.",
        ),
        (
            vec![arrived.clone()],
            "GitHub has your comment, but check who sees it.",
        ),
        (
            vec![arrived.clone(); 2],
            "GitHub has 2 of your comments, but check who sees them.",
        ),
        (
            vec![missing, arrived],
            "Not on GitHub yet: 1. On GitHub, but check who sees it: 1.",
        ),
    ] {
        let ui = Ui::showing(with_posts(&stages));
        says(&ui, text);
    }

    let mut ui = Ui::showing(with_posts(&[]));
    ui.command(":unsent");
    says(&ui, "GitHub has all your comments.");
    let mut ui = Ui::showing(with_posts(&[PostStage::Sending]));
    ui.command(":unsent");
    ui.keys("1");
    says(&ui, "This is on its way to GitHub.");
}

#[test]
fn a_pause_of_github_shows_in_the_age() {
    let paused = |service: &str| {
        let mut data = on_github(real_snapshot());
        data.pauses = vec![Pause {
            service: service.into(),
            until: None,
            is_shortened: false,
        }];
        let mut ui = Ui::showing(data);
        ui.size = (160, 24);
        ui.shows("paused, synced")
    };
    assert!(paused("GitHub"));
    assert!(!paused("Jira"));
}

/// A comment on an issue, without its form yet, and the number of the question for it.
fn asked_for_form() -> (Ui, u64) {
    let mut ui = reading("shop/pay#155");
    let (ask, _) = asked(&ui.keys("c"));
    (ui, ask)
}

/// The form with a comment from before.
fn form(change: impl FnOnce(&mut PostPage)) -> Ui {
    let (mut ui, ask) = asked_for_form();
    let mut page = page(PostKind::Comment);
    page.id = Uuid::from_u128(1);
    page.key = StoryKey("shop/pay#155".into());
    page.is_kept = true;
    page.input.text = "It works offline.".into();
    change(&mut page);
    answer(&mut ui, ask, PostAnswer::Page(Box::new(page)));
    ui
}

#[test]
fn a_form_that_closes_says_whether_github_has_the_text() {
    says(&asked_for_form().0, "Asking GitHub...");

    let mut ui = form(|_| {});
    ui.keys("Yes. ");
    ui.ctrl('s');
    close(&mut ui);
    says(&ui, "This is still on its way to GitHub. See :unsent.");

    for (stages, text) in [
        (
            vec![],
            "This isn't here any more. GitHub has it, or it was thrown away.",
        ),
        (
            vec![PostStage::Sending],
            "This is still on its way to GitHub. See :unsent.",
        ),
    ] {
        let mut ui = form(|_| {});
        show(&mut ui, with_posts(&stages));
        close(&mut ui);
        says(&ui, text);
    }
}

#[test]
fn another_window_can_send_the_text_of_a_closed_form() {
    let mut ui = form(|_| {});
    ui.keys("Yes. ");
    let effects = close(&mut ui);
    assert!(typed(&effects).input.text.contains("Yes. "));
    let (ask, _) = asked(&effects);
    show(&mut ui, with_posts(&[PostStage::Sending]));
    let (id, moved) = (Uuid::from_u128(1), None);
    answer(
        &mut ui,
        ask,
        PostAnswer::Kept {
            id,
            version: SAVED,
            moved,
        },
    );
    says(&ui, "This is still on its way to GitHub. See :unsent.");
}

#[test]
fn throwing_a_text_away_says_what_github_may_have() {
    let mut ui = form(|page| page.may_be_there = true);
    ui.ctrl('x');
    says(&ui, "GitHub may have this already");
    show(&mut ui, with_posts(&[]));
    ui.keys("n");
    close(&mut ui);
    says(&ui, "GitHub has it, or it was thrown away.");
}

/// The engine asks whether that is meant, and another window sends the text meanwhile.
#[test]
fn a_no_to_throwing_a_text_away_says_where_it_is() {
    let mut ui = form(|_| {});
    show(&mut ui, with_posts(&[PostStage::Sending]));
    ui.ctrl('x');
    let (ask, request) = dropped(&ui.keys("y"));
    let question = "This text goes with it:\nThrow it away?".into();
    let yes = Box::new(request);
    answer(&mut ui, ask, PostAnswer::WouldLose { question, yes });
    ui.keys("n");
    says(&ui, "This is still on its way to GitHub. See :unsent.");
}

#[test]
fn a_lost_engine_leaves_open_whether_github_has_the_comment() {
    let mut ui = form(|_| {});
    ui.keys("Yes. ");
    ui.ctrl('s');
    ui.key(ESC);
    ui.app.on_disconnect();
    ui.app.on_message(same_version());
    says(&ui, "It's unclear whether GitHub has your comment.");
}

#[test]
fn another_account_on_github_is_not_called_one_of_jira() {
    let mut other = on_github(real_snapshot());
    other.account.as_mut().expect("an account").email = "lena".into();

    let mut ui = reading("shop/pay#155");
    show(&mut ui, other.clone());
    says(
        &ui,
        "The GitHub account changed, so the open story is closed.",
    );

    // In a pane beside the one with the focus.
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    let mut data = with_shells(6);
    data.service = StoryService::GitHub;
    data.account = on_github(real_snapshot()).account;
    for session in &mut data.sessions {
        session.account.clone_from(&data.account);
    }
    show(&mut split.ui, data.clone());
    split.list_beside('s');
    split.keys("/PAY-151");
    split.key(ENTER);
    split.keys("gs");
    split.window("k");
    assert!(split.ui.shows("1 Overview"), "{}", split.ui.text());
    data.account.clone_from(&other.account);
    show(&mut split.ui, data);
    says(
        &split.ui,
        "The GitHub account changed, so the open story is closed.",
    );

    let mut ui = Ui::probes();
    show(&mut ui, of("shop.example"));
    assert_eq!(ui.keys("L").len(), 1);
    show(&mut ui, other);
    ui.app.on_message(ways(1, &["Done", "Won't do"]));
    says(&ui, "The GitHub account changed, so nothing was changed.");
}

#[test]
fn a_terminal_sends_nobody_to_jira() {
    let mut open = Running::open("$ ", (100, 30));
    let data = Snapshot {
        service: StoryService::GitHub,
        ..with_shell()
    };
    show(&mut open.ui, data);
    open.ui.keys("u");
    says(
        &open.ui,
        "Go back to the list first to undo a change on GitHub.",
    );
}

#[test]
fn open_questions_are_asked_on_github() {
    for is_asked in [false, true] {
        let mark = StoryMark {
            is_asked,
            ..mark(unclear(), codex(), Holds::Yes)
        };
        let mut ui = open(":backlog", on_github(with_mark(real_snapshot(), 155, mark)));
        ui.size = (100, 60);
        ui.right_click("shop/pay#155");
        says(&ui, "Ask its open questions on GitHub");
        names_only_github(&ui);
        ui.key(ESC);
        go_to(&mut ui, "shop/pay#155");
        ui.key(ENTER);
        ui.keys("2");
        assert_eq!(ui.shows("asked on GitHub"), is_asked, "{}", ui.text());
        names_only_github(&ui);
    }
}

#[test]
fn a_story_that_can_not_come_says_what_is_wrong_with_github() {
    let mut data = on_github(never_synced());
    // The agents can answer before GitHub does.
    data.account = None;
    data.sessions = snapshot().sessions;
    for (problem, text) in [
        (
            no_connection("GitHub"),
            "No connection to GitHub yet. Try: cruisectl --demo",
        ),
        (
            "GitHub didn't answer in time.".into(),
            "PAY-151 isn't loaded yet. There is no data from GitHub so far.",
        ),
    ] {
        data.problems = vec![problem];
        let mut ui = open(":work", data.clone());
        ui.keys("/PAY-151");
        ui.key(ENTER);
        ui.key(ENTER);
        says(&ui, text);
    }
}

#[test]
fn an_issue_without_a_page_misses_the_connection_to_github() {
    let mut data = on_github(real_snapshot());
    data.account = None;
    let mut ui = open(":backlog", data);
    go_to(&mut ui, "shop/pay#155");
    ui.key(ENTER);
    assert_eq!(ui.keys("o"), []);
    says(&ui, "No connection to GitHub yet.");
}
