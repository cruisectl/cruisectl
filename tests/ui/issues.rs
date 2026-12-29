//! A board with issues of GitHub. What can't be done with them yet isn't offered, and
//! whoever tries it learns why.

use crossterm::event::KeyCode;
use cruisectl::domain::report::ReportOf;
use cruisectl::domain::{
    Action, BoardId, BoardKind, IssueParts, ItemRef, JiraAccount, Person, Pr, Readiness, Snapshot,
    StoryKey, StoryService, Subject, no_connection,
};
use cruisectl::protocol::{ActionOutcome, ToEngine, ToUi};
use cruisectl::ui::app::Effect;

use super::detail_support::{detail, pr, show};
use super::dragging::carry;
use super::giving_comments::{review, with_work};
use super::kanban::kanban;
use super::lists::*;
use super::signs::{in_colors, look_of, on_white};
use super::split_support::UP;
use super::starting::offers_agent;
use super::support::*;
use super::terminal_support::{Running, with_shell};
use super::works_support::queue;

const NO_PLAN: &str = "cruisectl can't change the order or the sprint of issues yet. Change it on \
                       GitHub.";
const NO_REVIEW: &str = "cruisectl can't move an issue with its pull request yet. Move it on the \
                         board.";
const NO_EDIT: &str = "cruisectl can't edit issues yet. Edit this one on GitHub.";
const NO_NEW: &str = "cruisectl can't create issues yet. Create it on GitHub.";
const NO_SPRINTS: &str = "cruisectl can't change sprints of GitHub. Change them on GitHub.";
const NO_TIME: &str = "GitHub can't log time on an issue. Write a comment instead.";
const NO_AGENTS: &str = "cruisectl can't start agents for issues yet.";

/// The key of an issue for that of a story.
fn issue(key: &StoryKey) -> StoryKey {
    StoryKey(key.0.replace("PAY-", "shop/pay#"))
}

/// The same data as if its stories came from GitHub.
pub fn on_github(mut data: Snapshot) -> Snapshot {
    for story in &mut data.stories {
        story.key = issue(&story.key);
        story.epic = story.epic.as_ref().map(issue);
        story.on_github = Some(Box::new(IssueParts::default()));
    }
    for pr in &mut data.prs {
        pr.story = pr.story.as_ref().map(issue);
        pr.also = pr.also.iter().map(issue).collect();
    }
    Snapshot {
        service: StoryService::GitHub,
        account: Some(JiraAccount {
            site: "github.com".into(),
            email: "alex".into(),
            board: BoardId::of_issues(Some("shop/7")),
        }),
        sessions: Vec::new(),
        ..data
    }
}

fn board() -> Ui {
    let mut ui = open(":board", on_github(real_snapshot()));
    ui.size = (160, 45);
    ui
}

fn backlog() -> Ui {
    let mut ui = open(":backlog", on_github(real_snapshot()));
    ui.size = (100, 30);
    ui
}

/// Nobody can ask GitHub for one sprint of a Project, so the question would fail.
#[test]
fn a_report_and_slides_of_issues_are_about_the_last_days() {
    for command in [":report", ":demo"] {
        let mut ui = open(command, on_github(real_snapshot()));
        let Some((_, Subject::Report(of) | Subject::Slides(of))) = ui.looks_for(now()) else {
            panic!("no question");
        };
        assert!(matches!(of, ReportOf::Days(_)), "{command}: {of:?}");
    }
}

/// With the details of this issue open.
pub fn reading(key: &str) -> Ui {
    let mut ui = backlog();
    go_to(&mut ui, key);
    ui.key(ENTER);
    ui
}

pub fn says(ui: &Ui, why: &str) {
    assert!(ui.text().contains(why), "{why}\n{}", ui.text());
}

