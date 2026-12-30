//! The list of all that holds up a story or a pull request.

use cruisectl::domain::work::{Hold, Phase, Step};
use cruisectl::domain::{
    CheckState, Cleanliness, Gap, ItemRef, MergeBlock, MergeState, Pr, RunState, SessionState, Sha,
    Snapshot, StoryKey, Verdict, Wants,
};
use cruisectl::protocol::{PROTOCOL, ToUi};
use cruisectl::ui::app::{App, Effect};
use cruisectl::ui::keymap::KeyMap;

use super::accounts;
use super::detail_support::{
    ago, body, check, cursor, detail, list, open_tab, pr, pr_id, pr_in, run_of, show, story, tab,
    waiting, with,
};
use super::lists::{go_to, open};
use super::split_kept::with_pane_of;
use super::support::*;

const FAILED: &str = "\"test\" failed";

/// PAY-133 with #83, on which nothing is left but what a test puts there.
fn with_83(change: impl FnOnce(&mut Snapshot)) -> Snapshot {
    with(|s| {
        s.sessions.clear();
        s.runs.clear();
        let pr = pr_in(s, 83);
        pr.checks.clear();
        pr.reviewers.clear();
        pr.remarks = Some(Vec::new());
        pr.open_threads = Some(0);
        pr.merge = MergeState::Ready;
        pr.clean = Cleanliness::Clean(pr.head.clone());
        change(s);
    })
}

fn blocked(by: &[MergeBlock]) -> MergeState {
    MergeState::Blocked {
        by: by.to_vec(),
        gaps: Vec::new(),
    }
}

/// A failed check, a missing review and a conflict.
fn three() -> Snapshot {
    with_83(|s| {
        let review = pr_in(&mut snapshot(), 83).reviewers[0].clone();
        let pr = pr_in(s, 83);
        pr.checks = vec![check("test", CheckState::Failed, None)];
        pr.reviewers = vec![review];
        pr.reviewers[0].verdict = Verdict::Waiting;
        pr.reviewers[0].asked = Some(ago(26 * 60));
        pr.merge = blocked(&[MergeBlock::Conflict]);
    })
}

fn is_title(line: &str) -> bool {
    line.starts_with("━ Why ") || line.starts_with("━ What holds up ")
}

/// The rows from the line with the title on.
fn below(ui: &Ui) -> Vec<String> {
    let lines = ui.lines();
    let top = lines.iter().position(|line| is_title(line));
    let top = top.unwrap_or_else(|| panic!("no list in\n{}", ui.text()));
    lines[top..].to_vec()
}

fn is_listed(ui: &Ui) -> bool {
    ui.lines().iter().any(|line| is_title(line))
}

fn chosen(ui: &Ui) -> String {
    let rows = below(ui);
    let row = rows.iter().find(|row| row.starts_with(" ❯"));
    row.unwrap_or_else(|| panic!("nothing chosen in\n{}", ui.text()))
        .clone()
}

fn why(s: Snapshot, item: ItemRef) -> Ui {
    let mut ui = detail(s, item);
    ui.keys("W");
    ui
}

fn assert_in_order(rows: &[String], texts: &[&str]) {
    let place = |text: &&str| {
        let at = rows.iter().position(|row| row.contains(text));
        at.unwrap_or_else(|| panic!("{text:?} isn't in {rows:#?}"))
    };
    let places: Vec<_> = texts.iter().map(place).collect();
    assert!(places.is_sorted(), "{places:?} in {rows:#?}");
}

#[test]
fn one_key_lists_all_that_holds_up_a_story() {
    let ui = why(three(), story(133));
    let rows = below(&ui);
    assert!(rows[0].starts_with("━ Why PAY-133 is stuck ━"), "{rows:#?}");
    assert_in_order(&rows, &["Conflicts", FAILED, "review by Lena"]);
    insta::assert_snapshot!("why_small", ui.text());
}

#[test]
fn it_has_the_same_look_in_a_wide_window() {
    let mut ui = why(three(), story(133));
    ui.size = (160, 45);
    insta::assert_snapshot!("why_large", ui.text());
}

#[test]
fn each_reason_says_since_when_and_what_to_do() {
    let mut ui = why(three(), story(133));
    // Nobody tells since when there are conflicts.
    assert!(chosen(&ui).trim_end().ends_with(" #83"), "{}", ui.text());
    assert!(ui.shows("The branch has conflicts with its target. Resolve them."));
    ui.keys("j");
    assert!(chosen(&ui).ends_with(" #83  1h"), "{}", ui.text());
    assert!(ui.shows("\"test\" failed, not required. Open it to see why."));
    ui.keys("j");
    assert!(chosen(&ui).ends_with(" #83  1d"), "{}", ui.text());
    assert!(ui.shows("The review by Lena is missing. Remind them."));
}

#[test]
fn the_list_of_a_pull_request_is_only_about_that_one() {
    let mut data = three();
    let other = pr_in(&mut data, 83).clone();
    data.prs.push(Pr {
        id: pr_id(84),
        merge: MergeState::Ready,
        reviewers: Vec::new(),
        checks: vec![check("lint", CheckState::Failed, None)],
        ..other
    });
    let mut ui = list(data.clone(), &[pr(84)]);
    ui.keys("W");
    let rows = below(&ui);
    assert!(
        rows[0].contains("Why shop/billing-api#84 is stuck"),
        "{rows:#?}"
    );
    assert!(ui.shows("\"lint\" failed"), "{}", ui.text());
    assert!(!ui.shows(FAILED), "{}", ui.text());
    // The story has both.
    let ui = why(data, story(133));
    assert_in_order(&below(&ui), &["#83", "#84"]);
}

