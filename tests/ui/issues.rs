//! A board with issues of GitHub. What can't be done with them yet isn't offered, and
//! whoever tries it learns why.

use std::slice;

use crossterm::event::KeyCode;
use cruisectl::domain::report::ReportOf;
use cruisectl::domain::{
    Action, AuthorStanding, BoardId, BoardKind, Choice, Content, EditPart, EditStage, FormField,
    FormKind, IssueAuthor, IssueParts, ItemRef, JiraAccount, Person, Pr, Readiness, ReviewTrip,
    Snapshot, StatusId, StoryAnswer, StoryDetails, StoryForm, StoryInput, StoryKey, StoryPage,
    StoryRequest, StoryService, Subject, ToReview, UnsavedStage, is_done, no_connection,
};
use cruisectl::protocol::{ActionOutcome, ToEngine, ToUi};
use cruisectl::ui::app::Effect;
use serde_json::json;

use super::detail_support::{detail, pr, pr_id, show};
use super::dragging::carry;
use super::edit_story::{edit_page, with_edit};
use super::giving_comments::{review, with_work};
use super::kanban::kanban;
use super::lists::*;
use super::new_story_support::{answer, asked, kept, page, tick, unsaved};
use super::reading::whole;
use super::signs::{in_colors, look_of, on_white};
use super::split_support::UP;
use super::starting::offers_agent;
use super::support::*;
use super::terminal_support::{Running, with_shell};
use super::works_support::queue;

const NO_PLAN: &str = "Issues have an order and sprints only in a Project. Add yours to the \
                       settings, under [issues].";
const NO_REWRITE: &str = "An AI can't rewrite issues yet. Edit it yourself with e.";
const NO_AI: &str = "An AI can't write issues yet, and notes can't become some.";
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

/// The same with the issues of repos alone.
fn without_project(mut data: Snapshot) -> Snapshot {
    let account = data.account.as_mut().expect("an account");
    account.board = BoardId::of_issues(None);
    data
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
    let everywhere: &[(&str, &str)] = &[("B", NO_SPRINTS), ("T", NO_TIME), ("s", NO_AGENTS)];
    for (open, keys) in [
        (board as fn() -> Ui, everywhere),
        (backlog, everywhere),
        (|| reading("shop/pay#155"), everywhere),
    ] {
        for (key, why) in keys {
            let mut ui = open();
            assert_eq!(ui.keys(key), [], "{key}");
            says(&ui, why);
        }
    }
    for (command, why) in [
        (":sprint create", NO_SPRINTS),
        (":sprint start", NO_SPRINTS),
        (":sprint close", NO_SPRINTS),
        (":log-time", NO_TIME),
        (":improve", NO_REWRITE),
        (":improve shorter", NO_REWRITE),
        (":ai", NO_AI),
        (":ai Pay by invoice", NO_AI),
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
        for name in ["Sprints", "Log time", "agent"] {
            assert!(!ui.hints().contains(name), "{name}: {}", ui.hints());
        }
        assert!(ui.hints().contains("Comment"), "{}", ui.hints());
        assert!(ui.hints().contains("e Edit"), "{}", ui.hints());
    }
    for mut ui in [board(), backlog()] {
        ui.size = (300, 45);
        assert!(ui.hints().contains("w New story"), "{}", ui.hints());
    }
}