#[test]
fn what_can_not_be_done_with_an_issue_says_so() {
    let everywhere: &[(&str, &str)] = &[
        ("J", NO_PLAN),
        ("K", NO_PLAN),
        ("M", NO_PLAN),
        ("b", NO_PLAN),
        ("e", NO_EDIT),
        ("w", NO_NEW),
        ("B", NO_SPRINTS),
        ("T", NO_TIME),
        ("s", NO_AGENTS),
    ];
    for (open, keys) in [
        (board as fn() -> Ui, everywhere),
        (backlog, everywhere),
        (|| reading("shop/pay#155"), &everywhere[4..]),
    ] {
        for (key, why) in keys {
            let mut ui = open();
            assert_eq!(ui.keys(key), [], "{key}");
            says(&ui, why);
        }
    }
    for (command, why) in [
        (":new", NO_NEW),
        (":sprint create", NO_SPRINTS),
        (":sprint start", NO_SPRINTS),
        (":sprint close", NO_SPRINTS),
        (":log-time", NO_TIME),
        (":improve", NO_EDIT),
        (":improve shorter", NO_EDIT),
        (":ai", NO_NEW),
        (":ai Pay by invoice", NO_NEW),
    ] {
        let mut ui = board();
        assert_eq!(ui.command(command), [], "{command}");
        says(&ui, why);
    }
}

#[test]
fn no_hint_offers_it() {
    for open in [board as fn() -> Ui, backlog, || reading("shop/pay#155")] {
        let mut ui = open();
        ui.size = (300, 45);
        for name in [
            "Edit", "New", "Sprints", "Log time", "agent", "Rank", "sprint",
        ] {
            assert!(!ui.hints().contains(name), "{name}: {}", ui.hints());
        }
        assert!(ui.hints().contains("Comment"), "{}", ui.hints());
    }
}

#[test]
fn a_right_click_does_not_offer_it() {
    for mut ui in [board(), backlog()] {
        ui.right_click("shop/pay#155");
        assert_shows(&ui, &["shop/pay#155", "Comment", "Check if it's ready"]);
        for name in [
            "Edit",
            "Log time",
            "agent",
            "Rewrite",
            "Move to a sprint",
            "(b)",
            ":improve",
        ] {
            assert!(!ui.text().contains(name), "{name}\n{}", ui.text());
        }
    }
}

/// The status that this issue shall get, if that is all that was sent.
fn sent_to(sent: &[Effect]) -> Option<(&str, &str)> {
    match sent {
        [
            Effect::Send(ToEngine::Act {
                action: Action::MoveStory { key, to, .. },
                ..
            }),
        ] => Some((&key.0, &to.0)),
        _ => None,
    }
}

#[test]
fn an_issue_goes_to_another_column() {
    let first_of = |name: &str| {
        let data = real_snapshot();
        let mut columns = data.columns.iter();
        let column = columns.find(|column| column.name == name);
        column.expect("a column").statuses[0].0.clone()
    };
    let (key, right) = ("shop/pay#155", first_of("In Progress"));
    let mut ui = board();
    ui.click(key);
    assert!(ui.hints().contains("Card right"), "{}", ui.hints());
    let sent = ui.keys("L");
    assert_eq!(sent_to(&sent), Some((key, &*right)), "{}", ui.text());

    let mut ui = board();
    let to = carry(&mut ui, key, "Done 1");
    let sent = ui.mouse(UP, to);
    assert_eq!(sent_to(&sent), Some((key, &*first_of("Done"))));

    let mut ui = board();
    ui.click(key);
    assert_eq!(ui.keys("m"), []);
    assert_shows(&ui, &["In Review", "Done"]);

    let mut ui = board();
    ui.right_click(key);
    assert_shows(&ui, &["Move to"]);
}

/// Nobody can start one yet.
#[test]
fn no_agent_is_offered_after_a_move_of_an_issue() {
    let mut ui = board();
    ui.click("shop/pay#155");
    let sent = ui.keys("L");
    let [Effect::Send(ToEngine::Act { id, .. })] = sent[..] else {
        panic!("{sent:?}");
    };
    let mut data = real_snapshot();
    let story = data
        .stories
        .iter_mut()
        .find(|story| story.key.0 == "PAY-155");
    story.expect("a story").status = status("In Progress");
    receive(&mut ui, on_github(data));
    let done = ActionOutcome::Done("Moved shop/pay#155 to In Progress.".into());
    ui.app.on_message(ToUi::Outcome { id, outcome: done });
    assert!(!offers_agent(&ui), "{}", ui.bottom());
}