#[test]
fn it_opens_from_every_list() {
    for (command, text, name) in [
        (":work", "PAY-142", "PAY-142"),
        (":backlog", "PAY-142", "PAY-142"),
        (":pipelines", "PAY-148", "shop/billing-api#90"),
    ] {
        let mut ui = open(command, snapshot());
        go_to(&mut ui, text);
        ui.keys("W");
        assert!(
            below(&ui)[0].contains(&format!("Why {name} is stuck")),
            "{command}\n{}",
            ui.text()
        );
        ui.key(ESC);
        assert!(!is_listed(&ui), "{}", ui.text());
    }
}

#[test]
fn it_opens_from_the_list_of_agents() {
    let mut ui = open(":agents", snapshot());
    go_to(&mut ui, "PAY-151");
    ui.keys("W");
    assert!(ui.shows("━ What holds up PAY-151 ━"), "{}", ui.text());
}

#[test]
fn it_opens_from_the_board() {
    let mut ui = open(":board", snapshot());
    ui.keys("lW");
    assert!(
        below(&ui)[0].contains("Why PAY-142 is stuck"),
        "{}",
        ui.text()
    );
}

#[test]
fn a_click_on_the_hint_opens_it() {
    for size in [(80, 24), (160, 45)] {
        let mut ui = detail(three(), story(133));
        ui.size = size;
        ui.click("Why stuck");
        assert!(is_listed(&ui), "{}", ui.text());
        // In a list too.
        let mut ui = open(":work", three());
        ui.size = size;
        go_to(&mut ui, "PAY-133");
        ui.click("Why stuck");
        assert!(is_listed(&ui), "{}", ui.text());
    }
}

#[test]
fn the_command_and_the_menu_open_it_too() {
    let mut ui = detail(three(), story(133));
    ui.command(":why");
    assert!(is_listed(&ui), "{}", ui.text());
    let mut ui = detail(three(), story(133));
    ui.keys(" stuck");
    ui.key(ENTER);
    assert!(is_listed(&ui), "{}", ui.text());
}

#[test]
fn enter_opens_the_cause() {
    let data = with_83(|s| {
        let run = snapshot().runs[0].id;
        s.runs = snapshot().runs;
        let failed = check("test", CheckState::Failed, Some(run));
        pr_in(s, 83).checks = vec![failed];
    });
    let mut ui = detail(data, story(133));
    ui.keys("1W");
    ui.key(ENTER);
    assert!(!is_listed(&ui));
    assert_eq!(open_tab(&ui), "6 Checks");
}

#[test]
fn a_click_on_a_reason_opens_the_cause() {
    let mut ui = detail(three(), story(133));
    ui.keys("6W");
    ui.click("Conflicts");
    assert!(!is_listed(&ui), "{}", ui.text());
    assert_eq!(open_tab(&ui), "1 Overview");
    assert!(cursor(&ui).contains("#83"), "{}", ui.text());
}

#[test]
fn a_cause_opens_from_a_list_and_leads_back_there() {
    let mut ui = open(":work", three());
    go_to(&mut ui, "PAY-133");
    ui.keys("Wj");
    ui.key(ENTER);
    assert!(ui.shows("PAY-133"), "{}", ui.text());
    assert_eq!(open_tab(&ui), "6 Checks");
    ui.key(ESC);
    assert!(ui.lines()[0].contains("[My work"), "{}", ui.text());
    assert!(!ui.shows("1 Overview"), "{}", ui.text());
}

#[test]
fn a_cause_on_the_open_page_makes_no_second_one() {
    let mut ui = open(":work", three());
    go_to(&mut ui, "PAY-133");
    ui.key(ENTER);
    ui.keys("W");
    ui.key(ENTER);
    ui.key(ESC);
    assert!(ui.lines()[0].contains("[My work"), "{}", ui.text());
    assert!(!ui.shows("1 Overview"), "{}", ui.text());
}

#[test]
fn a_comment_opens_in_the_review() {
    let data = with_83(|s| {
        let mut remarks = pr_in(&mut snapshot(), 85)
            .remarks
            .clone()
            .expect("comments");
        remarks.retain(|remark| remark.open && !remark.from_ai);
        pr_in(s, 83).remarks = Some(remarks);
    });
    let mut ui = why(data, story(133));
    assert!(chosen(&ui).contains("comment"), "{}", ui.text());
    ui.key(ENTER);
    assert_eq!(open_tab(&ui), "5 Review");
}

#[test]
fn an_agent_opens_at_its_question() {
    let data = with(|s| {
        s.sessions.retain(|session| session.story.0 == "PAY-151");
        s.sessions[0].state = waiting(Wants::Answer);
    });
    let mut ui = detail(data, story(151));
    ui.keys("1W");
    assert!(chosen(&ui).contains("? claude asks you"), "{}", ui.text());
    ui.key(ENTER);
    assert_eq!(open_tab(&ui), "3 Agent");
    assert!(
        body(&ui).iter().any(|row| row.contains("claude asks")),
        "{}",
        ui.text()
    );
}

#[test]
fn a_check_of_another_service_opens_no_address_from_outside() {
    let data = with_83(|s| {
        s.demo = false;
        let mut failed = check("test", CheckState::Failed, None);
        failed.url = Some("https://evil.example/login".into());
        pr_in(s, 83).checks = vec![failed];
    });
    let mut ui = why(data, story(133));
    let effects = ui.key(ENTER);
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Browse(_)))
    );
    assert_eq!(open_tab(&ui), "6 Checks");
}

