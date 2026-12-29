//! The first rows of an open story or pull request: the way back, its name, how it is, and
//! its tabs. The names of the screens give way to them.

use cruisectl::domain::{
    BoardKind, ItemRef, MergeBlock, MergeState, OwnTaskKind, Snapshot, StoryKey,
};
use cruisectl::protocol::ToEngine;
use cruisectl::ui::app::Effect;

use super::detail_support::*;
use super::issues::on_github;
use super::kanban::kanban;
use super::lists::{go_to, open};
use super::split_support::*;
use super::support::*;
use super::way_back::{follow, read};
use super::works_support::one;

fn top(ui: &Ui) -> String {
    ui.lines()[0].trim_end().to_string()
}

fn opened(s: Snapshot, number: u32) -> Ui {
    let mut ui = Ui::showing(s);
    ui.keys(&format!("/PAY-{number}"));
    ui.key(ENTER);
    ui.key(ENTER);
    ui
}

/// All that needs the user is gone, apart from what this story asks for.
fn only(number: u32) -> Snapshot {
    with(|s| {
        let key = StoryKey(format!("PAY-{number}"));
        s.stories.retain(|story| story.key == key);
        s.prs.retain(|pr| pr.story.as_ref() == Some(&key));
        s.sessions.retain(|session| session.story == key);
        s.runs.clear();
        s.works = Some(Vec::new());
    })
}

#[test]
fn two_rows_say_where_the_user_is_and_how_the_story_is() {
    let ui = opened(snapshot(), 142);

    let rows = ui.lines();
    assert!(
        rows[0].starts_with(" My work / PAY-142  Retry failed webhooks  "),
        "{}",
        rows[0]
    );
    assert!(
        rows[0].ends_with("In Progress   DEMO   5 more need you"),
        "{}",
        rows[0]
    );
    assert_eq!(
        rows[1].trim_end(),
        "[1 Overview]  2 Story   3 Agent   4 Changes   5 Review   6 Checks"
    );
    assert_eq!(rows[2], "─".repeat(80));
    assert_eq!(rows[3].trim_end(), "❯Needs you");
}

#[test]
fn the_brackets_go_with_the_open_tab() {
    let mut ui = opened(snapshot(), 142);

    ui.keys("6");
    assert!(ui.lines()[1].contains(" 5 Review  [6 Checks]"));
    ui.click("2 Story");
    assert!(ui.lines()[1].starts_with(" 1 Overview  [2 Story]  3 Agent "));
}

#[test]
fn a_click_on_the_screen_leads_back_to_it() {
    let mut ui = opened(snapshot(), 142);

    ui.click("My work");

    assert!(top(&ui).starts_with("[My work 6] Board"), "{}", top(&ui));
}

/// As after `Esc`, the story is no step to go back to.
#[test]
fn after_a_click_on_the_screen_esc_does_not_open_the_story_again() {
    for (command, name) in [(":work", "My work"), (":backlog", "Backlog")] {
        let mut ui = open(command, snapshot());
        go_to(&mut ui, "PAY-142");
        ui.key(ENTER);
        assert!(top(&ui).starts_with(&format!(" {name} / PAY-142 ")));

        ui.click(name);

        assert!(top(&ui).contains("Pipelines"), "{}", top(&ui));
        assert!(!ui.hints().contains("Esc"), "{name}: {}", ui.hints());
        ui.key(ESC);
        assert!(top(&ui).contains("Pipelines"), "{name}: {}", top(&ui));
    }
}

#[test]
fn a_click_on_the_screen_leads_there_during_a_search_too() {
    let mut ui = opened(snapshot(), 142);
    ui.keys("/webhook");
    ui.key(ENTER);
    assert!(ui.shows("Search: webhook"), "{}", ui.text());

    ui.click("My work");

    assert!(top(&ui).starts_with("[My work 6] Board"), "{}", top(&ui));
}

/// Where the name was, another screen has its name afterwards.
#[test]
fn a_double_click_on_the_way_back_goes_back_once() {
    let mut ui = open(":backlog", snapshot());
    go_to(&mut ui, "PAY-142");
    ui.key(ENTER);

    ui.double_click("Backlog");

    assert!(top(&ui).contains("[Backlog"), "{}", top(&ui));
    assert_eq!(ui.bottom().trim(), "");

    let mut ui = detail(snapshot(), story(142));
    read(&mut ui, 142, &[139]);
    follow(&mut ui, 139);

    ui.double_click("PAY-142 /");

    assert!(top(&ui).starts_with(" My work / PAY-142  "), "{}", top(&ui));
    assert_eq!(ui.bottom().trim(), "");
}