/// Such as on a Project whose only choice is "Backlog".
#[test]
fn a_board_with_no_other_column_names_github() {
    let mut data = kanban(BoardKind::BacklogColumn);
    data.columns.truncate(1);
    let mut ui = open(":backlog", on_github(data));
    go_to(&mut ui, "shop/pay#160");
    assert_eq!(ui.keys("b"), []);
    let why = "This board has no column for that. Look at its settings on GitHub.";
    assert!(ui.bottom().contains(why), "{}", ui.bottom());

    ui.keys("j");
    let to = carry(&mut ui, "shop/pay#160", "Board  12");
    assert_eq!(ui.mouse(UP, to), []);
    assert_shows(&ui, &[why]);
}

/// Without sprints, the first column is the backlog.
#[test]
fn an_issue_leaves_a_backlog_that_is_a_column() {
    let mut ui = open(":backlog", on_github(kanban(BoardKind::BacklogColumn)));
    ui.size = (100, 40);
    go_to(&mut ui, "shop/pay#160");
    assert!(ui.hints().contains("b Board or backlog"), "{}", ui.hints());
    let to_do = status("To Do").id.0;
    let sent = ui.keys("b");
    assert_eq!(sent_to(&sent), Some(("shop/pay#160", &*to_do)));

    ui.keys("M");
    says(&ui, "This board has no sprints. Use b for its backlog.");
}

#[test]
fn an_issue_can_not_be_dragged_in_the_backlog() {
    for onto in ["shop/pay#142", "Sprint 43  2"] {
        let mut ui = backlog();
        let to = carry(&mut ui, "shop/pay#155", onto);
        assert_eq!(ui.mouse(UP, to), [], "{onto}");
        says(&ui, NO_PLAN);
    }
}

/// Also one that is new and that nobody thought of here.
#[test]
fn no_other_key_changes_an_issue() {
    for open in [board as fn() -> Ui, backlog, || reading("shop/pay#155")] {
        for key in ('a'..='z').chain('A'..='Z') {
            let mut ui = open();
            let sent = ui.keys(&key.to_string());
            if matches!(key, 'H' | 'L') && sent_to(&sent).is_some() {
                continue;
            }
            let changes = sent.iter().filter(|effect| {
                matches!(
                    effect,
                    Effect::Send(
                        ToEngine::Act { .. } | ToEngine::NewStory { .. } | ToEngine::Agent { .. }
                    )
                )
            });
            assert_eq!(changes.count(), 0, "{key}: {sent:?}");
        }
    }
}

#[test]
fn an_issue_stays_when_its_pull_request_goes_to_the_team() {
    let data = on_github(snapshot());
    let mut prs = data.prs.iter();
    let of_issue = |pr: &&Pr| pr.draft && pr.story.is_some() && pr.link.is_sure();
    let number = prs.find(of_issue).expect("a draft").id.number;
    let mut ui = detail(data, pr(number));
    ui.keys("p");
    says(&ui, NO_REVIEW);
    assert!(!ui.shows("Move to review"), "{}", ui.text());
}

#[test]
fn the_details_show_what_only_an_issue_has() {
    let mut data = on_github(real_snapshot());
    let jonas = Person {
        id: "jonas".into(),
        name: "Jonas\u{202e}".into(),
    };
    let story = data.stories.iter_mut();
    let mut story = story.filter(|story| story.key.0 == "shop/pay#155");
    story.next().expect("an issue").on_github = Some(Box::new(IssueParts {
        labels: vec!["bug".into(), "good first issue".into()],
        milestone: Some("Spring".into()),
        also_assigned: vec![jonas],
        is_closed: false,
    }));
    let mut ui = open(":backlog", data);
    ui.size = (100, 40);
    go_to(&mut ui, "shop/pay#155");
    ui.key(ENTER);
    ui.keys("1");
    let row = |label: &str| {
        let lines = ui.lines();
        let mut rows = lines.iter().filter_map(|line| line.split_once(label));
        rows.next().map(|(_, rest)| rest.trim().to_string())
    };
    assert_eq!(row("Labels").as_deref(), Some("bug, good first issue"));
    assert_eq!(row("Milestone").as_deref(), Some("Spring"));
    assert_eq!(row("Also assigned").as_deref(), Some("Jonas"));

    let mut plain = reading("shop/pay#155");
    plain.keys("1");
    says(&plain, "Readiness");
    for label in ["Labels", "Milestone", "Also assigned"] {
        assert!(!plain.shows(label), "{}", plain.text());
    }
}