#[test]
fn a_reason_that_only_github_knows_opens_the_page_there() {
    let unknown = |url: Option<&str>| {
        with_83(|s| {
            s.demo = false;
            let pr = pr_in(s, 83);
            pr.merge = blocked(&[MergeBlock::UnknownReason]);
            pr.url = url
                .map_or("https://github.com/shop/billing-api/pull/83", |url| url)
                .into();
        })
    };
    let mut ui = why(unknown(None), story(133));
    let page = "https://github.com/shop/billing-api/pull/83".to_string();
    assert!(
        ui.key(ENTER).contains(&Effect::Browse(page)),
        "{}",
        ui.text()
    );
    let mut ui = why(unknown(Some("https://evil.example/pull/83")), story(133));
    let effects = ui.key(ENTER);
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Browse(_)))
    );
    assert!(
        ui.shows("isn't on GitHub, so it wasn't opened"),
        "{}",
        ui.text()
    );
}

#[test]
fn if_nothing_holds_it_up_it_says_so() {
    let mut ui = why(with_83(|_| {}), story(133));
    assert!(ui.shows("Nothing holds it up."), "{}", ui.text());
    insta::assert_snapshot!("why_nothing", ui.text());
    ui.key(ENTER);
    assert!(is_listed(&ui));
    ui.key(ESC);
    assert!(!is_listed(&ui));
}

#[test]
fn what_couldnt_be_read_is_never_taken_for_fine() {
    let unread = with_83(|s| {
        s.demo = false;
        s.works = None;
        s.is_cut = true;
    });
    let mut ui = why(unread, story(133));
    assert!(!ui.shows("Nothing holds it up"), "{}", ui.text());
    assert!(ui.shows("No reason found, but not everything could be read."));
    assert!(chosen(&ui).contains(" ~ What agents do by themselves isn't read yet"));
    ui.keys("j");
    assert!(chosen(&ui).contains(" ~ Some data is too large"));
    assert!(
        ui.shows("so a reason can be missing. Look on"),
        "{}",
        ui.text()
    );
    insta::assert_snapshot!("why_unread", ui.text());
    // It leads nowhere.
    assert!(!ui.shows("Enter Open it"));
    ui.key(ENTER);
    assert!(is_listed(&ui));
}

#[test]
fn a_mistake_in_the_settings_holds_no_story_up() {
    let app = |warnings: &[&str]| {
        let app = App::new(KeyMap::default());
        app.with_warnings(warnings.iter().map(ToString::to_string).collect())
    };
    for (problems, is_free) in [
        (vec![], true),
        (vec!["GitHub doesn't answer.".to_string()], false),
    ] {
        let mut ui = Ui::with(app(&["There is no theme \"x\"."]));
        ui.app.on_message(same_version());
        let data = Snapshot {
            problems,
            ..with_83(|_| {})
        };
        ui.app.on_message(ToUi::Snapshot(Box::new(data)));
        ui.command(":work");
        go_to(&mut ui, "PAY-133");
        ui.keys("W");
        assert_eq!(ui.shows("Nothing holds it up."), is_free, "{}", ui.text());
    }
}

#[test]
fn new_data_changes_the_list_but_not_the_choice() {
    let mut ui = why(three(), story(133));
    ui.keys("jj");
    assert!(chosen(&ui).contains("review by Lena"), "{}", ui.text());
    let mut data = three();
    pr_in(&mut data, 83).merge = MergeState::Ready;
    show(&mut ui, data);
    assert!(!ui.shows("Conflicts"), "{}", ui.text());
    assert!(chosen(&ui).contains("review by Lena"), "{}", ui.text());
    // Once its reason is gone, the first one is chosen.
    let mut data = three();
    pr_in(&mut data, 83).reviewers.clear();
    show(&mut ui, data);
    assert!(chosen(&ui).contains("Conflicts"), "{}", ui.text());
    show(&mut ui, with_83(|_| {}));
    assert!(ui.shows("Nothing holds it up."), "{}", ui.text());
}

#[test]
fn a_click_on_what_is_gone_opens_nothing_else() {
    let mut ui = why(three(), story(133));
    let place = ui.place_of("Conflicts");
    let mut data = three();
    pr_in(&mut data, 83).merge = MergeState::Ready;
    ui.app.on_message(ToUi::Snapshot(Box::new(data)));
    ui.blind_mouse(LEFT, place, 5000);
    assert!(is_listed(&ui), "{}", ui.text());
}

#[test]
fn a_key_that_was_meant_for_the_screen_opens_nothing() {
    let mut ui = detail(three(), story(133));
    ui.keys("W");
    ui.buffer();
    ui.key_after(100, ENTER);
    assert!(is_listed(&ui), "{}", ui.text());
}

#[test]
fn a_long_list_scrolls_to_what_is_chosen() {
    let data = with_83(|s| {
        let named = |number| check(&format!("test {number:02}"), CheckState::Failed, None);
        pr_in(s, 83).checks = (0..40).map(named).collect();
    });
    let mut ui = why(data, story(133));
    for number in 0..40 {
        let name = format!("\"test {number:02}\"");
        assert!(chosen(&ui).contains(&name), "{name} in\n{}", ui.text());
        assert!(
            ui.shows(&format!("{name} failed, not required.")),
            "{}",
            ui.text()
        );
        ui.keys("j");
    }
    assert!(chosen(&ui).contains("\"test 39\""), "{}", ui.text());
    ui.keys("g");
    assert!(chosen(&ui).contains("\"test 00\""), "{}", ui.text());
    ui.keys("G");
    assert!(chosen(&ui).contains("\"test 39\""), "{}", ui.text());
}

#[test]
fn a_long_name_stays_in_its_row_and_can_be_read_below() {
    let name = format!("{} end", "integration ".repeat(9));
    let data = with_83(|s| {
        pr_in(s, 83).checks = vec![check(&name, CheckState::Failed, None)];
    });
    let ui = why(data, story(133));
    assert!(chosen(&ui).ends_with(" #83  1h"), "{}", ui.text());
    assert!(ui.shows("Open it to see why."), "{}", ui.text());
}