#[test]
fn a_right_click_does_not_offer_it() {
    for mut ui in [board(), backlog()] {
        ui.right_click("shop/pay#155");
        assert_shows(
            &ui,
            &["shop/pay#155", "Comment", "Edit", "Check if it's ready"],
        );
        for name in ["Log time", "agent", "Rewrite", ":improve"] {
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
    let data = on_github(kanban(BoardKind::BacklogColumn));
    for data in [without_project(data.clone()), data] {
        let mut ui = open(":backlog", data);
        ui.size = (100, 40);
        go_to(&mut ui, "shop/pay#160");
        assert!(ui.hints().contains("b Board or backlog"), "{}", ui.hints());
        let to_do = status("To Do").id.0;
        let sent = ui.keys("b");
        assert_eq!(sent_to(&sent), Some(("shop/pay#160", &*to_do)));

        ui.keys("M");
        says(&ui, "This board has no sprints. Use b for its backlog.");
    }
}

/// The order that this issue shall get: the one that comes after it then.
fn ranked(sent: &[Effect]) -> Option<(&str, Option<&str>)> {
    match sent {
        [
            Effect::Send(ToEngine::Act {
                action: Action::Rank { key, before },
                ..
            }),
        ] => Some((&key.0, before.as_ref().map(|key| &*key.0))),
        _ => None,
    }
}

/// The issues that shall get this sprint.
fn planned(sent: &[Effect]) -> Option<(Vec<&str>, Option<u64>)> {
    match sent {
        [
            Effect::Send(ToEngine::Act {
                action: Action::SetSprint { keys, sprint, .. },
                ..
            }),
        ] => Some((keys.iter().map(|key| &*key.0).collect(), *sprint)),
        _ => None,
    }
}

#[test]
fn an_issue_of_a_project_gets_another_place_and_sprint() {
    let key = "shop/pay#157";
    for keys in ["J", "K"] {
        let mut ui = backlog();
        go_to(&mut ui, key);
        assert!(ui.hints().contains("Rank"), "{}", ui.hints());
        let sent = ui.keys(keys);
        assert_eq!(ranked(&sent).map(|it| it.0), Some(key), "{}", ui.text());
    }
    let mut ui = backlog();
    go_to(&mut ui, key);
    let sent = ui.keys("b");
    let (issues, _) = planned(&sent).expect("another sprint");
    assert_eq!(issues, [key]);

    let mut ui = backlog();
    let to = carry(&mut ui, key, "shop/pay#142");
    let sent = ui.mouse(UP, to);
    assert!(
        ranked(&sent).is_some() || planned(&sent).is_some(),
        "{sent:?}"
    );

    let mut ui = backlog();
    ui.right_click(key);
    assert_shows(&ui, &["(b)"]);
}

/// GitHub has neither for them.
#[test]
fn issues_without_a_project_have_no_order_and_no_sprints() {
    for screen in [":board", ":backlog"] {
        let open = || {
            let mut ui = open(screen, without_project(on_github(real_snapshot())));
            ui.size = (100, 230);
            ui
        };
        for key in ["J", "K", "M", "b"] {
            let mut ui = open();
            assert_eq!(ui.keys(key), [], "{key}");
            says(&ui, NO_PLAN);
        }
        let ui = open();
        for name in ["Rank", "sprint"] {
            assert!(!ui.hints().contains(name), "{name}: {}", ui.hints());
        }
        let mut ui = open();
        ui.key(KeyCode::Char(' '));
        let lines = ui.lines();
        for name in ["Rank up", "Rank down", "Toggle sprint", "Move to a sprint"] {
            let is_line = |line: &&String| line.trim().starts_with(name);
            let line = lines.iter().find(is_line).expect("a line");
            assert!(line.contains("only in a Project"), "{line}");
        }
    }
    for onto in ["shop/pay#142", "Sprint 43  2"] {
        let mut ui = open(":backlog", without_project(on_github(real_snapshot())));
        ui.size = (100, 30);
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
            let is_known = match key {
                'H' | 'L' => sent_to(&sent).is_some(),
                'J' | 'K' => ranked(&sent).is_some(),
                'b' => planned(&sent).is_some(),
                // Nothing is there before the user sends the form.
                'w' => asked(&sent).1 == StoryRequest::Start { sprint: None },
                'e' => matches!(asked(&sent).1, StoryRequest::Edit { .. }),
                _ => false,
            };
            if is_known {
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

/// The number of a draft whose issue is sure.
fn draft_of_issue(data: &Snapshot) -> &Pr {
    let of_issue = |pr: &&Pr| pr.draft && pr.story.is_some() && pr.link.is_sure();
    data.prs.iter().find(of_issue).expect("a draft")
}

#[test]
fn an_issue_goes_to_the_team_with_its_pull_request() {
    let data = on_github(snapshot());
    let draft = draft_of_issue(&data);
    let (number, key) = (draft.id.number, draft.story.clone().expect("an issue"));
    let trip = ReviewTrip {
        key: key.clone(),
        account: data.account.clone(),
        from: status("In progress"),
        to: status("In review"),
        column: Some("In review".into()),
    };
    let mut ui = detail(data, pr(number));
    ui.keys("p");
    says(&ui, &format!("GitHub is asked where {key} goes."));
    assert_eq!(ui.ctrl('s'), []);
    says(&ui, "Wait until GitHub says where the story goes");

    let (ask, at) = ui.looks_for(now()).expect("a question");
    let repo = pr_id(number).repo;
    assert_eq!(
        at,
        Subject::ToReview {
            story: key.clone(),
            repo
        }
    );
    let to = Content::ToReview(ToReview::Goes(Box::new(trip)));
    let answer = Ok(Box::new(to));
    ui.app.on_message(ToUi::Look { ask, at, answer });

    says(
        &ui,
        &format!("{key} moves from \"In progress\" to \"In review\"."),
    );
    says(&ui, "Move to review");
}

/// The form for the draft of an issue, after GitHub has said where the issue goes. The pull
/// request also closes these.
fn to_the_team(mut data: Snapshot, also: &[StoryKey], say: impl Fn(ReviewTrip) -> ToReview) -> Ui {
    let draft = draft_of_issue(&data);
    let (number, key) = (draft.id.number, draft.story.clone().expect("an issue"));
    for pr in &mut data.prs {
        if pr.id.number == number {
            pr.also = also.to_vec();
        }
    }
    let trip = ReviewTrip {
        key,
        account: data.account.clone(),
        from: status("In progress"),
        to: status("In review"),
        column: Some("In review".into()),
    };
    let mut ui = detail(data, pr(number));
    ui.size = (160, 45);
    ui.keys("p");
    let (ask, at) = ui.looks_for(now()).expect("a question");
    let answer = Ok(Box::new(Content::ToReview(say(trip))));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    ui
}

/// The same board, but with the columns of a Project.
fn with_columns_of_project(mut data: Snapshot) -> Snapshot {
    for column in &mut data.columns {
        for id in &mut column.statuses {
            *id = id.on_project();
        }
    }
    for story in &mut data.stories {
        story.status.id = story.status.id.on_project();
    }
    data
}

/// Issues other than that of the draft, which aren't done.
fn others(data: &Snapshot) -> Vec<StoryKey> {
    let own = draft_of_issue(data).story.clone();
    let others = data.stories.iter().filter(|story| !is_done(data, story));
    let others = others.map(|story| story.key.clone());
    others.filter(|key| Some(key) != own.as_ref()).collect()
}

fn goes(trip: ReviewTrip) -> ToReview {
    ToReview::Goes(Box::new(trip))
}

/// Only the first one goes to the review.
#[test]
fn the_form_names_the_other_issues_of_the_pull_request() {
    let data = with_columns_of_project(on_github(snapshot()));
    let others = others(&data);
    let (one, two) = (&others[0], &others[1]);
    let done = data.stories.iter().find(|story| is_done(&data, story));
    let done = done.expect("one that is done").key.clone();
    let hidden = StoryKey("shop/pay#99999".into());

    let ui = to_the_team(data.clone(), slice::from_ref(one), goes);
    let left = "stays where it is. If it should go too, move it on the board.";
    says(&ui, &format!("{one} {left}"));

    let ui = to_the_team(data.clone(), &[one.clone(), two.clone()], goes);
    let left = "stay where they are. If they should go too, move them on the board.";
    says(&ui, &format!("{one} and {two} {left}"));

    let ui = to_the_team(data.clone(), &[done, hidden], goes);
    assert!(!ui.shows("where they are"), "{}", ui.text());
    assert!(!ui.shows("where it is"), "{}", ui.text());

    let there = |trip: ReviewTrip| ToReview::There {
        key: trip.key,
        status: "In review".into(),
    };
    let ui = to_the_team(data, slice::from_ref(one), there);
    assert!(!ui.shows("where it is"), "{}", ui.text());
}

/// One that waits for its review already needs no move.
#[test]
fn an_issue_that_is_there_already_is_not_named() {
    let data = with_columns_of_project(on_github(snapshot()));
    let one = others(&data)[0].clone();
    let mut stories = data.stories.iter();
    let there = stories.find(|story| story.key == one).expect("an issue");
    let there = there.status.clone();
    let ui = to_the_team(data, &[one], |trip| {
        goes(ReviewTrip {
            to: there.clone(),
            ..trip
        })
    });
    assert!(!ui.shows("where it is"), "{}", ui.text());
}

/// The board joins the statuses of two owners in one column if their names are the same.
#[test]
fn an_issue_of_another_owner_counts_by_its_column() {
    let mut data = on_github(snapshot());
    let one = others(&data)[0].clone();
    let [ours, theirs] = ["S4", "T4"].map(|id| StatusId(id.into()));
    let last = data.columns.len() - 1;
    let mut column = data.columns[last].clone();
    column.name = "In review".into();
    column.statuses = vec![ours.clone(), theirs.clone()];
    data.columns.insert(last, column);
    let to_ours = |trip: ReviewTrip| {
        let mut to = trip.to.clone();
        to.id = ours.clone();
        goes(ReviewTrip { to, ..trip })
    };
    let ui = to_the_team(data.clone(), slice::from_ref(&one), to_ours);
    says(&ui, &format!("cruisectl leaves {one} where it is."));

    let mut stories = data.stories.iter_mut();
    let there = stories.find(|story| story.key == one).expect("an issue");
    there.status.id = theirs;
    let ui = to_the_team(data, &[one], to_ours);
    assert!(!ui.shows("where it is"), "{}", ui.text());
}

/// GitHub moves a linked issue once its draft is ready, but not on a Project with a field of
/// its own.
#[test]
fn no_word_promises_what_github_may_change() {
    let data = on_github(snapshot());
    let key = draft_of_issue(&data).story.clone().expect("an issue");
    let stays = |trip: ReviewTrip| ToReview::Stays {
        key: trip.key,
        why: "Nobody knows where it goes.".into(),
    };
    let may = "GitHub may move it by itself.";
    let still = "Nobody knows where it goes. GitHub may still move it by itself.";

    let mut ui = to_the_team(data.clone(), &[], goes);
    ui.click("Leave it");
    says(&ui, &format!("cruisectl leaves {key} where it is. {may}"));
    says(&to_the_team(data.clone(), &[], stays), still);
    let two = others(&data)[..2].to_vec();
    let ui = to_the_team(data.clone(), &two, goes);
    says(&ui, "GitHub may move them by itself.");
    let mut unseen = data.clone();
    unseen.stories.retain(|story| story.key != key);
    let number = draft_of_issue(&unseen).id.number;
    let mut ui = detail(unseen, pr(number));
    ui.size = (160, 45);
    ui.keys("p");
    says(&ui, "GitHub may still move it by itself.");

    // GitHub has done it by then, if it does it at all.
    let mut ready = data.clone();
    let number = draft_of_issue(&ready).id.number;
    ready.prs.retain(|pr| pr.id.number == number);
    ready.prs[0].draft = false;
    let mut ui = detail(ready, pr(number));
    ui.keys("p");
    ui.click("Leave it");
    says(&ui, &format!("{key} stays where it is."));

    let data = with_columns_of_project(data);
    let mut ui = to_the_team(data.clone(), &[], goes);
    ui.click("Leave it");
    says(&ui, &format!("{key} stays where it is."));
    assert!(!ui.shows("by itself"), "{}", ui.text());
    let ui = to_the_team(data, &[], stays);
    assert!(!ui.shows("by itself"), "{}", ui.text());
}

/// Other issues of the board can have statuses, so only GitHub's answer tells it.
#[test]
fn an_issue_that_can_only_be_open_or_closed_stays_without_a_question() {
    let data = on_github(snapshot());
    let ui = to_the_team(data, &[], |trip| ToReview::OnlyOpenOrClosed(trip.key));
    says(&ui, "so it stays as it is.");
    assert!(!ui.shows("Move to review"), "{}", ui.text());
    assert!(!ui.shows("by itself"), "{}", ui.text());
    assert!(!ui.shows("review_column"), "{}", ui.text());
}

/// An issue that is only open or closed can't wait for a review.
#[test]
fn without_statuses_the_form_says_nothing_about_the_issue() {
    let data = Snapshot {
        board: BoardKind::Columns,
        ..on_github(snapshot())
    };
    let draft = draft_of_issue(&data);
    let (number, key) = (draft.id.number, draft.story.clone().expect("an issue"));
    let mut ui = detail(data, pr(number));
    ui.keys("p");
    says(&ui, "to the team");
    assert!(!ui.shows("Move to review"), "{}", ui.text());
    assert!(!ui.shows(&format!("where {key} goes")), "{}", ui.text());
    assert!(!ui.shows("so the story stays"), "{}", ui.text());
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

fn person(name: &str) -> Person {
    Person {
        id: name.into(),
        name: name.into(),
    }
}

/// The Story tab of an issue by this author.
fn written_by(author: IssueAuthor) -> Ui {
    let mut ui = reading("shop/pay#155");
    ui.size = (100, 30);
    ui.keys("2");
    let sent = ui.app.on_tick(now());
    let ask = sent.iter().find_map(|effect| match effect {
        Effect::Send(ToEngine::Details { ask, .. }) => Some(*ask),
        _ => None,
    });
    let key = StoryKey("shop/pay#155".into());
    ui.app.on_message(ToUi::Details {
        ask: ask.expect("a question"),
        key: key.clone(),
        answer: Ok(Box::new(StoryDetails {
            key,
            author: Some(author),
            ..whole(155)
        })),
    });
    ui
}

/// Everybody can write an issue in a public repo, so the user has to see whether to trust it.
#[test]
fn the_story_tab_says_who_wrote_an_issue() {
    for (standing, says_so) in [
        (AuthorStanding::You, "You wrote this issue."),
        (
            AuthorStanding::OfRepo,
            "Written by sam, who belongs to shop/pay.",
        ),
        (
            AuthorStanding::Outside,
            "Written by sam. GitHub lists them as somebody from outside shop/pay.",
        ),
        (AuthorStanding::App, "Written by sam, which is an app."),
        (
            AuthorStanding::Unclear,
            "Written by sam. GitHub didn't say whether they belong to shop/pay.",
        ),
    ] {
        let ui = written_by(IssueAuthor {
            person: Some(person("sam\u{202e}")),
            standing,
            changed_by: Some(Vec::new()),
        });
        says(&ui, says_so);
        assert!(!ui.shows("Changed since"), "{}", ui.text());
    }
    for (standing, says_so) in [
        (
            AuthorStanding::Gone,
            "The account that wrote this issue is gone.",
        ),
        (
            AuthorStanding::Unclear,
            "GitHub didn't say who wrote this issue.",
        ),
    ] {
        let ui = written_by(IssueAuthor {
            person: None,
            standing,
            changed_by: Some(Vec::new()),
        });
        says(&ui, says_so);
    }
}

/// Then the text isn't only the word of the author any more.
#[test]
fn the_story_tab_says_who_else_has_changed_an_issue() {
    let people = |names: &[&str]| names.iter().map(|name| person(name)).collect::<Vec<_>>();
    for (changed_by, says_so) in [
        (
            Some(people(&["sy\u{202e}nc[bot]"])),
            "Changed since by sync[bot].",
        ),
        (
            Some(people(&["kim", "lena"])),
            "Changed since by kim and lena.",
        ),
        (
            Some(people(&["kim", "lena", "max", "ole", "pia"])),
            "Changed since by kim, lena, max and 2 others.",
        ),
        (None, "GitHub didn't say who has changed it since."),
    ] {
        let ui = written_by(IssueAuthor {
            person: Some(person("sam")),
            standing: AuthorStanding::You,
            changed_by,
        });
        says(&ui, "You wrote this issue.");
        says(&ui, says_so);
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
fn an_issue_can_be_written_beside_a_terminal() {
    let mut open = Running::open("$ ", (100, 30));
    let data = on_github(with_shell());
    show(&mut open.ui, data);
    let sent = open.ui.keys("w");
    assert_eq!(asked(&sent).1, StoryRequest::Start { sprint: None });
}

/// What the menu says where a key does nothing.
#[test]
fn the_menu_says_why_it_is_not_possible() {
    let mut ui = board();
    ui.size = (100, 300);
    ui.key(KeyCode::Char(' '));
    let lines = ui.lines();
    let is_there = |name: &str, why: &str| {
        let mut lines = lines.iter();
        lines.any(|line| line.trim().starts_with(name) && line.contains(why))
    };
    let on_github = [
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
        ("Let an AI write new stories", "not for issues yet"),
        ("Let an AI rewrite the story", "not for issues yet"),
    ] {
        assert!(is_there(name, why), "{name}\n{}", ui.text());
    }
    for works in ["Write a new story", "Edit a story or code"] {
        let line = lines.iter().find(|line| line.contains(works));
        let line = line.expect("a line");
        assert!(
            !line.contains("only on GitHub") && !line.contains("not for"),
            "{line}"
        );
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
    let key = StoryKey("shop/pay#157".into());
    data.prs.retain(|pr| pr.story.as_ref() != Some(&key));
    let mut ui = detail(data.clone(), ItemRef::Story(key));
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

/// A Project whose issues are all in the backlog.
fn none_in_a_sprint() -> Snapshot {
    let mut data = on_github(real_snapshot());
    for story in &mut data.stories {
        story.sprint = None;
    }
    data
}

/// GitHub has breaks between sprints, and only its own page can change them.
#[test]
fn between_two_sprints_nobody_is_sent_to_a_command_that_does_not_work() {
    let mut data = none_in_a_sprint();
    for sprint in &mut data.sprints {
        sprint.active = false;
    }
    // My work only says it if it has nothing to list.
    let mut idle = without_data(data.clone());
    idle.stories = data.stories.clone();
    for story in &mut idle.stories {
        story.assignee = None;
    }
    for (screen, data) in [(":board", data.clone()), (":work", idle)] {
        let ui = open(screen, data);
        says(
            &ui,
            "No sprint of the Project runs today. Its issues are in :backlog.",
        );
        assert!(!ui.shows(":sprint"), "{}", ui.text());
    }
    let mut ui = open(":backlog", data.clone());
    go_to(&mut ui, "shop/pay#157");
    assert_eq!(ui.keys("b"), []);
    let why = "No sprint runs today. GitHub has them in the settings of the Project.";
    says(&ui, why);

    data.sprints.clear();
    let mut ui = open(":backlog", data);
    go_to(&mut ui, "shop/pay#157");
    assert_eq!(ui.keys("M"), []);
    says(&ui, "There is no other sprint. Add one on GitHub, in the");
}

/// Such as right after it began.
#[test]
fn a_board_whose_sprint_is_empty_says_where_the_issues_are() {
    let mut data = none_in_a_sprint();
    data.problems.clear();
    let name = data.sprints.iter().find(|sprint| sprint.active);
    let name = name.expect("an active one").name.clone();
    let line = format!("{name} is empty. Everything else is in :backlog.");
    says(&open(":board", data.clone()), &line);

    // Perhaps it has issues that weren't read. Some problems stay, such as a draft.
    let mut in_trouble = data.clone();
    in_trouble.problems = vec!["shop/7 has a draft, which isn't shown.".into()];
    let ui = open(":board", in_trouble.clone());
    let line = format!("Nothing to show of {name}. Everything else is in :backlog.");
    says(&ui, &line);
    assert!(!ui.shows("is empty"), "{}", ui.text());

    // The board has no column for this one.
    let mut hidden = data.clone();
    hidden.stories[0].sprint = data.sprints.iter().find(|it| it.active).map(|it| it.id);
    hidden.stories[0].status.id = StatusId("elsewhere".into());
    let ui = open(":board", hidden);
    assert!(!ui.shows("is empty"), "{}", ui.text());

    // The backlog has none either.
    let mut nothing = data.clone();
    nothing.stories.clear();
    let ui = open(":board", nothing);
    assert!(!ui.shows(":backlog"), "{}", ui.text());

    let mut strange = data.clone();
    for sprint in &mut strange.sprints {
        sprint.name = "Sprint\n42".into();
    }
    says(&open(":board", strange), "Sprint 42 is empty.");

    let mut other = data.sprints[0].clone();
    (other.id, other.active) = (999, true);
    data.sprints.push(other);
    let line = "Each active sprint is empty. Everything else is in :backlog.";
    says(&open(":board", data.clone()), line);
    data.problems = in_trouble.problems;
    let line = "Nothing to show of the active sprints. Everything else is in :backlog.";
    says(&open(":board", data), line);
}

/// The form of a new issue, as the engine answers for two repos.
fn writing(picks: &str) -> Ui {
    let mut ui = board();
    let effects = ui.keys("w");
    says(&ui, "Asking GitHub what a new story needs...");
    let (ask, request) = asked(&effects);
    assert_eq!(request, StoryRequest::Start { sprint: None });
    let mut page = page();
    page.form.projects = vec!["shop/pay".into(), "shop/web".into()];
    page.form.project = picks.into();
    page.input.project = picks.into();
    page.form.notes = vec!["GitHub sends a message to everybody.".into()];
    answer(&mut ui, ask, StoryAnswer::Page(Box::new(page)));
    ui
}

#[test]
fn the_repo_of_a_new_issue_can_be_chosen() {
    let mut ui = writing("shop/pay");
    says(&ui, "GitHub sends a message to everybody.");
    insta::assert_snapshot!("new_issue", ui.text());
    ui.keys("Round");
    ui.key(KeyCode::Up);
    ui.key(KeyCode::Up);
    ui.key(ENTER);
    let sent = ui.keys("2");
    let (ask, StoryRequest::Kind { input, kind, .. }) = asked(&sent) else {
        panic!("{sent:?}");
    };
    assert_eq!((&*input.project, &*input.title), ("shop/web", "Round"));
    assert_eq!(kind, input.kind);

    let mut there = page();
    there.form.projects = vec!["shop/pay".into(), "shop/web".into()];
    there.form.project = "shop/web".into();
    there.input = input;
    answer(&mut ui, ask, StoryAnswer::Page(Box::new(there)));

    says(&ui, "New story in shop/web");
    // This form has nothing to say.
    assert!(!ui.shows("GitHub sends a message"), "{}", ui.text());
    // The cursor stays in the row, so that a wrong choice is quickly put right.
    says(&ui, "❯Repo");
}

/// Without the row for the assignee, nothing else says that people are missing.
#[test]
fn a_form_with_much_to_say_shows_all_of_it() {
    let mut ui = board();
    ui.size = (80, 24);
    let (ask, _) = asked(&ui.keys("w"));
    let mut page = page();
    page.form.projects = vec!["shop/pay".into(), "shop/web".into()];
    page.notes = vec![
        "shop/pay has no label good first issues. Create it on GitHub, or take it out here.".into(),
        "/home/alex/code/shop/pay/issue.md, line 3: \"assignee\" is not known here. Use title, \
         labels or epic."
            .into(),
    ];
    page.form.notes = vec![
        "GitHub didn't give all people who can get this issue.".into(),
        "GitHub sends a message to everybody.".into(),
    ];
    answer(&mut ui, ask, StoryAnswer::Page(Box::new(page)));
    says(&ui, "GitHub didn't give all people");
    says(&ui, "❯Title");
    says(&ui, "Description");
}

#[test]
fn what_becomes_of_a_new_issue_is_said_about_github() {
    let waits = |stage: UnsavedStage| on_github(unsaved(&[(7, None, stage)]));
    let on_its_way = "This story is on its way to GitHub.";
    let looks = "cruisectl looks for this story again as soon as GitHub answers.";
    let lost = "GitHub's answer got lost";
    let not_there = "GitHub doesn't show this story";
    for (stage, texts) in [
        (UnsavedStage::Saving, vec![on_its_way]),
        (UnsavedStage::Unclear, vec![looks, lost]),
        (UnsavedStage::NotFound, vec![not_there]),
    ] {
        let mut ui = open(":backlog", waits(stage));
        ui.keys("G");
        ui.key(ENTER);
        for text in texts {
            says(&ui, text);
        }
    }

    // Another window ended or sent the draft of an open form.
    let gone = "This isn't here any more. GitHub has it, or it was thrown away.";
    for (then, text) in [
        (on_github(snapshot()), gone),
        (waits(UnsavedStage::Saving), on_its_way),
    ] {
        let mut ui = open(":backlog", waits(UnsavedStage::Writing));
        ui.keys("G");
        let (ask, _) = asked(&ui.key(ENTER));
        let mut page = page();
        page.input.title = "Half a thought".into();
        answer(&mut ui, ask, StoryAnswer::Page(Box::new(page)));
        show(&mut ui, then);
        ui.key(ESC);
        says(&ui, text);
    }
}

/// The form of an issue, as the engine answers.
fn editing() -> Ui {
    let mut ui = reading("shop/pay#142");
    let (ask, request) = asked(&ui.keys("e"));
    let key = StoryKey("shop/pay#142".into());
    assert_eq!(request, StoryRequest::Edit { key: key.clone() });
    says(&ui, "Reading shop/pay#142 from GitHub...");
    let page = edit_page(&[], false);
    let edit = page.edit.expect("an edit");
    let choice = |name: &str| Choice {
        via: format!("U_{name}"),
        label: name.into(),
    };
    let people = ["kim", "lena"].map(choice).to_vec();
    let field = |id: &str, name: &str, kind| FormField {
        id: id.into(),
        name: name.into(),
        kind,
        is_required: false,
    };
    let page = StoryPage {
        form: StoryForm {
            fields: vec![
                field("labels", "Labels", FormKind::Names),
                field("assignee", "Assignee", FormKind::Person(people)),
            ],
            notes: vec![
                "GitHub can send a message to everybody whose @name you add to the text.".into(),
            ],
            ..page.form
        },
        input: StoryInput {
            fields: [
                ("labels".into(), json!(["bug, urgent", "good first issue"])),
                (
                    "assignee".into(),
                    json!({"accountId": "U_lena", "others": ["U_kim"]}),
                ),
            ]
            .into(),
            ..page.input
        },
        edit: Some(EditPart {
            key,
            url: "https://github.com/shop/pay/issues/142".into(),
            locked: [(
                "assignee".into(),
                "kim, lena have this issue. Change that on GitHub.".into(),
            )]
            .into(),
            ..edit
        }),
        ..page
    };
    answer(&mut ui, ask, StoryAnswer::Page(Box::new(page)));
    ui
}

#[test]
fn the_form_of_an_issue_speaks_of_github() {
    let mut ui = editing();
    ui.size = (80, 24);
    says(&ui, "lena, kim (locked)");
    insta::assert_snapshot!("edit_issue", ui.text());
    ui.keys("!");
    ui.click("Throw away");
    says(&ui, "shop/pay#142 stays as it is on GitHub.");
    ui.keys("n");
    let (ask, _) = asked(&ui.key(ESC));
    let data = on_github(with_edit(EditStage::Writing));
    show(&mut ui, with_change(data));
    kept(&mut ui, ask);
    says(&ui, "shop/pay#142 isn't changed on GitHub yet.");

    let mut ui = editing();
    ui.keys("!");
    let (ask, _) = asked(&ui.ctrl('s'));
    ui.key(ESC);
    let question = StoryAnswer::NeedsConfirmation("Replace this with yours?".into());
    answer(&mut ui, ask, question);
    assert!(!ui.text().contains("Jira"), "{}", ui.text());
}

/// With the change of an issue instead of a story.
fn with_change(mut data: Snapshot) -> Snapshot {
    for edit in &mut data.edits {
        edit.key = issue(&edit.key);
    }
    data
}

#[test]
fn what_becomes_of_a_change_of_an_issue_is_said_about_github() {
    for (stage, text) in [
        (
            EditStage::Unclear,
            "It's unclear whether shop/pay#142 was changed on GitHub.",
        ),
        (
            EditStage::Replaced,
            "Edit shop/pay#142 again to see what was replaced on GitHub.",
        ),
        (
            EditStage::Saving,
            "A change of shop/pay#142 is on its way to GitHub.",
        ),
    ] {
        let mut ui = editing();
        ui.keys("!");
        // The page behind the form asks for news too.
        let (ask, _) = asked(&tick(&mut ui, 5)[..1]);
        show(&mut ui, with_change(on_github(with_edit(stage))));
        kept(&mut ui, ask);
        ui.key(ESC);
        says(&ui, text);
    }

    let mut ui = editing();
    ui.keys("!");
    let (ask, request) = asked(&ui.ctrl('s'));
    let StoryRequest::Send { id, .. } = request else {
        panic!("{request:?}");
    };
    ui.key(ESC);
    let why = "Nobody may change it.".into();
    answer(&mut ui, ask, StoryAnswer::NotSent { id, why });
    says(&ui, "Not on GitHub: Nobody may change it.");
}

/// A form in which only the repo or the type was chosen, as for stories of Jira.
#[test]
fn a_form_with_another_repo_or_type_is_asked_about() {
    for (ups, project, kind, focus) in [
        (2, "shop/web", "Story", "❯Repo"),
        (1, "shop/pay", "Bug", "❯Type"),
    ] {
        let mut ui = writing("shop/pay");
        for _ in 0..ups {
            ui.key(KeyCode::Up);
        }
        ui.key(ENTER);
        let (ask, _) = asked(&ui.keys("2"));
        let mut there = page();
        there.form.projects = vec!["shop/pay".into(), "shop/web".into()];
        there.form.project = project.into();
        there.input.project = project.into();
        there.form.kind = kind.into();
        there.input.kind = kind.into();
        answer(&mut ui, ask, StoryAnswer::Page(Box::new(there)));
        says(&ui, focus);

        assert_eq!(ui.ctrl('x'), [], "{project} {kind}");
        says(&ui, "Throw this story away?");
    }
}