/// The backlog with issues that are all ready.
fn ready_backlog(board: BoardKind, is_closed: bool) -> Ui {
    let mut data = on_github(real_snapshot());
    data.board = board;
    for story in &mut data.stories {
        story.readiness = Readiness::Ready;
        story.on_github = Some(Box::new(IssueParts {
            is_closed,
            ..IssueParts::default()
        }));
    }
    open(":backlog", data)
}

/// Whether an issue is ready or in a column says nothing once it is closed.
#[test]
fn a_row_of_the_backlog_says_that_an_issue_is_closed_in_any_column_but_the_last() {
    let row_of = |name: &str, board, is_closed, width| {
        let mut ui = ready_backlog(board, is_closed);
        ui.size = (width, 40);
        go_to(&mut ui, name);
        cursor_row(&ui)
    };
    let closed = "closed on GitHub";
    let (unstarted, started) = ("shop/pay#155", "shop/pay#142");
    for width in [80, 120] {
        for board in [BoardKind::Sprints, BoardKind::BacklogColumn] {
            let row = row_of(unstarted, board, true, width);
            assert!(row.contains(closed) && !row.contains("ready"), "{row}");
            let row = row_of(unstarted, board, false, width);
            assert!(row.contains("ready") && !row.contains(closed), "{row}");
        }
        let row = row_of(started, BoardKind::Sprints, true, width);
        assert!(row.contains(closed), "{row}");
        let row = row_of("shop/pay#130", BoardKind::Sprints, true, width);
        assert!(!row.contains(closed), "{row}");
    }
}

#[test]
fn a_closed_issue_has_the_color_of_a_warning_in_the_backlog() {
    let color_of = |text: &str, is_closed| {
        let mut ui = in_colors(ready_backlog(BoardKind::Sprints, is_closed));
        // The chosen row has colors of its own.
        go_to(&mut ui, "shop/pay#130");
        look_of(&ui, text).0
    };
    let theme = on_white();
    assert_eq!(color_of("closed on GitHub", true), theme.warning().fg);
    assert_eq!(color_of("ready", false), theme.dim().fg);
    assert_ne!(theme.dim().fg, theme.warning().fg);
}

/// The column that is the backlog has no cards.
#[test]
fn the_details_say_that_an_issue_is_closed_in_any_column_but_the_last() {
    let status_of = |name: &str, board, is_closed| {
        let mut data = on_github(real_snapshot());
        data.board = board;
        for story in &mut data.stories {
            story.on_github = Some(Box::new(IssueParts {
                is_closed,
                ..IssueParts::default()
            }));
        }
        let mut ui = open(":backlog", data);
        ui.size = (120, 40);
        go_to(&mut ui, name);
        ui.key(ENTER);
        ui.keys("1");
        let lines = ui.lines();
        let mut rows = lines.iter().filter_map(|line| line.split_once("Status "));
        let row = rows.next().map(|(_, rest)| rest.trim().to_string());
        row.unwrap_or_else(|| panic!("no status: {}", ui.text()))
    };
    let (sprints, column) = (BoardKind::Sprints, BoardKind::BacklogColumn);
    let first = "shop/pay#155";
    assert_eq!(status_of(first, sprints, true), "To Do, closed on GitHub");
    assert_eq!(status_of(first, column, true), "To Do, closed on GitHub");
    assert_eq!(status_of(first, column, false), "To Do");
    assert_eq!(status_of("shop/pay#130", sprints, true), "Released");
}