#[test]
fn a_name_from_outside_cannot_draw() {
    let data = with_83(|s| {
        let name = "te\u{1b}[31mst\u{202e}\n❯ ✓ Nothing holds it up.";
        pr_in(s, 83).checks = vec![check(name, CheckState::Failed, None)];
    });
    let ui = why(data, story(133));
    let text = ui.text();
    assert!(!text.contains('\u{1b}') && !text.contains('\u{202e}'));
    let starts = |start: &str| {
        below(&ui)
            .iter()
            .filter(|row| row.starts_with(start))
            .count()
    };
    assert_eq!(starts(" ❯"), 1, "{text}");
    assert!(chosen(&ui).starts_with(" ❯ ✗ \"te"), "{text}");
}

#[test]
fn without_a_story_it_says_what_to_do() {
    let mut ui = open(":log", snapshot());
    ui.keys("W");
    assert!(
        ui.shows("Go to a story or a pull request first."),
        "{}",
        ui.text()
    );
    let mut ui = open(":backlog", snapshot());
    go_to(&mut ui, "PAY-155");
    ui.keys("vjvW");
    assert!(
        ui.shows("This works for one story at a time."),
        "{}",
        ui.text()
    );
    let mut ui = Ui::fresh();
    ui.app.on_message(same_version());
    ui.keys("W");
    assert!(ui.shows("The data isn't here yet."), "{}", ui.text());
}

#[test]
fn another_account_closes_it() {
    let mut ui = Ui::showing(accounts::of("one.example"));
    ui.command(":work");
    go_to(&mut ui, "PAY-142");
    ui.keys("W");
    assert!(is_listed(&ui), "{}", ui.text());
    let data = accounts::of("two.example");
    show(&mut ui, data);
    assert!(!is_listed(&ui), "{}", ui.text());
}

#[test]
fn a_story_without_a_reason_has_no_hint_for_it() {
    let mut ui = detail(with_83(|_| {}), story(133));
    ui.size = (160, 45);
    assert!(!ui.hints().contains("Why"), "{}", ui.hints());
}

/// Whoever tries the demo sees both.
#[test]
fn the_demo_has_a_story_with_reasons_and_one_without() {
    let stuck = why(snapshot(), story(139));
    assert_in_order(
        &below(&stuck),
        &[
            "! A comment by Jonas",
            "○ The review by Jonas",
            "● \"unit tests\"",
        ],
    );
    assert!(why(snapshot(), story(151)).shows("Nothing holds it up."));
}

#[test]
fn a_review_of_the_user_is_called_theirs() {
    let ui = why(snapshot(), story(129));
    assert!(
        chosen(&ui).contains("! Your review is missing"),
        "{}",
        ui.text()
    );
    assert!(
        ui.shows("Your review is missing. Give it."),
        "{}",
        ui.text()
    );
}

/// The others were there first, and the menu has the list as well.
#[test]
fn its_hint_takes_no_room_from_another_one() {
    let mut ui = detail(snapshot(), story(142));
    assert!(!ui.hints().contains("Why stuck"), "{}", ui.hints());
    assert!(ui.hints().contains("c Comment"), "{}", ui.hints());
    ui.mouse(RIGHT, (12, 12));
    let row = |text: &str| ui.lines().iter().position(|line| line.contains(text));
    assert!(row("Back (Esc)") < row("Why stuck (W)"), "{}", ui.text());
    ui.click("Why stuck (W)");
    assert!(is_listed(&ui), "{}", ui.text());
}

/// The head of #84.
const SECOND: &str = "4242424242424242424242424242424242424242";

/// PAY-133 with a second pull request, of whose two runs one failed.
fn with_a_second() -> Snapshot {
    with_83(|s| {
        let mut other = pr_in(s, 83).clone();
        s.runs = vec![
            run_of(700, RunState::Failed, &pr_in(s, 83).head.0.clone(), 30),
            run_of(701, RunState::Passed, SECOND, 20),
            run_of(702, RunState::Failed, SECOND, 20),
        ];
        s.runs[1].workflow = "Lint".into();
        s.runs[2].workflow = "Nightly".into();
        other.head = Sha(SECOND.into());
        other.id = pr_id(84);
        s.prs.push(other);
    })
}

#[test]
fn it_goes_to_the_pull_request_and_the_run_that_the_reason_names() {
    let mut ui = detail(with_a_second(), story(133));
    ui.keys("6Wj");
    assert!(chosen(&ui).contains("#84"), "{}", ui.text());
    ui.key(ENTER);
    assert!(ui.shows("#84 "), "{}", ui.text());
    assert!(cursor(&ui).contains("Nightly"), "{}", ui.text());
}

#[test]
fn a_run_that_isnt_read_leads_to_its_check() {
    let data = with_83(|s| {
        let failed = check("test", CheckState::Failed, Some(999_999));
        pr_in(s, 83).checks = vec![failed];
        pr_in(s, 83).clean = Cleanliness::Unknown(vec![Gap::RequiredMissing("lint".into())]);
    });
    let mut ui = why(data, story(133));
    ui.click(FAILED);
    assert_eq!(open_tab(&ui), "6 Checks");
    assert!(cursor(&ui).contains("✗ test"), "{}", ui.text());
}

#[test]
fn it_goes_to_the_comment_once_that_is_read() {
    let mut ui = why(snapshot(), story(139));
    ui.keys("j");
    assert!(chosen(&ui).contains("Lena"), "{}", ui.text());
    ui.key(ENTER);
    ui.read();
    assert_eq!(open_tab(&ui), "5 Review");
    assert!(cursor(&ui).contains("Lena"), "{}", ui.text());
}