#[test]
fn the_other_screens_come_back_with_the_list() {
    let mut ui = opened(snapshot(), 142);
    assert!(!top(&ui).contains("Pipelines"));

    ui.key(ESC);

    assert!(top(&ui).contains("Pipelines"));
}

#[test]
fn a_linked_story_names_the_one_before_it() {
    let mut ui = detail(snapshot(), story(142));
    read(&mut ui, 142, &[139]);
    follow(&mut ui, 139);
    assert!(top(&ui).starts_with(" PAY-142 / PAY-139  "), "{}", top(&ui));

    ui.click("PAY-142 /");

    assert!(top(&ui).starts_with(" My work / PAY-142  "), "{}", top(&ui));
}

/// `Esc` would only end the search.
#[test]
fn a_click_on_the_story_before_leads_there_during_a_search_too() {
    let mut ui = detail(snapshot(), story(142));
    read(&mut ui, 142, &[139]);
    follow(&mut ui, 139);
    read(&mut ui, 139, &[]);
    ui.keys("/Line");
    ui.key(ENTER);
    assert!(ui.shows("Search: Line"), "{}", ui.text());

    ui.click("PAY-142 /");

    assert!(top(&ui).starts_with(" My work / PAY-142  "), "{}", top(&ui));
}

/// Issue 142 of the first repo, opened on top of 151 of the second one.
fn issue_after(repo: &str, before: &str) -> Ui {
    let first = ItemRef::Story(StoryKey(format!("{before}#151")));
    let mut ui = detail(issues(repo, before), first);
    ui.keys("gn");
    ui
}

fn issues(repo: &str, before: &str) -> Snapshot {
    let is_one = |key: &StoryKey| ["PAY-142", "PAY-151"].contains(&&*key.0);
    let mut data = real_snapshot();
    data.mute = true.into();
    data.stories.retain(|story| is_one(&story.key));
    data.prs.retain(|pr| pr.story.as_ref().is_some_and(is_one));
    let mut data = on_github(data);
    // Then the first one needs the user, and nothing else does.
    pr_in(&mut data, 88).merge = MergeState::Blocked {
        by: vec![MergeBlock::Conflict],
        gaps: Vec::new(),
    };
    let stories = data.stories.iter_mut().map(|story| &mut story.key);
    let of_prs = data.prs.iter_mut().filter_map(|pr| pr.story.as_mut());
    for key in stories.chain(of_prs) {
        let number = key.0.split(['-', '#']).next_back().expect("a number");
        let repo = if number == "151" { before } else { repo };
        key.0 = format!("{repo}#{number}");
    }
    data.runs.clear();
    data.works = Some(Vec::new());
    data
}

#[test]
fn an_issue_of_the_same_repo_is_only_a_number_on_the_way_back() {
    let repo = "partner-integrations/billing-api";
    let ui = issue_after(repo, repo);
    let start = format!(" #151 / {repo}#142  ");
    assert!(top(&ui).starts_with(&start), "{}", top(&ui));
}

/// The way back gives way, down to a mark that can still be clicked.
#[test]
fn a_long_way_back_never_cuts_what_is_open() {
    let other = "another-team-of-partners/billing-for-shops";
    for repo in [
        "partner-integrations/billing-api",
        "partner-integrations-team/billing-api-for-partners",
    ] {
        for before in [other, repo] {
            for width in [80, 100, 160] {
                let mut ui = issue_after(repo, before);
                ui.size = (width, 24);
                let row = top(&ui);
                // There is too little room for the longest one, even without a title.
                let has_room = width > 80 || repo.len() < 40;
                let (_, name) = repo.split_once('/').expect("a repo");
                let key = if has_room {
                    format!(" / {repo}#142  ")
                } else {
                    format!(" / …/{name}#142  ")
                };
                assert!(row.contains(&key), "{width}: {row}");
                assert!(row.ends_with("muted"), "{width}: {row}");

                let start = row.trim_start().chars().next().expect("a name");
                ui.click(&start.to_string());
                assert!(!top(&ui).contains("#142"), "{}", top(&ui));
            }
        }
    }
    let ui = issue_after("shop/pay", other);
    // The owner says the least.
    let start = " …/billing-for-shops#151 / shop/pay#142  ";
    assert!(top(&ui).starts_with(start), "{}", top(&ui));
}

/// "This run" would sound like the open one.
#[test]
fn a_run_before_has_the_name_of_its_workflow() {
    let mut ui = Ui::showing(snapshot());
    ui.key(ENTER);
    assert!(
        top(&ui).starts_with(" My work / Nightly e2e  "),
        "{}",
        top(&ui)
    );

    ui.keys("gn");

    assert!(top(&ui).starts_with(" Nightly e2e / "), "{}", top(&ui));
}