/// These keys do something else there, which works with issues too.
#[test]
fn code_opens_and_agents_get_comments() {
    let mut ui = reading("shop/pay#142");
    ui.size = (100, 90);
    ui.keys("4");
    ui.read();
    ui.click("for attempt in");
    assert!(ui.hints().contains("e Open in editor"), "{}", ui.hints());
    assert_eq!(ui.keys("e").len(), 1);

    let mut ui = review(on_github(with_work(|_| {})), |_| {});
    assert!(ui.hints().contains("s Give to agent"), "{}", ui.hints());
    ui.keys("s");
    says(&ui, "Give this comment to the agent?");
}

#[test]
fn a_terminal_offers_no_new_issue() {
    let mut open = Running::open("$ ", (100, 30));
    let data = on_github(with_shell());
    show(&mut open.ui, data);
    assert_eq!(open.ui.keys("w"), []);
    says(&open.ui, NO_NEW);
}

/// What the menu says where a key does nothing.
#[test]
fn the_menu_says_why_it_is_not_possible() {
    let mut ui = board();
    ui.size = (100, 230);
    ui.key(KeyCode::Char(' '));
    let lines = ui.lines();
    let is_there = |name: &str, why: &str| {
        let mut lines = lines.iter();
        lines.any(|line| line.trim().starts_with(name) && line.contains(why))
    };
    let on_github = [
        "Rank up",
        "Rank down",
        "Toggle sprint",
        "Move to a sprint",
        "Edit a story or code",
        "Let an AI rewrite the story",
        "Write a new story",
        "Let an AI write new stories",
        "What you can do with sprints",
        "Create a sprint",
        "Start a sprint",
        "Complete a sprint",
    ];
    for name in on_github {
        assert!(is_there(name, "only on GitHub"), "{name}\n{}", ui.text());
    }
    for (name, why) in [
        ("Log time on the story", "GitHub has no logged time"),
        ("Start an agent", "not for issues yet"),
    ] {
        assert!(is_there(name, why), "{name}\n{}", ui.text());
    }
}

/// Works from a time with Jira are still there, and these keys move no issue.
#[test]
fn works_in_the_queue_still_change_their_order() {
    let mut ui = open(":queue", on_github(queue()));
    go_to(&mut ui, "PAY-158");
    let sent = ui.keys("K");
    assert!(
        matches!(&sent[..], [Effect::Send(ToEngine::Work { .. })]),
        "{sent:?}\n{}",
        ui.text()
    );
}

#[test]
fn why_an_issue_is_stuck_speaks_of_github() {
    let mut data = on_github(real_snapshot());
    let item = ItemRef::Story(StoryKey("shop/pay#157".into()));
    let mut ui = detail(data.clone(), item);
    ui.keys("W");
    says(
        &ui,
        "No reason on GitHub, but the check found the story unclear.",
    );
    // Somebody took it off the board meanwhile.
    data.stories.retain(|story| story.key.0 != "shop/pay#157");
    show(&mut ui, data);
    says(&ui, "The issue isn't on this board. Look at it on GitHub.");
    assert!(!ui.text().contains("Jira"), "{}", ui.text());
}

#[test]
fn a_missing_connection_to_github_is_named_once() {
    let problem = no_connection("GitHub") + " Log in with gh.";
    for command in [":work", ":board", ":backlog"] {
        let data = Snapshot {
            problems: vec![problem.clone()],
            ..on_github(without_data(snapshot()))
        };
        let times = |ui: &Ui| ui.text().matches("No connection to").count();
        let mut ui = open(command, data);
        assert_eq!(times(&ui), 1, "{command}\n{}", ui.text());
        // Where the last known issues are on the screen, the message line says it.
        let old = Snapshot {
            problems: vec![problem.clone()],
            ..on_github(snapshot())
        };
        show(&mut ui, old);
        assert_eq!(times(&ui), 1, "{command}\n{}", ui.text());
    }
}

#[test]
fn the_help_speaks_of_github() {
    let mut ui = board();
    ui.size = (160, 200);
    ui.command(":help");
    says(&ui, "Show what isn't on GitHub yet");
    assert!(!ui.text().contains("Jira"), "{}", ui.text());
}