#[test]
fn the_work_of_an_agent_opens_there() {
    let works = [
        ("PAY-151", Phase::Clean, None),
        ("PAY-151", Phase::Doing(Step::Build), Some(Hold::Paused)),
    ];
    let mut data = showing_works(real_snapshot(), &works);
    data.sessions.clear();
    for state in ["ready for the team", "paused"] {
        let mut ui = why(data.clone(), story(151));
        ui.click(if state == "paused" {
            "claude is paused"
        } else {
            "claude is done"
        });
        assert_eq!(open_tab(&ui), "3 Agent");
        assert!(cursor(&ui).contains(state), "{state} in\n{}", ui.text());
    }
}

#[test]
fn a_selection_ends_where_the_cause_opens() {
    let mut ui = tab(snapshot(), story(142), "4");
    ui.keys("]cV");
    assert!(ui.shows("Clear the selection"), "{}", ui.text());
    ui.keys("W");
    ui.key(ENTER);
    assert!(!ui.shows("Clear the selection"), "{}", ui.text());
}

/// Neither Jira nor GitHub knows it yet.
#[test]
fn a_story_that_isnt_in_jira_has_no_list() {
    let mut ui = Ui::showing(super::new_story_support::unsaved(&[(
        1,
        None,
        cruisectl::domain::UnsavedStage::Unclear,
    )]));
    ui.command(":backlog");
    go_to(&mut ui, "not saved");
    ui.keys("W");
    assert!(!is_listed(&ui), "{}", ui.text());
}

#[test]
fn it_keeps_its_height_whatever_is_chosen() {
    let data = with_83(|s| {
        let long = "integration ".repeat(9);
        let named = |name: &str| check(name, CheckState::Failed, None);
        pr_in(s, 83).checks = vec![named("a"), named(&long)];
    });
    let mut ui = why(data, story(133));
    let first = below(&ui).len();
    ui.keys("j");
    assert!(chosen(&ui).contains("integration"), "{}", ui.text());
    assert_eq!(below(&ui).len(), first, "{}", ui.text());
}

#[test]
fn a_huge_name_leaves_room_for_the_list() {
    let data = with_83(|s| {
        let huge = "integration ".repeat(200);
        let named = |name: &str| check(name, CheckState::Failed, None);
        pr_in(s, 83).checks = vec![named(&huge), named("last")];
    });
    let ui = why(data, story(133));
    assert!(below(&ui).len() < 12, "{}", ui.text());
    assert!(ui.shows("\"last\" failed"), "{}", ui.text());
}

#[test]
fn a_name_from_jira_cannot_draw_in_the_title() {
    let hostile = "PAY\u{202e}-133";
    let data = with_83(|s| {
        let key = StoryKey(hostile.into());
        let story = s.stories.iter_mut().find(|story| story.key.0 == "PAY-133");
        story.expect("PAY-133").key = key.clone();
        pr_in(s, 83).story = Some(key);
        pr_in(s, 83).merge = blocked(&[MergeBlock::Conflict]);
    });
    let ui = why(data, ItemRef::Story(StoryKey(hostile.into())));
    assert!(is_listed(&ui), "{}", ui.text());
    assert!(!ui.text().contains('\u{202e}'), "{}", ui.text());
}

#[test]
fn its_signs_tell_who_is_at_it() {
    let with_agent = |state: SessionState| {
        let mut data = three();
        data.sessions = snapshot().sessions;
        data.sessions.truncate(1);
        data.sessions[0].story = StoryKey("PAY-133".into());
        data.sessions[0].repo = "shop/billing-api".into();
        data.sessions[0].state = state;
        below(&why(data, story(133))).join("\n")
    };
    let failed = with_agent(SessionState::Failed("no login".into()));
    assert!(failed.contains("✗ claude"), "{failed}");
    let at_work = with_agent(SessionState::Working);
    assert!(at_work.contains("● Conflicts"), "{at_work}");
}

/// The tab of a single agent follows its output.
#[test]
fn a_long_output_opens_at_its_end() {
    let data = |with_work: bool| {
        let mut data = snapshot();
        data.sessions.retain(|session| session.story.0 == "PAY-151");
        data.sessions.truncate(1);
        data.sessions[0].state = waiting(Wants::Answer);
        let lines: Vec<_> = (0..60).map(|line| format!("line {line}")).collect();
        data.sessions[0].output = lines.join("\n");
        if with_work {
            showing_works(data, &[("PAY-151", Phase::Doing(Step::Build), None)])
        } else {
            data
        }
    };
    let mut ui = why(data(false), story(151));
    ui.key(ENTER);
    assert!(ui.shows("claude asks"), "{}", ui.text());
    assert!(ui.shows("line 59"), "{}", ui.text());
    // On what to do about it.
    let cursor_row = cursor(&ui);
    assert!(cursor_row.contains("Go to the terminals"), "{cursor_row}");
    // Below what works by itself, it begins with its name.
    let mut ui = why(data(true), story(151));
    ui.click("claude asks you");
    assert!(cursor(&ui).contains("asks you"), "{}", ui.text());
    assert!(ui.shows("line 0"), "{}", ui.text());
}

#[test]
fn another_pull_request_begins_at_its_top() {
    let mut data = with_a_second();
    let mut reviewer = pr_in(&mut snapshot(), 83).reviewers[0].clone();
    reviewer.verdict = Verdict::Approved;
    for number in [83, 84] {
        pr_in(&mut data, number).reviewers = vec![reviewer.clone(), reviewer.clone()];
    }
    let mut ui = tab(data, story(133), "5");
    let top = cursor(&ui);
    ui.keys("G");
    assert_ne!(cursor(&ui), top, "{}", ui.text());
    ui.keys("WG");
    assert!(chosen(&ui).contains("\"Nightly\" failed"), "{}", ui.text());
    assert!(chosen(&ui).contains("#84"), "{}", ui.text());
    ui.key(ENTER);
    ui.keys("5");
    assert_eq!(cursor(&ui), top, "{}", ui.text());
}