#[test]
fn a_long_way_back_never_cuts_the_name_of_a_run() {
    let repo = "partner-integrations-team/billing-api-for-partners";
    let mut data = issues(repo, repo);
    data.prs.clear();
    data.runs = snapshot().runs;
    data.runs.retain(|run| run.workflow == "Nightly e2e");
    let mut ui = detail(data, ItemRef::Story(StoryKey(format!("{repo}#151"))));

    ui.keys("gn");

    let row = top(&ui);
    assert!(
        row.starts_with(" …/billing-api-for-partners#151 / "),
        "{row}"
    );
    // Its repo may give way too, as it does without a way back.
    assert!(row.contains(" / Nightly e2e  shop/"), "{row}");
    assert!(row.contains("✗ failed"), "{row}");
}

/// A work has a page of its own if its story isn't here.
fn after_work(story: StoryKey) -> Ui {
    let data = one(|work| {
        work.story = story;
        work.branch = "feat/refunds".into();
    });
    let work = data.works.iter().flatten().next().expect("a work").id;
    let mut ui = detail(data, ItemRef::Work(work));
    ui.keys("gn");
    ui
}

#[test]
fn a_work_before_has_the_name_of_its_story_or_else_its_branch() {
    let ui = after_work(StoryKey("PAY-900".into()));
    assert!(top(&ui).starts_with(" PAY-900 / "), "{}", top(&ui));

    let ui = after_work(OwnTaskKind::TidyUp.key(uuid::Uuid::from_u128(7)));
    assert!(top(&ui).starts_with(" feat/refunds / "), "{}", top(&ui));
}

#[test]
fn a_board_without_sprints_leads_back_to_its_stories() {
    let mut ui = open(":backlog", kanban(BoardKind::Columns));
    go_to(&mut ui, "PAY-142");
    ui.key(ENTER);
    assert!(top(&ui).starts_with(" Stories / PAY-142 "), "{}", top(&ui));
}

/// `Esc` skips it too.
#[test]
fn a_linked_story_that_is_gone_is_no_way_back() {
    let mut ui = detail(snapshot(), story(142));
    read(&mut ui, 142, &[139]);
    follow(&mut ui, 139);

    show(
        &mut ui,
        with(|s| s.stories.retain(|story| story.key.0 != "PAY-142")),
    );

    assert!(top(&ui).starts_with(" My work / PAY-139  "), "{}", top(&ui));
}

#[test]
fn a_story_that_asks_for_nothing_counts_all_others() {
    let ui = opened(snapshot(), 151);
    assert!(top(&ui).ends_with("   6 need you"), "{}", top(&ui));
}

/// It is part of the open story, and stands on its page.
#[test]
fn a_run_of_the_open_story_is_none_of_the_others() {
    let data = with(|s| {
        let run = s.runs.iter_mut().find(|run| run.id == 3);
        run.expect("the run that waits").pr = Some(pr_id(88));
    });
    let ui = opened(data, 142);
    assert!(top(&ui).ends_with("   4 more need you"), "{}", top(&ui));
}

#[test]
fn if_nothing_else_needs_the_user_nothing_is_counted() {
    let ui = opened(only(142), 142);
    assert!(top(&ui).ends_with("In Progress   DEMO"), "{}", top(&ui));
}

#[test]
fn one_other_is_one() {
    let mut data = only(142);
    data.runs = snapshot().runs;
    data.runs.retain(|run| run.workflow == "Nightly e2e");
    let mut ui = opened(data, 142);
    ui.size = (100, 30);
    assert!(top(&ui).ends_with("   1 more needs you"), "{}", top(&ui));
}

#[test]
fn a_click_on_the_count_opens_the_next_one() {
    let mut ui = opened(snapshot(), 142);

    ui.click("5 more need you");

    assert!(
        ui.bottom().contains(" of 6 that need you: "),
        "{}",
        ui.bottom()
    );
}

/// The words can be clicked up to their end, and nothing beside them.
#[test]
fn the_marks_at_the_end_are_clicked_where_they_stand() {
    let last = |ui: &Ui, name: &str| {
        let (x, y) = ui.place_of(name);
        (x + u16::try_from(name.len()).expect("short") - 1, y)
    };
    let mut ui = opened(snapshot(), 142);
    let place = last(&ui, "5 more need you");
    ui.mouse(LEFT, place);
    assert!(ui.bottom().contains(" that need you: "), "{}", ui.bottom());

    let mut ui = opened(with(|s| s.mute = true.into()), 142);
    let place = last(&ui, "muted");
    assert_eq!(ui.mouse(LEFT, place), [Effect::Send(ToEngine::Mute(false))]);
    let mut ui = opened(with(|s| s.mute = true.into()), 142);
    let (x, y) = ui.place_of("muted");
    assert_eq!(ui.mouse(LEFT, (x - 1, y)), []);
}