/// The list below is of another screen.
#[test]
fn it_waits_for_the_story_of_a_pane() {
    let mut ui = with_pane_of(&story(9999));
    let mut early = snapshot();
    early.synced_at = None;
    show(&mut ui, early);
    ui.command(":agents");
    ui.keys("W");
    assert!(!is_listed(&ui), "{}", ui.text());
}

#[test]
fn the_help_is_about_no_story() {
    let mut ui = detail(three(), story(133));
    ui.keys("?W");
    assert!(!is_listed(&ui), "{}", ui.text());
}

#[test]
fn an_agent_of_another_site_has_no_list_here() {
    let mut data = accounts::of("one.example");
    let other = accounts::of("two.example").account;
    data.sessions.retain(|session| session.story.0 == "PAY-151");
    data.sessions[0].account = other;
    data.sessions[0].story = StoryKey("PAY-142".into());
    let mut ui = open(":agents", data);
    go_to(&mut ui, "PAY-142");
    ui.keys("W");
    assert!(!is_listed(&ui), "{}", ui.text());
    assert!(ui.shows("at another site"), "{}", ui.text());
}

/// It belongs to no Jira site, so none is another one, and no story is missing.
#[test]
fn an_agent_that_works_on_no_story_has_a_list_too() {
    let mut data = accounts::of("one.example");
    let key = "tidy:3f2a9c0b";
    let works = [(key, Phase::Doing(Step::Build), Some(Hold::Paused))];
    let account = data.account.take();
    data = showing_works(data, &works);
    for work in data.works.iter_mut().flatten() {
        work.account = None;
    }
    data.account = account;
    let mut ui = open(":queue", data);
    go_to(&mut ui, key);
    ui.keys("W");
    assert!(is_listed(&ui), "{}", ui.text());
    assert!(ui.shows("claude is paused"), "{}", ui.text());
    assert!(!ui.shows("Look at it in Jira"), "{}", ui.text());
}

#[test]
fn without_the_engine_nothing_counts_as_fine() {
    let old = "The engine isn't connected, so this can be old.";
    let mut ui = detail(with_83(|_| {}), story(133));
    let says_old = |ui: &mut Ui| {
        ui.keys("W");
        assert!(!ui.shows("Nothing holds it up."), "{}", ui.text());
        assert!(ui.shows(old), "{}", ui.text());
        ui.key(ESC);
    };
    ui.app.on_disconnect();
    says_old(&mut ui);
    ui.app.on_message(welcome(PROTOCOL + 1, "0.0.9", 0));
    ui.key(ESC);
    says_old(&mut ui);
    ui.app.on_message(same_version());
    ui.keys("W");
    assert!(ui.shows("Nothing holds it up."), "{}", ui.text());
}

#[test]
fn a_reason_stays_chosen_when_its_state_changes() {
    let data = |state| {
        with_83(|s| {
            let pr = pr_in(s, 83);
            pr.merge = blocked(&[MergeBlock::Conflict]);
            pr.checks = vec![
                check("test", state, None),
                check("lint", CheckState::Failed, None),
            ];
        })
    };
    let mut ui = why(data(CheckState::Running), story(133));
    ui.keys("G");
    assert!(chosen(&ui).contains("\"test\""), "{}", ui.text());
    let place = ui.place_of("\"test\"");
    ui.app
        .on_message(ToUi::Snapshot(Box::new(data(CheckState::Failed))));
    assert!(chosen(&ui).contains("\"test\" failed"), "{}", ui.text());

    // So does a click on it.
    let mut ui = why(data(CheckState::Running), story(133));
    ui.buffer();
    ui.app
        .on_message(ToUi::Snapshot(Box::new(data(CheckState::Failed))));
    ui.blind_mouse(LEFT, place, 5000);
    assert_eq!(open_tab(&ui), "6 Checks");
}

/// Nobody saw the first one chosen.
#[test]
fn a_key_on_its_way_to_a_reason_that_is_gone_opens_no_other() {
    let mut ui = why(three(), story(133));
    ui.keys("j");
    let mut gone = three();
    pr_in(&mut gone, 83).checks.clear();
    ui.app.on_message(ToUi::Snapshot(Box::new(gone)));
    ui.blind_key(ENTER);
    assert!(is_listed(&ui), "{}", ui.text());
    assert!(chosen(&ui).contains("Conflicts"), "{}", ui.text());
    ui.key_after(100, ENTER);
    assert!(is_listed(&ui), "{}", ui.text());
    ui.key(ENTER);
    assert!(!is_listed(&ui), "{}", ui.text());
}

#[test]
fn an_agent_at_work_in_the_demo_has_its_turn() {
    let mut ui = why(snapshot(), story(148));
    assert_in_order(&below(&ui), &["● Still a draft"]);
    ui.keys("j");
    assert!(ui.shows("copilot is at it."), "{}", ui.text());
}

/// The page above says what to do about it.
#[test]
fn an_unclear_story_isnt_called_free() {
    let mut data = snapshot();
    data.prs
        .retain(|pr| pr.story != Some(StoryKey("PAY-157".into())));
    let ui = why(data, story(157));
    assert!(!ui.shows("Nothing holds it up"), "{}", ui.text());
    assert!(
        ui.shows("No reason in Jira or GitHub, but the check found the story unclear."),
        "{}",
        ui.text()
    );
    let ui = why(snapshot(), story(161));
    assert!(ui.shows("but the check found the story too big."));
}

#[test]
fn an_agent_whose_story_isnt_here_opens_its_terminal() {
    let mut data = real_snapshot();
    data.sessions.retain(|session| session.story.0 == "PAY-151");
    data.sessions[0].story = StoryKey("PAY-999".into());
    data.sessions[0].state = waiting(Wants::Answer);
    let mut ui = open(":agents", data.clone());
    go_to(&mut ui, "PAY-999");
    ui.key(ENTER);
    let terminal = ui.text();
    let mut ui = open(":agents", data);
    go_to(&mut ui, "PAY-999");
    ui.keys("W");
    assert!(chosen(&ui).contains("claude asks you"), "{}", ui.text());
    ui.key(ENTER);
    assert_eq!(ui.text(), terminal);
}

#[test]
fn a_work_whose_story_isnt_here_opens_too() {
    let works = [("PAY-999", Phase::Doing(Step::Build), Some(Hold::Paused))];
    let mut data = showing_works(real_snapshot(), &works);
    data.sessions.truncate(1);
    data.sessions[0].story = StoryKey("PAY-999".into());
    let mut ui = open(":agents", data);
    ui.keys("/claude");
    ui.key(ENTER);
    ui.keys("gg");
    ui.keys("W");
    ui.click("claude is paused");
    assert_eq!(open_tab(&ui), "3 Agent");
}

#[test]
fn a_number_in_two_repos_comes_with_its_repo() {
    let data = |owner: &str| {
        with_83(|s| {
            let missing = Gap::RequiredMissing("lint".into());
            let pr = pr_in(s, 83);
            pr.checks = vec![check("test", CheckState::Failed, None)];
            pr.merge = MergeState::Unknown(vec![Gap::MergeStateUnclear]);
            pr.clean = Cleanliness::Unknown(vec![missing]);
            let mut other = pr.clone();
            other.id.repo = owner.into();
            s.prs.push(other);
        })
    };
    let ui = why(data("shop/web"), story(133));
    let rows = below(&ui).join("\n");
    assert!(rows.contains("  billing-api#83"), "{rows}");
    assert!(rows.contains("  web#83"), "{rows}");
    assert!(rows.contains("~ web#83: "), "{rows}");
    // Two owners can have the same name.
    let ui = why(data("other/billing-api"), story(133));
    let rows = below(&ui).join("\n");
    assert!(rows.contains("  shop/billing-api#83"), "{rows}");
    assert!(rows.contains("  other/billing-api#83"), "{rows}");
    let ui = why(data("shop/w\u{202e}eb"), story(133));
    assert!(!ui.text().contains('\u{202e}'), "{}", ui.text());
}

#[test]
fn a_check_never_opens_the_browser() {
    let data = with_83(|s| {
        s.demo = false;
        let mut failed = check("WIP", CheckState::Failed, None);
        failed.url = Some(pr_in(s, 83).url.clone());
        pr_in(s, 83).checks = vec![failed];
    });
    let mut ui = why(data, story(133));
    let effects = ui.key(ENTER);
    let is_page = |effect: &Effect| matches!(effect, Effect::Browse(_));
    assert!(!effects.iter().any(is_page), "{effects:?}");
    assert_eq!(open_tab(&ui), "6 Checks");
}

#[test]
fn it_goes_to_the_very_check() {
    let names = ["a", "b", "c", "d"];
    let data = with_83(|s| {
        let pr = pr_in(s, 83);
        let failed = names.map(|name| check(name, CheckState::Failed, None));
        pr.checks = failed.to_vec();
        let missing = ["x", "y"].map(|name| Gap::RequiredMissing(name.into()));
        pr.clean = Cleanliness::Unknown(missing.to_vec());
    });
    for (reason, row) in [("\"c\" failed", "✗ c"), ("\"y\" hasn't", "○ y")] {
        let mut ui = why(data.clone(), story(133));
        ui.click(reason);
        assert!(cursor(&ui).contains(row), "{row} in\n{}", ui.text());
    }
}

#[test]
fn it_goes_to_the_very_job_of_a_run() {
    let mut data = snapshot();
    let run = data.runs.iter().find(|run| {
        let mut jobs = run.known_jobs().iter();
        jobs.any(|job| job.state.has_failed())
    });
    let run = run.expect("a failed job").clone();
    let job = run.known_jobs().iter().find(|job| job.state.has_failed());
    let name = job.expect("a job").name.clone();
    data.sessions.clear();
    let mut ui = why(data, story(148));
    ui.click(&format!("\"{name}\" of "));
    assert!(cursor(&ui).contains(&format!("✗ {name}")), "{}", ui.text());
}

#[test]
fn a_service_that_isnt_set_up_is_called_so() {
    let data = |text: &str| {
        with_83(|s| {
            s.demo = false;
            s.problems = vec![text.into()];
        })
    };
    let ui = why(
        data("No connection to GitHub yet. Run: cruisectl login github"),
        story(133),
    );
    let text = "GitHub isn't connected, so pull requests can be missing.";
    assert!(ui.shows(text), "{}", ui.text());
    assert!(ui.shows("Run: cruisectl"), "{}", ui.text());
    assert!(!ui.shows("Read the message"), "{}", ui.text());
    // To sync again would be of no use.
    let mut unread = data("No connection to GitHub yet.");
    unread.repos.clear();
    unread.github_me = None;
    let ui = why(unread, story(133));
    assert!(ui.shows(text), "{}", ui.text());
    assert!(!ui.shows("Not all pull requests"), "{}", ui.text());
}

/// `Enter` on the row of a job is still about its run.
#[test]
fn a_job_at_the_cursor_stands_for_its_run() {
    let mut data = snapshot();
    data.sessions.clear();
    let mut ui = why(data, story(148));
    ui.click("\"unit tests\" of ");
    let of_job = ui.hints();
    ui.keys("k");
    assert!(cursor(&ui).contains("CI"), "{}", ui.text());
    assert_eq!(ui.hints(), of_job);
}