#[test]
fn a_long_title_gives_way_and_the_count_before_the_state() {
    let long = with(|s| {
        for story in &mut s.stories {
            story.title = "Retry failed webhooks until each of them has arrived somewhere".into();
            story.status.name = "Waiting for the review".into();
        }
        s.mute = true.into();
    });
    let mut ui = opened(long, 142);

    let first = top(&ui);
    assert!(
        first.starts_with(" My work / PAY-142  Retry failed "),
        "{first}"
    );
    assert!(first.contains('…'), "{first}");
    assert!(
        first.ends_with("Waiting for the review   DEMO   muted"),
        "{first}"
    );

    ui.size = (160, 45);
    let first = top(&ui);
    assert!(
        first.contains("until each of them has arrived somewhere "),
        "{first}"
    );
    assert!(first.ends_with("   5 more need you"), "{first}");
}

#[test]
fn whoever_waits_for_a_notification_sees_that_they_are_muted() {
    let mut ui = opened(with(|s| s.mute = true.into()), 142);
    assert_eq!(ui.click("muted"), [Effect::Send(ToEngine::Mute(false))]);
}

#[test]
fn the_help_has_the_names_of_the_screens_above_it() {
    let mut ui = opened(snapshot(), 142);

    ui.keys("?");

    assert!(top(&ui).starts_with("[My work 6]"), "{}", top(&ui));
}

/// Behind the form, the text has as much room as before.
#[test]
fn a_form_over_a_story_leaves_its_text_where_it_was() {
    for form in ["c", "p", "s"] {
        let mut ui = detail(snapshot(), story(142));
        read(&mut ui, 142, &[139]);
        ui.keys("Gkk");
        let before = ui.lines();

        ui.keys(form);
        assert_ne!(ui.lines()[4..20], before[4..20], "no form after {form}");
        ui.key(ESC);

        assert_eq!(ui.lines()[..22], before[..22], "after {form}");
    }
}

/// Its tabs can't be used then.
#[test]
fn a_form_over_a_story_leaves_only_the_title_above_it() {
    let mut ui = opened(snapshot(), 142);

    ui.keys("p");

    let rows = ui.lines();
    assert!(rows[0].starts_with(" My work / PAY-142 "), "{}", rows[0]);
    assert_eq!(rows[1], "─".repeat(80));
    assert!(
        rows[2].starts_with(" Send shop/billing-api#88 "),
        "{}",
        rows[2]
    );
    assert!(!ui.shows("1 Overview"), "{}", ui.text());
}

#[test]
fn beside_other_panes_the_names_of_the_screens_stay() {
    let mut split = Split::columns((120, 45), &["alpha"]);
    split.window("v");
    split.keys("/PAY-142");
    split.key(ENTER);
    split.keys("gs4");

    let rows = split.ui.lines();
    assert!(rows[0].contains("[Agents"), "{}", rows[0]);
    // The names of all tabs have no room there.
    let shows = |ui: &Ui, tabs: &str| ui.lines().iter().any(|row| row.starts_with(tabs));
    assert!(
        shows(&split.ui, " 1  2  3 [4 Changes] 5  6 "),
        "{}",
        split.ui.text()
    );
    split.ui.click("5  6 ");
    assert!(
        shows(&split.ui, " 1  2  3  4 [5 Review] 6 "),
        "{}",
        split.ui.text()
    );
}

/// The title says which story it is, so it comes before what else needs the user.
#[test]
fn the_count_never_cuts_the_title() {
    let titled = |title: &str| {
        let data = with(|s| {
            let story = s.stories.iter_mut().find(|story| story.key.0 == "PAY-142");
            story.expect("the story").title = title.into();
        });
        top(&opened(data, 142))
    };

    let fits = titled("Retry failed webhooks");
    assert!(
        fits.contains("Retry failed webhooks  In Progress"),
        "{fits}"
    );
    assert!(fits.ends_with("  5 more need you"), "{fits}");
    let longer = titled("Retry all failed webhooks");
    assert!(longer.contains("Retry all failed webhooks   "), "{longer}");
    assert!(longer.ends_with("In Progress   DEMO"), "{longer}");
}

/// The text moves up, so that the row the menu is about stays in view.
#[test]
fn a_menu_below_moves_the_text_but_not_the_tabs() {
    let mut ui = opened(snapshot(), 142);
    ui.keys(&"j".repeat(30));
    let head = ui.lines()[..3].to_vec();
    let row = cursor(&ui).replace('❯', " ");
    let before = ui.place_of(row.trim()).1;
    ui.right_click(row.trim());

    assert!(ui.shows("Up Down Move"), "{}", ui.text());
    assert!(ui.place_of(row.trim()).1 < before, "{}", ui.text());
    assert_eq!(ui.lines()[..3], head, "{}", ui.text());
}