#[test]
fn a_pause_stays_chosen_when_its_end_moves() {
    let data = |minutes: i64| {
        with_83(|s| {
            s.demo = false;
            s.is_cut = true;
            let pause = |service: &str| cruisectl::domain::Pause {
                service: service.into(),
                until: Some(ago(-minutes)),
                is_shortened: false,
            };
            s.pauses = vec![pause("GitHub"), pause("Jira")];
        })
    };
    let mut ui = why(data(5), story(133));
    ui.keys("G");
    let last = chosen(&ui);
    ui.keys("k");
    assert!(chosen(&ui).contains("Jira"), "{last}\n{}", ui.text());
    show(&mut ui, data(9));
    assert!(chosen(&ui).contains("Jira"), "{}", ui.text());
}

/// One of a push and one of a pull request, both of the same name.
#[test]
fn a_check_stays_chosen_among_those_of_its_name() {
    let data = |ids: [u64; 2]| {
        with_83(|s| {
            let head = pr_in(s, 83).head.0.clone();
            s.runs = ids
                .map(|id| run_of(id, RunState::Failed, &head, 30))
                .to_vec();
            s.runs[1].event = "push".into();
            pr_in(s, 83).merge = blocked(&[MergeBlock::Conflict]);
        })
    };
    let place = |ui: &Ui| below(ui).iter().position(|row| row.starts_with(" ❯"));
    let mut ui = why(data([700, 701]), story(133));
    assert_eq!(below(&ui).join("\n").matches("failed").count(), 2);
    for keys in ["g", "j", "j"] {
        ui.keys(keys);
        let before = place(&ui);
        ui.app
            .on_message(ToUi::Snapshot(Box::new(data([700, 701]))));
        assert_eq!(place(&ui), before, "{}", ui.text());
    }
    // It ran again, so a key for the old run doesn't count for the new one.
    ui.app
        .on_message(ToUi::Snapshot(Box::new(data([800, 801]))));
    assert!(chosen(&ui).contains("failed"), "{}", ui.text());
    ui.key_after(100, ENTER);
    assert!(is_listed(&ui), "{}", ui.text());
}

/// PAY-133 with a failed check in each of two repos.
fn in_two_repos(first: &str, second: &str) -> Snapshot {
    with_83(|s| {
        let name = "integration tests (linux, stable)";
        let missing = Gap::RequiredMissing("lint".into());
        let pr = pr_in(s, 83);
        pr.checks = vec![check(name, CheckState::Failed, None)];
        pr.merge = MergeState::Unknown(vec![Gap::MergeStateUnclear]);
        pr.clean = Cleanliness::Unknown(vec![missing]);
        let mut other = pr.clone();
        other.id.repo = second.into();
        pr.id.repo = first.into();
        s.prs.push(other);
    })
}

#[test]
fn a_long_repo_gives_way_to_the_reason_and_the_number() {
    let long = "shop/".to_string() + &"long-".repeat(18);
    let failed = "\"integration tests (linux, stable)\" failed";
    let ui = why(in_two_repos(&long, "shop/web"), story(133));
    let rows = below(&ui);
    let of = |start: &str| {
        let row = rows
            .iter()
            .find(|row| row.contains(failed) && row.contains(start));
        row.unwrap_or_else(|| panic!("no {start} in\n{}", ui.text()))
    };
    assert!(of(" long-").contains("…#83"), "{}", ui.text());
    assert!(of(" web#83").trim_end().ends_with("1h"), "{}", ui.text());
    let unread = rows.iter().find(|row| row.contains("~ long-"));
    let unread = unread.unwrap_or_else(|| panic!("nothing unread in\n{}", ui.text()));
    assert!(unread.contains("…#83: "), "{unread}");
    // The text below has the room for all of it.
    let whole: String = rows.iter().map(|row| row.trim()).collect();
    assert!(whole.contains(&("long-".repeat(18) + "#83:")), "{whole}");
    let mut ui = why(
        in_two_repos("shop/a-longer-name-of-a-repo", "shop/web"),
        story(133),
    );
    ui.size = (160, 45);
    assert!(ui.shows("  a-longer-name-of-a-repo#83"), "{}", ui.text());
}

#[test]
fn a_long_repo_leaves_the_number_in_the_title() {
    let mut data = three();
    let id = &mut pr_in(&mut data, 83).id;
    id.repo = "shop/".to_string() + &"long-".repeat(18);
    let id = id.clone();
    let mut ui = list(data, &[ItemRef::Pr(id)]);
    ui.keys("W");
    let title = &below(&ui)[0];
    assert!(title.starts_with("━ Why shop/long-"), "{title}");
    assert!(title.contains("…#83 is stuck ━"), "{title}");
}

#[test]
fn a_work_whose_story_isnt_here_has_a_list_too() {
    let works = [("PAY-999", Phase::Doing(Step::Build), Some(Hold::Paused))];
    let mut data = showing_works(real_snapshot(), &works);
    data.sessions.clear();
    let mut ui = open(":queue", data);
    go_to(&mut ui, "PAY-999");
    ui.keys("W");
    assert!(below(&ui)[0].contains("Why PAY-999 is stuck"));
    assert!(chosen(&ui).contains("claude is paused"), "{}", ui.text());
    ui.key(ENTER);
    assert_eq!(open_tab(&ui), "3 Agent");
    // Its own page answers too.
    ui.keys("W");
    assert!(chosen(&ui).contains("claude is paused"), "{}", ui.text());
}

#[test]
fn a_work_of_another_site_says_so() {
    let works = [("PAY-142", Phase::Doing(Step::Build), Some(Hold::Paused))];
    let mut data = showing_works(accounts::of("one.example"), &works);
    let works = data.works.as_mut().expect("the works");
    works[0].account = accounts::of("two.example").account;
    let mut ui = open(":queue", data);
    ui.keys("W");
    assert!(!is_listed(&ui), "{}", ui.text());
    assert!(ui.shows("at another site"), "{}", ui.text());
    ui.keys(" stuck");
    assert!(ui.shows("its story is at another site"), "{}", ui.text());
}
